# Staged Cross-Platform Packaging & Release Readiness (`feature/release-platforms`)

Base commit: `5e3c1f9b` (`rust-migration`).
Status: **Staged packaging implemented; local Linux verification complete; non-host targets and remote CI unverified (not a release claim).**

## Boundary and Java-First Notes

- Native Rust portable archives, Nix flake packages and GitHub Actions workflows have no JVM equivalent to replay; no Java parity claim is made for packaging or CI automation.
- Optional media tool discovery and external-only policy follow the Java FFmpeg/FFprobe reference (`svn_trunk/src/org/jdownloader/controlling/ffmpeg/{AbstractFFmpegBinary,FFmpeg,FFprobe,FFmpegSetup}.java`) and reviewed ADR/Nix packaging (`feature/media-yt-dlp-ffmpeg` commit `c50586d5`), where external `yt-dlp`, `ffmpeg` and `ffprobe` binaries are discovered rather than redistributed inside portable archives.
- No unrelated SVN sync, shared application core, queue, extraction or scheduler code was modified. No remote workflow dispatch, signing, publishing or system installation was performed.

## Implemented Changes

- `fb1c5cda`: Added `rust/desktop/src/launch.rs` and wired `launch::resolve_cli` into `rust/desktop/src/cli.rs` and `rust/desktop/src/main.rs` to validate paired sibling `jd-cli` discovery (including symlinked desktop binaries and spaces in portable paths) and reject relative, missing or non-file `JD_CLI` overrides before launching.
- `6dd05f60`: Extended `rust/packaging/bundle.py` to produce reproducible host-target `standard` and `media` portable bundles across Linux (`x86_64`/`aarch64`), macOS (`x86_64`/`aarch64`) and Windows (`x86_64`/`aarch64`), with `MANIFEST.json`, `PROVENANCE.json`, enhanced `THIRD-PARTY.txt` summary, `SHA256SUMS`, `jd-portable.sh`/`jd-portable.cmd` launchers, `rust/packaging/doctor.py` (`jd-doctor.py`) and `rust/packaging/MEDIA-TOOLS.md`. Updated `rust/packaging/test_bundle.py`.
- `0bd464c1`, `830a6af2`: Expanded `rust/packaging/smoke_bundle.py` and `rust/packaging/README.md` with isolated clean-install extraction (including paths with spaces), `jd-doctor.py` verification with missing and synthetic media tools, paired desktop/CLI launch checks, offline loopback ZIP download + extraction, upgrade + rollback state checks, and stress harness execution.
- `5efb4190`: Integrated reviewed Nix media packaging (`jd-cli-media`, `jd-desktop-media`, matching `apps`, `devShells.media`, and `rust/packaging/test_nix.py` coverage) from `c50586d5`. Dropped `x86_64-darwin` from `flake.nix` `systems` because pinned `nixpkgs` 26.11 (`2786a2a72088ecf32aea5b3ec52099e6a7cff78f`) dropped `x86_64-darwin` evaluation support.
- `33655f30`: Updated `.github/workflows/rust.yml` and `.github/workflows/rust-release.yml` to build and smoke-test both `standard` and `media` staged variants with `permissions: contents: read`, `persist-credentials: false`, no signing/publishing, and added `rust/packaging/test_workflows.py`.

## Measured Local Verification (`x86_64-unknown-linux-gnu`)

### Rust Workspaces

