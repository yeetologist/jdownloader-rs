import argparse
import gzip
import hashlib
import io
import json
import os
import shutil
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path


HERE = Path(__file__).resolve().parent
RUST = HERE.parent
REPO = RUST.parent
PROGRAMS = {"jd-cli": RUST, "jd-desktop": RUST / "desktop"}
VARIANTS = ("standard", "media")
EXECUTABLE_DOCS = {"jd-portable.sh", "jd-doctor.py"}

TARGETS = {
    "x86_64-unknown-linux-gnu": {"os": "linux", "arch": "x86_64", "ext": ".tar.gz", "exe_suffix": ""},
    "aarch64-unknown-linux-gnu": {"os": "linux", "arch": "aarch64", "ext": ".tar.gz", "exe_suffix": ""},
    "x86_64-apple-darwin": {"os": "macos", "arch": "x86_64", "ext": ".tar.gz", "exe_suffix": ""},
    "aarch64-apple-darwin": {"os": "macos", "arch": "aarch64", "ext": ".tar.gz", "exe_suffix": ""},
    "x86_64-pc-windows-msvc": {"os": "windows", "arch": "x86_64", "ext": ".zip", "exe_suffix": ".exe"},
    "aarch64-pc-windows-msvc": {"os": "windows", "arch": "aarch64", "ext": ".zip", "exe_suffix": ".exe"},
}

EXTERNAL_MEDIA_TOOLS = [
    {
        "name": "yt-dlp",
        "license": "Unlicense",
        "upstream": "https://github.com/yt-dlp/yt-dlp",
        "redistributed_in_portable_archive": False,
    },
    {
        "name": "ffmpeg",
        "license": "LGPL-2.1-or-later OR GPL-2.0-or-later",
        "upstream": "https://ffmpeg.org/",
        "redistributed_in_portable_archive": False,
    },
    {
        "name": "ffprobe",
        "license": "LGPL-2.1-or-later OR GPL-2.0-or-later",
        "upstream": "https://ffmpeg.org/",
        "redistributed_in_portable_archive": False,
    },
]


def output(*args, cwd=RUST):
    return subprocess.check_output(args, cwd=cwd)


def target_info(target):
    if target not in TARGETS:
        supported = ", ".join(sorted(TARGETS))
        raise ValueError(f"Unsupported target triple: {target} (supported: {supported})")
    return TARGETS[target]


def bundle_stem(revision, target, variant="standard", debug=False):
    target_info(target)
    if variant not in VARIANTS:
        raise ValueError(f"Unsupported variant: {variant}")
    parts = ["jdownloader-rs", revision[:12], target]
    if variant == "media":
        parts.append("media")
    if debug:
        parts.append("debug")
    return "-".join(parts)


def portable_launcher(target):
    if target_info(target)["os"] == "windows":
        script = (
            "@echo off\r\n"
            "setlocal\r\n"
            "set \"HERE=%~dp0\"\r\n"
            "set \"JD_CLI=%HERE%jd-cli.exe\"\r\n"
            "if \"%~1\"==\"--cli\" (\r\n"
            "  shift\r\n"
            "  \"%JD_CLI%\" %*\r\n"
            "  exit /b %ERRORLEVEL%\r\n"
            ")\r\n"
            "echo %* | findstr /C:\"--state\" >nul\r\n"
            "if errorlevel 1 (\r\n"
            "  \"%HERE%jd-desktop.exe\" --state \"%HERE%portable-state\" %*\r\n"
            ") else (\r\n"
            "  \"%HERE%jd-desktop.exe\" %*\r\n"
            ")\r\n"
        )
        return "jd-portable.cmd", script.encode("utf-8")
    script = (
        "#!/bin/sh\n"
        "set -eu\n"
        "HERE=$(CDPATH= cd -- \"$(dirname -- \"$0\")\" && pwd)\n"
        "export JD_CLI=\"$HERE/jd-cli\"\n"
        "if [ \"${1:-}\" = \"--cli\" ]; then\n"
        "  shift\n"
        "  exec \"$JD_CLI\" \"$@\"\n"
        "fi\n"
        "has_state=0\n"
        "for arg in \"$@\"; do\n"
        "  if [ \"$arg\" = \"--state\" ]; then\n"
        "    has_state=1\n"
        "    break\n"
        "  fi\n"
        "done\n"
        "if [ \"$has_state\" -eq 0 ]; then\n"
        "  exec \"$HERE/jd-desktop\" --state \"$HERE/portable-state\" \"$@\"\n"
        "fi\n"
        "exec \"$HERE/jd-desktop\" \"$@\"\n"
    )
    return "jd-portable.sh", script.encode("utf-8")


def flake_nixpkgs_lock():
    lock_path = REPO / "flake.lock"
    if not lock_path.is_file():
        return None
    try:
        lock = json.loads(lock_path.read_text(encoding="utf-8"))
        locked = lock["nodes"]["nixpkgs"]["locked"]
        return {
            "rev": locked.get("rev"),
            "narHash": locked.get("narHash"),
            "owner": locked.get("owner"),
            "repo": locked.get("repo"),
        }
    except (OSError, KeyError, json.JSONDecodeError):
        return None


