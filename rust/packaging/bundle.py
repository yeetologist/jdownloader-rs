import argparse
import gzip
import hashlib
import io
import json
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path


HERE = Path(__file__).resolve().parent
RUST = HERE.parent
PROGRAMS = {"jd-cli": RUST, "jd-desktop": RUST / "desktop"}


def output(*args, cwd=RUST):
    return subprocess.check_output(args, cwd=cwd)


def notices(target, offline):
    packages = {}
    for workspace in PROGRAMS.values():
        data = output(
            "cargo", "metadata", "--format-version", "1", "--locked",
            *(["--offline"] if offline else []),
            "--filter-platform", target, cwd=workspace,
        )
        for package in json.loads(data)["packages"]:
            if package["source"]:
                packages[package["id"]] = package

    lines = ["Cargo dependencies (including build and test dependencies)"]
    for key in sorted(packages):
        package = packages[key]
        root = Path(package["manifest_path"]).parent
        lines.extend([
            "", "=" * 72, f"{package['name']} {package['version']}",
            package["license"] or package["license_file"] or "License not declared",
            package["repository"] or "", ", ".join(package["authors"]),
        ])
        for path in sorted(root.iterdir(), key=lambda p: p.name):
            if path.name.lower().startswith(("license", "copying", "copyright", "notice")):
                if path.is_file() and not path.is_symlink():
                    lines.extend([path.name, path.read_text(encoding="utf-8")])
    return "\n".join(lines).encode()


def documents(target, revision, debug):
    return {
        "README.md": (HERE / "README.md").read_bytes(),
        "CLI.md": (RUST / "crates/jd-cli/README.md").read_bytes(),
        "Desktop.md": (RUST / "desktop/README.md").read_bytes(),
        "LICENSE.txt": output("git", "show", f"{revision}:svn_trunk/ressourcen/license.txt"),
        "LGPL-2.1.txt": output("git", "show", f"{revision}:svn_trunk/ressourcen/licenses/lgplv2.txt"),
        "jd-distance.NOTICE": (RUST / "crates/jd-distance/NOTICE").read_bytes(),
        "jd-form.NOTICE": (RUST / "crates/jd-form/NOTICE").read_bytes(),
        "THIRD-PARTY.txt": notices(target, offline=debug),
        "BUILD.txt": f"Commit: {revision}\nTarget: {target}\n".encode() + output("rustc", "-Vv"),
    }


def write_tar(path, files):
    with path.open("wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w|") as archive:
            for name, data in files.items():
                entry = tarfile.TarInfo(name)
                entry.mode = 0o755 if isinstance(data, Path) else 0o644
                with data.open("rb") if isinstance(data, Path) else io.BytesIO(data) as stream:
                    entry.size = stream.seek(0, io.SEEK_END)
                    stream.seek(0)
                    archive.addfile(entry, stream)


def write_zip(path, files):
    with zipfile.ZipFile(path, "w") as archive:
        for name, data in files.items():
            entry = zipfile.ZipInfo(name)
            entry.create_system = 3
            entry.external_attr = (0o100755 if isinstance(data, Path) else 0o100644) << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            with archive.open(entry, "w") as dest:
                if isinstance(data, Path):
                    with data.open("rb") as src:
                        shutil.copyfileobj(src, dest)
                else:
                    dest.write(data)


def bundle(directory, stem, target, binaries, docs):
    windows = "-windows-" in target
    suffix = ".exe" if windows else ""
    files = {}
    for name in PROGRAMS:
        path = binaries / (name + suffix)
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing or invalid executable: {path}")
        files[f"{stem}/{path.name}"] = path
    files.update({f"{stem}/{name}": data for name, data in docs.items()})
    filename = stem + (".zip" if windows else ".tar.gz")
    directory.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        path = Path(tmp) / filename
        (write_zip if windows else write_tar)(path, files)
        with path.open("rb") as src:
            digest = hashlib.file_digest(src, "sha256").hexdigest()
        checksum = path.with_name(filename + ".sha256")
        checksum.write_bytes(f"{digest}  {filename}\n".encode())
        path.replace(directory / filename)
        checksum.replace(directory / checksum.name)
    return directory / filename


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--debug-dir", type=Path, help="package an existing native debug pair instead of building")
    parser.add_argument("--out", type=Path, default=RUST / "target/bundles")
    args = parser.parse_args()
    target = output("rustc", "-vV").decode().split("host: ")[1].splitlines()[0]
    revision = output("git", "rev-parse", "HEAD").decode().strip()
    stem = f"jdownloader-rs-{revision[:12]}-{target}"
    if args.debug_dir:
        stem += "-debug"
        binaries = args.debug_dir
    else:
        build = RUST / "target/portable"
        for program, workspace in PROGRAMS.items():
            subprocess.run([
                "cargo", "build", "--locked", "--release", "--bin", program,
                "--target", target, "--target-dir", build,
            ], cwd=workspace, check=True)
        binaries = build / target / "release"
    docs = documents(target, revision, args.debug_dir is not None)
    print(bundle(args.out, stem, target, binaries, docs))


if __name__ == "__main__":
    main()
