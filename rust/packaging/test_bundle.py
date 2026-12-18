import hashlib
import json
import os
import stat
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from bundle import (
    TARGETS,
    bundle,
    bundle_stem,
    portable_launcher,
    write_checksums,
)
from doctor import diagnose


class PortableBundle(unittest.TestCase):
    def test_archives_reproducible_across_targets_and_variants(self):
        cases = [
            ("x86_64-unknown-linux-gnu", "", ".tar.gz", "standard"),
            ("aarch64-unknown-linux-gnu", "", ".tar.gz", "media"),
            ("x86_64-apple-darwin", "", ".tar.gz", "standard"),
            ("aarch64-apple-darwin", "", ".tar.gz", "media"),
            ("x86_64-pc-windows-msvc", ".exe", ".zip", "standard"),
            ("aarch64-pc-windows-msvc", ".exe", ".zip", "media"),
        ]
        for target, suffix, extension, variant in cases:
            with self.subTest(target=target, variant=variant), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                stem = bundle_stem("0123456789abcdef0123", target, variant=variant, debug=False)
                launcher_name, launcher_bytes = portable_launcher(target)
                docs = {
                    "README.md": b"usage",
                    "LICENSE.txt": b"terms",
                    "jd-doctor.py": (Path(__file__).resolve().parent / "doctor.py").read_bytes(),
                    launcher_name: launcher_bytes,
                }
                if variant == "media":
                    docs["MEDIA-TOOLS.md"] = b"external only"
                files = {"jd-cli" + suffix: b"cli", "jd-desktop" + suffix: b"gui"}
                for name, data in files.items():
                    (root / name).write_bytes(data)
                (root / "queue.db").write_bytes(b"not for distribution")
                args = (root / "out", stem, target, root, docs, variant, "0123456789abcdef0123")
                path = bundle(*args)
                self.assertEqual(path.name, stem + extension)
                first = path.read_bytes()
                (root / ("jd-cli" + suffix)).touch()
                self.assertEqual(bundle(*args).read_bytes(), first)
                digest = hashlib.sha256(first).hexdigest()
                self.assertEqual(
                    path.with_name(path.name + ".sha256").read_bytes(),
                    f"{digest}  {path.name}\n".encode("utf-8"),
                )
                expected_names = sorted(f"{stem}/{k}" for k in (files | docs | {"MANIFEST.json": b""}))
                if suffix:
                    with zipfile.ZipFile(path) as archive:
                        self.assertEqual(archive.namelist(), expected_names)
                        manifest = json.loads(archive.read(f"{stem}/MANIFEST.json"))
                else:
                    with tarfile.open(path) as archive:
                        self.assertEqual(archive.getnames(), expected_names)
                        manifest = json.loads(archive.extractfile(f"{stem}/MANIFEST.json").read())
                        for name in expected_names:
                            member = archive.getmember(name)
                            self.assertEqual(member.mtime, 0)
                            self.assertEqual(member.uid, 0)
                            self.assertEqual(member.gid, 0)
                            base = Path(name).name
                            mode = 0o755 if base in ("jd-cli", "jd-desktop", "jd-portable.sh", "jd-doctor.py") else 0o644
                            self.assertEqual(member.mode, mode)
                self.assertEqual(manifest["variant"], variant)
                self.assertEqual(manifest["target"], target)
                self.assertEqual(manifest["media_tools_policy"], "external-only")
                self.assertEqual(
                    manifest["expected_media_tools"],
                    ["yt-dlp", "ffmpeg", "ffprobe"] if variant == "media" else [],
                )
                self.assertNotIn("yt-dlp", manifest["files"])
                self.assertNotIn("ffmpeg", manifest["files"])
                self.assertNotIn("ffprobe", manifest["files"])

    def test_stem_naming_and_checksums_file(self):
        self.assertEqual(
            bundle_stem("abcdef0123456789", "x86_64-unknown-linux-gnu", "standard", False),
            "jdownloader-rs-abcdef012345-x86_64-unknown-linux-gnu",
        )
        self.assertEqual(
            bundle_stem("abcdef0123456789", "x86_64-unknown-linux-gnu", "media", True),
            "jdownloader-rs-abcdef012345-x86_64-unknown-linux-gnu-media-debug",
        )
        self.assertEqual(len(TARGETS), 6)
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "out"
            bins = Path(tmp) / "bins"
            bins.mkdir()
            (bins / "jd-cli").write_bytes(b"cli")
            (bins / "jd-desktop").write_bytes(b"gui")
            a = bundle(out, "a-standard", "x86_64-unknown-linux-gnu", bins, {"README.md": b"a"}, "standard", "abc")
            b = bundle(out, "b-media", "x86_64-unknown-linux-gnu", bins, {"README.md": b"b"}, "media", "abc")
            sums = write_checksums(out)
            lines = sums.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(lines), 2)
            self.assertTrue(lines[0].endswith(f"  {a.name}"))
            self.assertTrue(lines[1].endswith(f"  {b.name}"))

    def test_reject_incomplete_pair_and_unknown_target(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "jd-cli").write_bytes(b"cli")
            for empty in (False, True):
                if empty:
                    (root / "jd-desktop").touch()
                with self.assertRaisesRegex(ValueError, "jd-desktop"):
                    bundle(root / "out", "preview", "aarch64-apple-darwin", root, {})
                self.assertFalse((root / "out").exists())
            with self.assertRaisesRegex(ValueError, "Unsupported target"):
                bundle_stem("abcdef012345", "sparc-unknown-none")

    def test_doctor_diagnoses_missing_and_present_media_tools(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bins = root / "bins"
            bins.mkdir()
            (bins / "jd-cli").write_bytes(b"cli")
            (bins / "jd-desktop").write_bytes(b"gui")
            archive = bundle(
                root / "out",
                "preview-linux",
                "x86_64-unknown-linux-gnu",
                bins,
                {"README.md": b"doc"},
                variant="media",
                revision="0123456789ab",
            )
            extracted = root / "extract"
            with tarfile.open(archive) as tar:
                tar.extractall(extracted, filter="data")
            bundle_dir = extracted / "preview-linux"

            missing_report = diagnose(
                bundle_dir,
                search_path="",
                require_media=False,
                env={"PATH": ""},
            )
            self.assertTrue(missing_report["ok"])
            self.assertTrue(missing_report["core_ok"])
            self.assertFalse(missing_report["media_tools"]["all_available"])
            for tool in ("yt-dlp", "ffmpeg", "ffprobe"):
                self.assertEqual(missing_report["media_tools"]["tools"][tool]["status"], "missing")

            strict_missing = diagnose(
                bundle_dir,
                search_path="",
                require_media=True,
                env={"PATH": ""},
            )
            self.assertFalse(strict_missing["ok"])

            fake_bin = root / "fake-tools"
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

            present_report = diagnose(
                bundle_dir,
                search_path=str(fake_bin),
                require_media=True,
                env={"PATH": str(fake_bin)},
            )
            self.assertTrue(present_report["ok"])
            self.assertTrue(present_report["media_tools"]["all_available"])
            self.assertEqual(
                present_report["media_tools"]["tools"]["yt-dlp"]["version"],
                "2026.12.01",
            )

            bad_override = diagnose(
                bundle_dir,
                search_path="",
                env={"PATH": "", "JD_CLI": "relative/jd-cli"},
            )
            self.assertFalse(bad_override["ok"])
            self.assertFalse(bad_override["pair"]["ok"])


if __name__ == "__main__":
    unittest.main()