def cargo_inventory(target, offline):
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

    records = []
    missing_license_texts = []
    unique_licenses = set()
    body_lines = []
    for key in sorted(packages):
        package = packages[key]
        root = Path(package["manifest_path"]).parent
        license_expr = package["license"] or package["license_file"] or "License not declared"
        unique_licenses.add(license_expr)
        found_files = []
        body_lines.extend([
            "", "=" * 72, f"{package['name']} {package['version']}",
            license_expr,
            package["repository"] or "", ", ".join(package["authors"]),
        ])
        for path in sorted(root.iterdir(), key=lambda p: p.name):
            if path.name.lower().startswith(("license", "copying", "copyright", "notice")):
                if path.is_file() and not path.is_symlink():
                    found_files.append(path.name)
                    body_lines.extend([path.name, path.read_text(encoding="utf-8")])
        if not found_files:
            missing_license_texts.append(f"{package['name']} {package['version']} ({license_expr})")
        records.append({
            "name": package["name"],
            "version": package["version"],
            "license": license_expr,
            "repository": package["repository"] or "",
            "source": package["source"],
            "license_files": found_files,
        })

    header = [
        "Cargo dependencies (including build and test dependencies)",
        f"Target: {target}",
        f"Total external crates: {len(records)}",
        f"Distinct license expressions: {len(unique_licenses)}",
        f"Crates without embedded license text files: {len(missing_license_texts)}",
    ]
    if missing_license_texts:
        header.append("Metadata-only crates requiring review before redistribution:")
        header.extend(f"  - {item}" for item in missing_license_texts)
    return "\n".join(header + body_lines).encode("utf-8"), records


def documents(target, revision, debug, variant="standard", rustc_info=None):
    rustc_bytes = output("rustc", "-Vv") if rustc_info is None else rustc_info
    third_party, crates = cargo_inventory(target, offline=debug)
    launcher_name, launcher_bytes = portable_launcher(target)
    provenance = {
        "schema_version": 1,
        "repository": "yeetologist/jdownloader-rs",
        "commit": revision,
        "target": target,
        "variant": variant,
        "debug": debug,
        "rustc": rustc_bytes.decode("utf-8", errors="replace").splitlines()[0] if rustc_bytes else "",
        "core_licenses": {
            "application": "GPL-3.0-or-later",
            "license_file": f"{revision}:svn_trunk/ressourcen/license.txt",
            "lgpl_file": f"{revision}:svn_trunk/ressourcen/licenses/lgplv2.txt",
            "notices": ["jd-distance.NOTICE", "jd-form.NOTICE"],
        },
        "media_tools_policy": "external-only",
        "external_media_tools": EXTERNAL_MEDIA_TOOLS,
        "nix_nixpkgs_lock": flake_nixpkgs_lock(),
        "cargo_crate_count": len(crates),
        "cargo_crates_missing_license_text": [
            f"{c['name']} {c['version']}" for c in crates if not c["license_files"]
        ],
        "cargo_crates": crates,
    }
    docs = {
        "README.md": (HERE / "README.md").read_bytes(),
        "CLI.md": (RUST / "crates/jd-cli/README.md").read_bytes(),
        "Desktop.md": (RUST / "desktop/README.md").read_bytes(),
        "LICENSE.txt": output("git", "show", f"{revision}:svn_trunk/ressourcen/license.txt"),
        "LGPL-2.1.txt": output("git", "show", f"{revision}:svn_trunk/ressourcen/licenses/lgplv2.txt"),
        "jd-distance.NOTICE": (RUST / "crates/jd-distance/NOTICE").read_bytes(),
        "jd-form.NOTICE": (RUST / "crates/jd-form/NOTICE").read_bytes(),
        "THIRD-PARTY.txt": third_party,
        "PROVENANCE.json": (json.dumps(provenance, indent=2, sort_keys=True) + "\n").encode("utf-8"),
        "BUILD.txt": (
            f"Commit: {revision}\nTarget: {target}\nVariant: {variant}\n"
            f"Media-Tools-Policy: external-only\n"
        ).encode("utf-8") + rustc_bytes,
        "jd-doctor.py": (HERE / "doctor.py").read_bytes(),
        launcher_name: launcher_bytes,
    }
    if variant == "media":
        docs["MEDIA-TOOLS.md"] = (HERE / "MEDIA-TOOLS.md").read_bytes()
    return docs


def is_executable_entry(rel_name, data):
    return isinstance(data, Path) or Path(rel_name).name in EXECUTABLE_DOCS


def entry_sha256(data):
    if isinstance(data, Path):
        with data.open("rb") as src:
            return hashlib.file_digest(src, "sha256").hexdigest()
    return hashlib.sha256(data).hexdigest()


