import hashlib
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path

from bundle import bundle


class PortableBundle(unittest.TestCase):
    def test_archives(self):
        for target, suffix, extension in [
            ("x86_64-unknown-linux-gnu", "", ".tar.gz"),
            ("aarch64-apple-darwin", "", ".tar.gz"),
            ("x86_64-pc-windows-msvc", ".exe", ".zip"),
        ]:
            with self.subTest(target=target), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                stem = f"preview-{target}"
                docs = {"README.md": b"usage", "LICENSE.txt": b"terms"}
                files = {"jd-cli" + suffix: b"cli", "jd-desktop" + suffix: b"gui"}
                for name, data in files.items():
                    (root / name).write_bytes(data)
                (root / "queue.db").write_bytes(b"not for distribution")
                args = (root / "out", stem, target, root, docs)
                path = bundle(*args)
                self.assertEqual(path.name, stem + extension)
                first = path.read_bytes()
                (root / ("jd-cli" + suffix)).touch()
                self.assertEqual(bundle(*args).read_bytes(), first)
                digest = hashlib.sha256(first).hexdigest()
                self.assertEqual(path.with_name(path.name + ".sha256").read_bytes(),
                                 f"{digest}  {path.name}\n".encode())
                expected = {f"{stem}/{k}": v for k, v in (files | docs).items()}
                if suffix:
                    with zipfile.ZipFile(path) as archive:
                        self.assertEqual(archive.namelist(), list(expected))
                        for name, data in expected.items():
                            self.assertEqual(archive.read(name), data)
                else:
                    with tarfile.open(path) as archive:
                        self.assertEqual(archive.getnames(), list(expected))
                        for name, data in expected.items():
                            self.assertEqual(archive.extractfile(name).read(), data)
                            mode = 0o755 if Path(name).name in files else 0o644
                            self.assertEqual(archive.getmember(name).mode, mode)

    def test_reject_incomplete_pair(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "jd-cli").write_bytes(b"cli")
            for empty in (False, True):
                if empty:
                    (root / "jd-desktop").touch()
                with self.assertRaisesRegex(ValueError, "jd-desktop"):
                    bundle(root / "out", "preview", "aarch64-apple-darwin", root, {})
                self.assertFalse((root / "out").exists())


if __name__ == "__main__":
    unittest.main()
