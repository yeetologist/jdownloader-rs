import argparse
import hashlib
import io
import json
import os
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import threading
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent / "tools"


def verify(archive):
    expected = archive.with_name(archive.name + ".sha256").read_text(encoding="utf-8").split()
    with archive.open("rb") as src:
        digest = hashlib.file_digest(src, "sha256").hexdigest()
    if expected != [digest, archive.name]:
        raise SystemExit(f"checksum mismatch for {archive.name}")


def extract(archive, dest):
    dest.mkdir(parents=True, exist_ok=True)
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as data:
            data.extractall(dest)
    else:
        with tarfile.open(archive) as data:
            data.extractall(dest, filter="data")
    (root,) = dest.iterdir()
    return root


def run_doctor(root, extra_args, expect_ok=True):
    proc = subprocess.run(
        [sys.executable, "-B", str(root / "jd-doctor.py"), "--json", *extra_args],
        cwd=root,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    if expect_ok and proc.returncode != 0:
        raise SystemExit(f"jd-doctor failed unexpectedly: {proc.stdout}\n{proc.stderr}")
    if not expect_ok and proc.returncode == 0:
        raise SystemExit(f"jd-doctor succeeded unexpectedly: {proc.stdout}")
    return json.loads(proc.stdout)


def check_docs_and_doctor(root):
    required = (
        "README.md",
        "LICENSE.txt",
        "LGPL-2.1.txt",
        "THIRD-PARTY.txt",
        "PROVENANCE.json",
        "MANIFEST.json",
        "BUILD.txt",
        "jd-doctor.py",
    )
    for name in required:
        if not (root / name).is_file():
            raise SystemExit(f"missing {name}")
    manifest = json.loads((root / "MANIFEST.json").read_text(encoding="utf-8"))
    provenance = json.loads((root / "PROVENANCE.json").read_text(encoding="utf-8"))
    if manifest.get("media_tools_policy") != "external-only":
        raise SystemExit(f"unexpected media policy in manifest: {manifest.get('media_tools_policy')}")
    if provenance.get("media_tools_policy") != "external-only":
        raise SystemExit(f"unexpected media policy in provenance: {provenance.get('media_tools_policy')}")
    if manifest.get("variant") == "media" and not (root / "MEDIA-TOOLS.md").is_file():
        raise SystemExit("missing MEDIA-TOOLS.md in media variant")
    for forbidden in ("yt-dlp", "yt-dlp.exe", "ffmpeg", "ffmpeg.exe", "ffprobe", "ffprobe.exe"):
        if forbidden in manifest.get("files", {}):
            raise SystemExit(f"forbidden third-party binary in portable archive: {forbidden}")

    missing_report = run_doctor(root, ["--path-env", ""], expect_ok=True)
    if not missing_report["core_ok"] or missing_report["media_tools"]["all_available"]:
        raise SystemExit(f"unexpected missing-media doctor report: {missing_report}")
    strict_report = run_doctor(root, ["--path-env", "", "--require-media"], expect_ok=False)
    if strict_report["ok"]:
        raise SystemExit("doctor --require-media must fail when media tools are absent")

    with tempfile.TemporaryDirectory() as tmp:
        fake_bin = Path(tmp) / "media-tools"
        fake_bin.mkdir()
        for tool, banner in (
            ("yt-dlp", "2026.12.01"),
            ("ffmpeg", "ffmpeg version 7.1-synthetic"),
            ("ffprobe", "ffprobe version 7.1-synthetic"),
        ):
            if os.name == "nt":
                script = fake_bin / f"{tool}.cmd"
                script.write_text(f"@echo off\r\necho {banner}\r\n", encoding="utf-8")
            else:
                script = fake_bin / tool
                script.write_text(f"#!/bin/sh\necho '{banner}'\n", encoding="utf-8")
                script.chmod(script.stat().st_mode | stat.S_IXUSR)
        present_report = run_doctor(root, ["--path-env", str(fake_bin), "--require-media"], expect_ok=True)
        if not present_report["media_tools"]["all_available"]:
            raise SystemExit(f"doctor failed to detect synthetic media tools: {present_report}")


def check_paired_launch(root):
    suffix = ".exe" if (root / "jd-cli.exe").exists() else ""
    desktop = root / f"jd-desktop{suffix}"
    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        result = subprocess.run([str(desktop), "unexpected"], cwd=tmp_path, capture_output=True, timeout=60)
        if result.returncode == 0 or b"panicked" in result.stderr.lower():
            raise SystemExit(f"jd-desktop argument check failed: {result}")

        env_bad = dict(os.environ, JD_CLI="relative/jd-cli")
        result_bad = subprocess.run(
            [str(desktop), "--state", str(tmp_path / "state-rel")],
            cwd=tmp_path,
            env=env_bad,
            capture_output=True,
            timeout=60,
        )
        if result_bad.returncode == 0 or b"panicked" in result_bad.stderr.lower():
            raise SystemExit(f"jd-desktop relative JD_CLI check failed: {result_bad}")

        orphan_dir = tmp_path / "orphan desktop"
        orphan_dir.mkdir()
        orphan = orphan_dir / desktop.name
        shutil.copy2(desktop, orphan)
        env_clean = {k: v for k, v in os.environ.items() if k != "JD_CLI"}
        result_orphan = subprocess.run(
            [str(orphan), "--state", str(tmp_path / "state-orphan")],
            cwd=tmp_path,
            env=env_clean,
            capture_output=True,
            timeout=60,
        )
        if result_orphan.returncode == 0 or b"cannot launch jd-cli" not in result_orphan.stderr.lower():
            raise SystemExit(f"jd-desktop missing-sibling check failed: {result_orphan}")

        if os.name != "nt":
            launcher = root / "jd-portable.sh"
            if not launcher.is_file():
                raise SystemExit("missing jd-portable.sh")
            portable_state = tmp_path / "portable state"
            proc = subprocess.run(
                [str(launcher), "--cli", "--state", str(portable_state), "list"],
                cwd=tmp_path,
                capture_output=True,
                timeout=60,
                check=False,
            )
            if proc.returncode != 0:
                raise SystemExit(f"jd-portable.sh --cli failed: {proc.stderr}")


def check_offline_download_and_extract(cli, state_dir, downloads_dir, archive_name, member_name, payload):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        zf.writestr(member_name, payload)
    zip_bytes = buf.getvalue()

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path != f"/{archive_name}":
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", "application/zip")
            self.send_header("Content-Length", str(len(zip_bytes)))
            self.end_headers()
            self.wfile.write(zip_bytes)

        def log_message(self, format, *args):
            return

    downloads_dir.mkdir(parents=True, exist_ok=True)
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        url = f"http://127.0.0.1:{server.server_port}/{archive_name}"
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            subprocess.run(
                [str(cli), "--state", str(state_dir), "grab", "-"],
                cwd=downloads_dir,
                input=url.encode("utf-8"),
                check=True,
                timeout=60,
            )
            subprocess.run(
                [str(cli), "--state", str(state_dir), "add-links", "all"],
                cwd=downloads_dir,
                check=True,
                timeout=60,
            )
            subprocess.run(
                [str(cli), "--state", str(state_dir), "remove-links", "all"],
                cwd=downloads_dir,
                check=True,
                timeout=60,
            )
            subprocess.run(
                [str(cli), "--state", str(state_dir), "start", "--extract"],
                cwd=downloads_dir,
                check=True,
                timeout=120,
            )
        finally:
            server.shutdown()
            thread.join()

    extracted_file = downloads_dir / Path(archive_name).stem / member_name
    if not extracted_file.is_file() or extracted_file.read_bytes() != payload:
        raise SystemExit(f"extracted payload mismatch at {extracted_file}")


def check_upgrade_and_rollback(archive, upgrade_archive=None):
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        v1_root = extract(archive, base / "install v1")
        suffix = ".exe" if (v1_root / "jd-cli.exe").exists() else ""
        cli_v1 = v1_root / f"jd-cli{suffix}"
        state_dir = base / "shared state"

        check_offline_download_and_extract(
            cli_v1,
            state_dir,
            base / "downloads v1",
            "sample-v1.zip",
            "v1.txt",
            b"clean-install-v1\n",
        )
        listed_v1 = subprocess.run(
            [str(cli_v1), "--state", str(state_dir), "list"],
            capture_output=True,
            text=True,
            check=True,
            timeout=60,
        ).stdout
        if "1 Completed" not in listed_v1:
            raise SystemExit(f"unexpected v1 list output: {listed_v1!r}")

        backup_dir = base / "state backup"
        shutil.copytree(state_dir, backup_dir)

        v2_root = extract(upgrade_archive or archive, base / "install v2")
        cli_v2 = v2_root / f"jd-cli{suffix}"
        listed_after_upgrade = subprocess.run(
            [str(cli_v2), "--state", str(state_dir), "list"],
            capture_output=True,
            text=True,
            check=True,
            timeout=60,
        ).stdout
        if "1 Completed" not in listed_after_upgrade:
            raise SystemExit(f"state unreadable after upgrade: {listed_after_upgrade!r}")

        check_offline_download_and_extract(
            cli_v2,
            state_dir,
            base / "downloads v2",
            "sample-v2.zip",
            "v2.txt",
            b"upgraded-install-v2\n",
        )
        listed_v2 = subprocess.run(
            [str(cli_v2), "--state", str(state_dir), "list"],
            capture_output=True,
            text=True,
            check=True,
            timeout=60,
        ).stdout
        if "2 Completed" not in listed_v2:
            raise SystemExit(f"unexpected v2 list output: {listed_v2!r}")

        restored_state = base / "restored state"
        shutil.copytree(backup_dir, restored_state)
        listed_rollback = subprocess.run(
            [str(cli_v1), "--state", str(restored_state), "list"],
            capture_output=True,
            text=True,
            check=True,
            timeout=60,
        ).stdout
        if "1 Completed" not in listed_rollback or "2 Completed" in listed_rollback:
            raise SystemExit(f"unexpected rollback list output: {listed_rollback!r}")


def smoke(archive, jobs, upgrade_from=None):
    with tempfile.TemporaryDirectory() as tmp:
        root = extract(archive, Path(tmp) / "clean install")
        suffix = ".exe" if (root / "jd-cli.exe").exists() else ""
        cli = root / f"jd-cli{suffix}"
        check_docs_and_doctor(root)
        check_paired_launch(root)
        check_offline_download_and_extract(
            cli,
            Path(tmp) / "isolated state",
            Path(tmp) / "isolated downloads",
            "sample.zip",
            "hello.txt",
            b"offline-bundle-smoke\n",
        )
        if jobs > 0:
            subprocess.run(
                [sys.executable, "-B", str(TOOLS / "stress.py"), str(cli), "--jobs", str(jobs), "--parallel", "8", "--repeat", "2"],
                check=True,
                timeout=1800,
            )
    check_upgrade_and_rollback(upgrade_from or archive, archive)


def main():
    parser = argparse.ArgumentParser(description="Verify, extract and exercise a portable bundle offline.")
    parser.add_argument("archive", type=Path)
    parser.add_argument("--jobs", type=int, default=100)
    parser.add_argument("--upgrade-from", type=Path, default=None)
    options = parser.parse_args()
    verify(options.archive)
    if options.upgrade_from:
        verify(options.upgrade_from)
    smoke(options.archive, options.jobs, upgrade_from=options.upgrade_from)
    print(f"bundle smoke passed: {options.archive.name}")


if __name__ == "__main__":
    main()