def write_tar(path, files):
    with path.open("wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w|") as archive:
            for name, data in files.items():
                entry = tarfile.TarInfo(name)
                entry.mtime = 0
                entry.uid = 0
                entry.gid = 0
                entry.uname = ""
                entry.gname = ""
                entry.mode = 0o755 if is_executable_entry(name, data) else 0o644
                with data.open("rb") if isinstance(data, Path) else io.BytesIO(data) as stream:
                    entry.size = stream.seek(0, io.SEEK_END)
                    stream.seek(0)
                    archive.addfile(entry, stream)


def write_zip(path, files):
    with zipfile.ZipFile(path, "w") as archive:
        for name, data in files.items():
            entry = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            entry.create_system = 3
            mode = 0o100755 if is_executable_entry(name, data) else 0o100644
            entry.external_attr = mode << 16
            entry.compress_type = zipfile.ZIP_DEFLATED
            with archive.open(entry, "w") as dest:
                if isinstance(data, Path):
                    with data.open("rb") as src:
                        shutil.copyfileobj(src, dest)
                else:
                    dest.write(data)


def bundle(directory, stem, target, binaries, docs, variant="standard", revision="unknown"):
    info = target_info(target)
    if variant not in VARIANTS:
        raise ValueError(f"Unsupported variant: {variant}")
    windows = info["os"] == "windows"
    suffix = info["exe_suffix"]
    entries = {}
    paired_names = []
    for name in sorted(PROGRAMS):
        path = binaries / (name + suffix)
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing or invalid executable: {path}")
        entries[path.name] = path
        paired_names.append(path.name)
    for name in sorted(docs):
        entries[name] = docs[name]

    file_hashes = {rel: entry_sha256(data) for rel, data in sorted(entries.items())}
    manifest = {
        "schema_version": 1,
        "stem": stem,
        "commit": revision,
        "target": target,
        "os": info["os"],
        "arch": info["arch"],
        "variant": variant,
        "media_tools_policy": "external-only",
        "expected_media_tools": ["yt-dlp", "ffmpeg", "ffprobe"] if variant == "media" else [],
        "paired_binaries": paired_names,
        "files": file_hashes,
    }
    entries["MANIFEST.json"] = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode("utf-8")

    files = {f"{stem}/{rel}": entries[rel] for rel in sorted(entries)}
    filename = stem + info["ext"]
    directory.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        path = Path(tmp) / filename
        (write_zip if windows else write_tar)(path, files)
        with path.open("rb") as src:
            digest = hashlib.file_digest(src, "sha256").hexdigest()
        checksum = path.with_name(filename + ".sha256")
        checksum.write_bytes(f"{digest}  {filename}\n".encode("utf-8"))
        path.replace(directory / filename)
        checksum.replace(directory / checksum.name)
    return directory / filename


def write_checksums(directory):
    archives = sorted(
        p for p in directory.iterdir()
        if p.is_file() and (p.name.endswith(".tar.gz") or p.name.endswith(".zip"))
    )
    lines = []
    for archive in archives:
        with archive.open("rb") as src:
            digest = hashlib.file_digest(src, "sha256").hexdigest()
        lines.append(f"{digest}  {archive.name}")
    target = directory / "SHA256SUMS"
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        staged = Path(tmp) / "SHA256SUMS"
        staged.write_bytes(("\n".join(lines) + ("\n" if lines else "")).encode("utf-8"))
        staged.replace(target)
    return target


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--debug-dir", type=Path, help="package an existing native debug pair instead of building")
    parser.add_argument("--out", type=Path, default=RUST / "target/bundles")
    parser.add_argument("--variant", choices=(*VARIANTS, "all"), default="standard")
    parser.add_argument("--target", default=None)
    parser.add_argument("--write-checksums", action="store_true")
    args = parser.parse_args()
    host_target = output("rustc", "-vV").decode().split("host: ")[1].splitlines()[0]
    target = args.target or host_target
    target_info(target)
    revision = output("git", "rev-parse", "HEAD").decode().strip()
    if args.debug_dir:
        binaries = args.debug_dir
    else:
        if target != host_target:
            raise SystemExit(f"Release build requires host target {host_target}, got {target}")
        base_target = Path(os.environ["CARGO_TARGET_DIR"]) if os.environ.get("CARGO_TARGET_DIR") else RUST / "target"
        build = base_target / "portable"
        for program, workspace in PROGRAMS.items():
            subprocess.run([
                "cargo", "build", "--locked", "--release", "--bin", program,
                "--target", target, "--target-dir", str(build),
            ], cwd=workspace, check=True)
        binaries = build / target / "release"
    variants = VARIANTS if args.variant == "all" else (args.variant,)
    for variant in variants:
        stem = bundle_stem(revision, target, variant=variant, debug=args.debug_dir is not None)
        docs = documents(target, revision, args.debug_dir is not None, variant=variant)
        print(bundle(args.out, stem, target, binaries, docs, variant=variant, revision=revision))
    if args.write_checksums or args.variant == "all":
        write_checksums(args.out)


if __name__ == "__main__":
    main()