- `rust/` (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`):
  - Clippy: `Finished 'dev' profile [unoptimized] target(s) in 2m 07s` (0 warnings, 0 errors).
  - Tests: **772 passed; 0 failed; 0 ignored** across 137 test suites/doc-test targets.
- `rust/desktop/` (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `JD_DESKTOP_TEST_CLI="$CARGO_TARGET_DIR/debug/jd-cli" cargo test --workspace -- --include-ignored`):
  - Clippy: `Finished 'dev' profile [unoptimized] target(s) in 0.19s` (0 warnings, 0 errors).
  - Tests: `test result: ok. 68 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.36s` (includes 2 new `launch::tests::*` tests and 2 ignored CLI integration tests).

### Packaging, Workflow & Flake Checks

- `python3 -B rust/packaging/test_bundle.py -v`: `Ran 4 tests in 0.033s` — `OK`.
- `python3 -B rust/packaging/test_workflows.py -v`: `Ran 5 tests in 0.001s` — `OK`.
- `nix flake show --no-write-lock-file --all-systems`: evaluated all `packages`, `apps`, `checks` and `devShells` cleanly for `x86_64-linux`, `aarch64-linux` and `aarch64-darwin`.

### Local Linux Bundle Reproducibility & Offline Smoke (`830a6af2`)

Built both debug-paired variants twice into isolated temporary directories with `bundle.py --debug-dir ... --variant all --write-checksums`:

- `diff -u out1/SHA256SUMS out2/SHA256SUMS`: exit 0 (byte-identical archives across repeated runs).
- `sha256sum -c SHA256SUMS`:
  - `jdownloader-rs-830a6af2103f-x86_64-unknown-linux-gnu-debug.tar.gz: OK`
  - `jdownloader-rs-830a6af2103f-x86_64-unknown-linux-gnu-media-debug.tar.gz: OK`
- `PROVENANCE.json` / `THIRD-PARTY.txt` inventory (`x86_64-unknown-linux-gnu`):
  - `cargo_crate_count`: `459`, `distinct_license_expressions`: `30`, `cargo_crates_missing_license_text`: `33` (metadata-only crates flagged for pre-redistribution review).
  - `media_tools_policy`: `external-only` (zero `yt-dlp`/`ffmpeg`/`ffprobe` binaries packaged).
  - `nix_nixpkgs_lock.rev`: `2786a2a72088ecf32aea5b3ec52099e6a7cff78f`.
- Standard bundle smoke (`smoke_bundle.py ... --jobs 100`):
  - Verified sidecar `.sha256`, `MANIFEST.json`, `PROVENANCE.json`, `jd-doctor.py` (missing media tools allowed in default mode; `--require-media` fails when absent and passes with synthetic stubs), paired launch rejection of relative `JD_CLI` and orphaned desktop binary, `jd-portable.sh --cli`, offline loopback ZIP download + extraction, 100-job reproducible stress (`manifest_sha256: 8d643567eab7f820172e164fb30eab1e8887f001d098640abecedd02ce12b5d1`, 2 repeats), and clean install → upgrade → rollback cycle.
  - Result: `bundle smoke passed: jdownloader-rs-830a6af2103f-x86_64-unknown-linux-gnu-debug.tar.gz`.
- Media bundle smoke (`smoke_bundle.py ... --jobs 50 --upgrade-from standard`):
  - Verified `MEDIA-TOOLS.md`, 50-job reproducible stress (`manifest_sha256: 1569925926513f0439e0d4c431a1c06305ef00125f3aca643b8eec05ce970689`, 2 repeats), and standard → media upgrade + rollback cycle.
  - Result: `bundle smoke passed: jdownloader-rs-830a6af2103f-x86_64-unknown-linux-gnu-media-debug.tar.gz`.

## Explicitly Unverified / Remaining Blockers

- **Non-host native builds (UNVERIFIED):** macOS (`aarch64-apple-darwin`, `x86_64-apple-darwin`), Windows (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`) and Linux ARM64 (`aarch64-unknown-linux-gnu`) binaries and `jd-portable.cmd` execution were NOT built or executed on this `x86_64-linux` host. Only archive layout, target naming, checksums and workflow definitions were unit-tested locally.
- **Remote GitHub Actions CI (UNRUN):** `.github/workflows/rust.yml` and `.github/workflows/rust-release.yml` were validated statically (`test_workflows.py`) and not dispatched remotely.
- **Full `nix flake check` build (UNRUN locally):** `nix flake show --all-systems` evaluated cleanly, but a full sandboxed Nix Rust compilation of `jd-cli`, `jd-desktop`, `jd-cli-media` and `jd-desktop-media` was not executed in this session to avoid duplicating multi-minute Rust builds under `CARGO_BUILD_JOBS=1`; it remains gated in `.github/workflows/rust.yml` (`nix` job).
- **Redistribution legal review (OPEN):** 33 Cargo crates on `x86_64-unknown-linux-gnu` ship license metadata without embedded license text files in their crate tarballs (listed in `THIRD-PARTY.txt` and `PROVENANCE.json`). Complete any missing license texts and corresponding source obligations before any external distribution.
- **Unsigned artifacts:** Staged bundles remain unsigned internal test artifacts.

## Coordinator Integration Notes

- `rust/desktop/` diff is minimal and isolated: new `rust/desktop/src/launch.rs`, one `mod launch;` line in `rust/desktop/src/main.rs`, and replacing the inline `JD_CLI`/`current_exe` lookup in `rust/desktop/src/cli.rs` with `crate::launch::resolve_cli`.
- Once `feature/media-yt-dlp-ffmpeg` is integrated into `rust-migration`, `jd-doctor.py` and `smoke_bundle.py` can optionally add a check invoking `jd-cli tools doctor --json` alongside the standalone bundle checks.

## Post-Integration Release Readiness Checklist (Rerun Before Any Release)

- [ ] Merge/integrate all target feature branches onto `rust-migration` and re-run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` in both `rust/` and `rust/desktop/`.
- [ ] Run `cargo audit` on `rust/Cargo.lock`, `rust/desktop/Cargo.lock` and all `rust/ports/*/Cargo.lock`.
- [ ] Run `nix flake check -L` on Linux (`x86_64-linux`) and macOS (`aarch64-darwin`) to verify `jd-cli`, `jd-desktop`, `jd-cli-media` and `jd-desktop-media` derivations and wrappers.
- [ ] Dispatch `rust-release.yml` manually on the integrated commit across `ubuntu-22.04`, `macos-15` and `windows-2025` runners; verify every native release archive passes `smoke_bundle.py` and `SHA256SUMS` verification.
- [ ] Exercise real GUI launch (clean portable directory + spaces in path) and upgrade/rollback on native Linux, macOS and Windows hosts.
- [ ] Review `THIRD-PARTY.txt` and `PROVENANCE.json` from each platform artifact, resolve all metadata-only license notices, and confirm GPL-3.0-or-later corresponding source and external media tool policy compliance.
- [ ] Decide on code signing, notarization and release publication separately with explicit user authorization.
