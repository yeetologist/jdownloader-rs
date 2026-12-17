#!/usr/bin/env python3
import argparse
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path


MEDIA_TOOLS = (
    ("yt-dlp", "--version"),
    ("ffmpeg", "-version"),
    ("ffprobe", "-version"),
)


def sha256_file(path):
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


def check_manifest(bundle_dir):
    manifest_path = bundle_dir / "MANIFEST.json"
    if not manifest_path.is_file():
        return {"ok": False, "error": "MANIFEST.json is missing", "verified_files": 0}, {}
    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        return {"ok": False, "error": f"invalid MANIFEST.json: {exc}", "verified_files": 0}, {}
    files = manifest.get("files")
    if not isinstance(files, dict) or not files:
        return {"ok": False, "error": "MANIFEST.json has no file entries", "verified_files": 0}, manifest
    mismatches = []
    missing = []
    root_resolved = bundle_dir.resolve()
    for rel, expected in sorted(files.items()):
        candidate = bundle_dir / rel
        if candidate.is_symlink() or not candidate.is_file():
            missing.append(rel)
            continue
        if root_resolved not in candidate.resolve().parents:
            mismatches.append(rel)
            continue
        if sha256_file(candidate) != expected:
            mismatches.append(rel)
    ok = not missing and not mismatches
    return {
        "ok": ok,
        "schema_version": manifest.get("schema_version"),
        "variant": manifest.get("variant"),
        "target": manifest.get("target"),
        "commit": manifest.get("commit"),
        "verified_files": len(files) - len(missing) - len(mismatches),
        "missing": missing,
        "mismatches": mismatches,
    }, manifest


def check_pair(bundle_dir, target, env):
    windows = "-windows-" in (target or "") or (not target and os.name == "nt")
    suffix = ".exe" if windows else ""
    binaries = {}
    ok = True
    for name in ("jd-cli", "jd-desktop"):
        path = bundle_dir / f"{name}{suffix}"
        present = path.is_file() and not path.is_symlink() and path.stat().st_size > 0
        executable = present and (windows or os.access(path, os.X_OK))
        binaries[name] = {
            "path": str(path),
            "present": present,
            "executable": executable,
        }
        if not present or not executable:
            ok = False
    override = env.get("JD_CLI")
    override_status = {"configured": override is not None}
    if override is not None:
        override_path = Path(override)
        valid = override_path.is_absolute() and override_path.is_file()
        override_status["valid"] = valid
        if not valid:
            ok = False
    return {"ok": ok, "binaries": binaries, "jd_cli_override": override_status}


def is_elf(path):
    try:
        with path.open("rb") as src:
            return src.read(4) == b"\x7fELF"
    except OSError:
        return False


def check_runtime(bundle_dir, target, env):
    host_os = platform.system().lower()
    host_arch = platform.machine().lower()
    missing_libs = {}
    if sys.platform.startswith("linux") and (not target or "-linux-" in target):
        ldd = shutil.which("ldd")
        if ldd:
            for name in ("jd-cli", "jd-desktop"):
                binary = bundle_dir / name
                if binary.is_file() and is_elf(binary):
                    proc = subprocess.run(
                        [ldd, str(binary)],
                        capture_output=True,
                        text=True,
                        timeout=30,
                        check=False,
                    )
                    missing = [
                        line.strip()
                        for line in proc.stdout.splitlines()
                        if "=> not found" in line
                    ]
                    if missing:
                        missing_libs[name] = missing
    display_detected = bool(env.get("DISPLAY") or env.get("WAYLAND_DISPLAY"))
    return {
        "ok": not missing_libs,
        "host_os": host_os,
        "host_arch": host_arch,
        "display_detected": display_detected,
        "missing_libraries": missing_libs,
    }


