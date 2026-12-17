import re
import unittest
from pathlib import Path

from bundle import TARGETS, VARIANTS, bundle_stem


REPO = Path(__file__).resolve().parents[2]
RUST_YML = REPO / ".github/workflows/rust.yml"
RELEASE_YML = REPO / ".github/workflows/rust-release.yml"
FLAKE_NIX = REPO / "flake.nix"

FORBIDDEN_PERMISSIONS = (
    "contents: write",
    "packages: write",
    "id-token: write",
    "actions: write",
    "write-all",
)

FORBIDDEN_RELEASE_ACTIONS = (
    "gh release",
    "softprops/action-gh-release",
    "ncipollo/release-action",
    "cargo publish",
    "cosign ",
    "gpg --sign",
)


class WorkflowAndFlakeValidation(unittest.TestCase):
    def test_least_permissions_and_no_publishing(self):
        for workflow in (RUST_YML, RELEASE_YML):
            text = workflow.read_text(encoding="utf-8")
            with self.subTest(workflow=workflow.name):
                self.assertRegex(text, r"(?m)^permissions:\s*\n\s+contents:\s*read\s*$")
                for forbidden in FORBIDDEN_PERMISSIONS:
                    self.assertNotIn(forbidden, text)
                for forbidden in FORBIDDEN_RELEASE_ACTIONS:
                    self.assertNotIn(forbidden, text)
                self.assertIn("persist-credentials: false", text)

    def test_release_workflow_staged_runners_and_variants(self):
        text = RELEASE_YML.read_text(encoding="utf-8")
        self.assertRegex(text, r"(?m)^on:\s*\n\s+workflow_dispatch:\s*$")
        self.assertNotRegex(text, r"(?m)^\s+(push|pull_request|tags):")
        for runner in ("ubuntu-22.04", "macos-15", "windows-2025"):
            self.assertIn(runner, text)
        self.assertIn("bundle.py --variant all --write-checksums", text)
        self.assertIn("smoke_bundle.py", text)
        self.assertIn("test_bundle.py", text)
        self.assertIn("test_workflows.py", text)
        self.assertIn("retention-days: 7", text)

    def test_ci_workflow_package_and_nix_jobs(self):
        text = RUST_YML.read_text(encoding="utf-8")
        for runner in ("ubuntu-latest", "windows-latest", "macos-latest"):
            self.assertIn(runner, text)
        self.assertIn("bundle.py --debug-dir", text)
        self.assertIn("--variant all --write-checksums", text)
        self.assertIn("test_workflows.py", text)
        self.assertIn("nix flake check -L", text)

    def test_flake_exposes_standard_and_media_outputs(self):
        text = FLAKE_NIX.read_text(encoding="utf-8")
        for symbol in (
            "jd-cli",
            "jd-desktop",
            "jd-cli-media",
            "jd-desktop-media",
            "pkgs.yt-dlp",
            "pkgs.ffmpeg",
            "devShells",
            "media = pkgs.mkShell",
            "test_nix.py",
        ):
            self.assertIn(symbol, text)

    def test_target_naming_covers_linux_macos_windows(self):
        oses = {info["os"] for info in TARGETS.values()}
        self.assertEqual(oses, {"linux", "macos", "windows"})
        for target, info in TARGETS.items():
            for variant in VARIANTS:
                stem = bundle_stem("0123456789abcdef", target, variant=variant, debug=False)
                self.assertTrue(stem.startswith("jdownloader-rs-0123456789ab-"))
                self.assertIn(target, stem)
                if variant == "media":
                    self.assertTrue(stem.endswith("-media"))
                expected_ext = ".zip" if info["os"] == "windows" else ".tar.gz"
                self.assertEqual(info["ext"], expected_ext)


if __name__ == "__main__":
    unittest.main()