def probe_tool(name, version_flag, explicit, search_path):
    if explicit:
        candidate = Path(explicit)
        resolved = str(candidate) if candidate.is_file() else None
    else:
        resolved = shutil.which(name, path=search_path)
    if not resolved:
        return {
            "status": "missing",
            "path": None,
            "version": None,
        }
    try:
        proc = subprocess.run(
            [resolved, version_flag],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        first = (proc.stdout or proc.stderr or "").splitlines()
        version = first[0].strip()[:120] if first else ""
        if proc.returncode != 0:
            return {"status": "error", "path": resolved, "version": version}
        return {"status": "available", "path": resolved, "version": version}
    except (OSError, subprocess.SubprocessError) as exc:
        return {"status": "error", "path": resolved, "version": str(exc)[:120]}


def check_media_tools(overrides, search_path):
    tools = {}
    for name, flag in MEDIA_TOOLS:
        tools[name] = probe_tool(name, flag, overrides.get(name), search_path)
    all_available = all(item["status"] == "available" for item in tools.values())
    return {
        "all_available": all_available,
        "policy": "external-only",
        "tools": tools,
    }


def check_state(state_dir, bundle_dir):
    if state_dir is None:
        return {"checked": False, "ok": True}
    path = state_dir.resolve()
    probe = path
    while not probe.exists() and probe.parent != probe:
        probe = probe.parent
    writable = probe.is_dir() and os.access(probe, os.W_OK)
    inside_bundle = bundle_dir.resolve() in path.parents or path == bundle_dir.resolve()
    return {
        "checked": True,
        "ok": writable,
        "path": str(path),
        "writable": writable,
        "inside_bundle": inside_bundle,
    }


def diagnose(bundle_dir, overrides=None, search_path=None, state_dir=None, require_media=False, env=None):
    env_map = dict(os.environ if env is None else env)
    overrides = overrides or {}
    if search_path is None:
        search_path = env_map.get("PATH", "")
    manifest_res, manifest = check_manifest(bundle_dir)
    target = manifest.get("target")
    pair_res = check_pair(bundle_dir, target, env_map)
    runtime_res = check_runtime(bundle_dir, target, env_map)
    media_res = check_media_tools(overrides, search_path)
    state_res = check_state(state_dir, bundle_dir)
    core_ok = manifest_res["ok"] and pair_res["ok"] and runtime_res["ok"] and state_res["ok"]
    ok = core_ok and (media_res["all_available"] or not require_media)
    return {
        "ok": ok,
        "core_ok": core_ok,
        "require_media": require_media,
        "bundle_dir": str(bundle_dir.resolve()),
        "manifest": manifest_res,
        "pair": pair_res,
        "runtime": runtime_res,
        "media_tools": media_res,
        "state": state_res,
    }


def format_human(report):
    lines = [
        f"Bundle: {report['bundle_dir']}",
        f"Variant: {report['manifest'].get('variant') or 'unknown'} | Target: {report['manifest'].get('target') or 'unknown'}",
        f"Manifest: {'OK' if report['manifest']['ok'] else 'FAIL'} ({report['manifest'].get('verified_files', 0)} files verified)",
        f"Paired binaries: {'OK' if report['pair']['ok'] else 'FAIL'}",
        f"Runtime libraries: {'OK' if report['runtime']['ok'] else 'FAIL'}",
    ]
    for name, info in report["media_tools"]["tools"].items():
        detail = info["version"] or "not found on PATH (optional for native HTTP/GoFile/Bunkr)"
        lines.append(f"Media tool {name}: {info['status']} - {detail}")
    lines.append(f"Overall: {'OK' if report['ok'] else 'FAIL'}")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description="Diagnose a portable JDownloader Rust bundle.")
    parser.add_argument("--bundle-dir", type=Path, default=Path(__file__).resolve().parent)
    parser.add_argument("--state", type=Path, default=None)
    parser.add_argument("--yt-dlp", dest="yt_dlp", default=None)
    parser.add_argument("--ffmpeg", default=None)
    parser.add_argument("--ffprobe", default=None)
    parser.add_argument("--path-env", default=None)
    parser.add_argument("--require-media", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    overrides = {
        "yt-dlp": args.yt_dlp,
        "ffmpeg": args.ffmpeg,
        "ffprobe": args.ffprobe,
    }
    report = diagnose(
        args.bundle_dir,
        overrides=overrides,
        search_path=args.path_env,
        state_dir=args.state,
        require_media=args.require_media,
    )
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print(format_human(report))
    raise SystemExit(0 if report["ok"] else 1)


if __name__ == "__main__":
    main()
