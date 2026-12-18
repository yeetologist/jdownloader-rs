# Desktop & CLI Staged Integration Evidence (`feature/desktop-integration`)

Owner branch: `feature/desktop-integration` (branched from `rust-migration` at `5e3c1f9b`).
Scope: staged selective integration of verified checkpoints (`feature/media-yt-dlp-ffmpeg`, `feature/daily-collection`, `feature/daily-queue`), real-tool synthetic end-to-end verification, shared desktop shell/toolbar/properties/CLI composition, and coordinator handoff.

## 1. Selectively Imported Checkpoints (Original Commits Preserved)

All imports were applied via selective `git checkout` / `git diff | git apply --3way` onto `5e3c1f9b` (no automatic merges, no resets). Newer `AGENTS.md`, `rust/FEATURE_ROADMAP.md`, `rust/HANDOFF.md`, `rust/PORT_MAP.md`, and G1/G2/D1/D2 integrity and `GoFile::Flagged` safety controls were preserved intact.

1. **`feature/media-yt-dlp-ffmpeg`** (`2660b9bc..2a7a566d`: `4902dfce`, `80fc73e6`, `567d0565`, `f4c5e976`, `c50586d5`, `2a7a566d`) -> integrated at `0d628355`
   - Preserved `jd-cli` `Error::{Expected, WebPage, Size}` and `GoFile::Flagged` (`desktop_code = 40`) alongside `Error::Media`.
   - Retained Nix optional media packages (`jd-cli-media`, `jd-desktop-media`) and `media` devShell in `flake.nix` (**release-owner overlap flag**: coordinate `flake.nix` media wrapper targets with `feature/release-platforms`).
   - Reviewed and fixed in `cc9a93f0`:
     - `jd-cli media list --json` now returns `[]` cleanly when `catalog.db` has not been created yet instead of creating an empty database.
     - `jd-cli` `queued::cleanup` now removes `media-staging/media-job-<id>` on `Completed` and `Cancelled` transitions so cancelled media jobs do not leak staging directories.
     - Added real-tool synthetic loopback CLI tests (`rust/crates/jd-cli/tests/media.rs`) covering HLS `.m3u8`/`.ts` merge + `ffprobe` stream verification + `fail`/`rename` collision policies, live `pause` -> `resume` -> restart completion + `cancel` staging cleanup, and missing-tools (`JD_YTDLP`/`JD_FFMPEG`/`JD_FFPROBE` nonexistent) preservation of native direct HTTP downloads.
   - Desktop integration improvements in `cd484ae7`:
     - Wired `Cli::media_list()` on desktop boot/refresh (`Msg::RefreshQueued`) to surface media extractor badges in Downloads rows and full media properties (`Media source`, `Title`, `Variant`, `Duration`, `Playlist`) in the Downloads detail inspector.
     - Wired `Settings::auto_analyze_paste()` to `media::Msg::UrlChanged` (deduplicated per pasted URL, valid `http`/`https` only) and triggered `Msg::CheckTools` on boot and after saving tool path overrides in Settings.
     - Added live tool health indicator in the shared header (`Media: ready` / `Media: missing tools`).
     - Added CLI-backed desktop smoke test verifying missing tool overrides in `desktop-settings.json` report unavailable in `tools doctor` while native direct downloads continue working.

2. **`feature/daily-collection`** (`1ecd5d8c..917638ba`: `636ff62b`, `0f88ada7`, `3cb77ed2`, `f04715ac`, `4b3e209b`, `917638ba`) -> integrated at `21b5073d`
   - Independently verified Java fixture replay (`bash rust/tools/daily-collection-java.sh`: 15/15 matched), `daily_collection` integration & baseline tests (5/5), `collection` unit tests (3/3), and desktop LinkGrabber tests.
   - Re-measured baselines on this branch (unoptimized debug, Linux): `DAILY_COLLECTION_BASELINES paste_100_ms=275 import_1000_ms=2030 dryrun_10000x50rules_ms=837 clip_50_repeat_us=330 restart_1100_ms=311`.

3. **`feature/daily-queue`** (`1ecd5d8c..caab5f4f`: `642b363d`, `fe4fbc1f`, `6d921f83`, `2614654a`, `426aa0d5`, `caab5f4f`) -> integrated at `65c0ffd6`
   - Independently verified Java fixture replay (`bash rust/tools/daily-queue-java.sh`: 20/20 matched), `live_queue` tests (8/8), `live_queue_daemon` (1/1), `daemon` (3/3), and desktop table control/shortcut tests.
   - Extended `Catalog::remove_inactive` to also remove any matching `catalog_media` row via `media::remove(conn, raw_id)` so inactive media job removal stays consistent with `forget`.

4. **Unified Desktop Shell & CLI Composition** -> `c4ae1d62`
   - Added narrow `jd-cli [--state DIR] queue <status|start|pause|resume|stop-graceful|stop-safe|force-start|priority|move|stop-mark>` entry point (`rust/crates/jd-cli/src/live_queue.rs`) backed directly by `LiveQueueStore::submit` / `LiveQueueStore::open_exclusive` (never creates `live_queue.db` on read-only `status` when absent).
   - Wired `desktop`:
     - Boot-time persistence loading for LinkGrabber clipboard preferences and Packagizer/filter rules (`inbox::State::load(&cli.state)`).
     - Shared header badges for both Clipboard status (`inbox.clipboard_status_label()`) and Media tool health (`media.tool_summary()`).
     - `Cli::queue_command` connected to `table::Msg::Toolbar` (`Start`, `PauseToggle`, `GracefulStop`, `SafeStop`, `ToggleStopMark`) and `table::Msg::Context` (`OpenFolder`, `MoveUp`/`Down`/`Top`/`Bottom`, `SetPriority`, `ForceStart`).
   - Added mixed-links + live-controls desktop-to-CLI smoke test (`desktop_mixed_links_and_live_queue_controls_via_cli`) exercising native HTTP + real `yt-dlp`/`ffmpeg`/`ffprobe` media + `queue` priority/stop-mark/pause/resume/status in a single isolated state directory.

## 2. Verification Results (Raw Final Lines)

Actual installed tools exercised on isolated synthetic local loopback fixtures (no live media or personal state):
- `yt-dlp`: `2026.10.26`
- `ffmpeg` / `ffprobe`: `9.0.2`

### Java Reference Replays
- `bash rust/tools/javafirst.sh`: exit `0`
- `bash rust/tools/daily-collection-java.sh`: exit `0`
- `bash rust/tools/daily-queue-java.sh`: exit `0`

### Main Workspace (`rust/`)
- `cargo fmt --all -- --check`: exit `0`
- `cargo clippy --workspace --all-targets -- -D warnings`:
  `Finished \`dev\` profile [unoptimized] target(s) in 0.22s` (0 warnings)
- `cargo test --workspace`:
  - Total across all crates and test binaries: **803 passed; 0 failed; 0 ignored**
  - Key integrated suites:
    - `jd-cli` unit tests: `test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.39s`
    - `jd-cli` `tests/media.rs`: `test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 10.01s`
    - `jd-cli` `tests/live_queue_daemon.rs`: `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.26s`
    - `jd-cli` `tests/daemon.rs`: `test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.60s`
    - `jd-download` `tests/daily_collection.rs`: `test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.44s`
    - `jd-download` `tests/live_queue.rs`: `test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.00s`
    - `jd-media` `tests/media.rs`: `test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.12s`

### Desktop Workspace (`rust/desktop/`)
- `cargo fmt --all -- --check`: exit `0`
- `cargo clippy --workspace --all-targets -- -D warnings`:
  `Finished \`dev\` profile [unoptimized] target(s) in 0.18s` (0 warnings)
- `cargo test --workspace`:
  `test result: ok. 76 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 0.33s`
- `JD_DESKTOP_TEST_CLI=$CARGO_TARGET_DIR/debug/jd-cli cargo test -- --ignored`:
  `test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 76 filtered out; finished in 4.94s`
  - `cli::tests::offline_cli ... ok`
  - `inbox::check::tests::bulk_checks_are_bounded_and_cancellable_over_loopback ... ok`
  - `media::cli_integration_tests::desktop_media_end_to_end_via_cli ... ok`
  - `media::cli_integration_tests::desktop_missing_tools_reports_doctor_and_preserves_native_download ... ok`
  - `media::cli_integration_tests::desktop_mixed_links_and_live_queue_controls_via_cli ... ok`

## 3. Remaining Coordinator Checklist & Overlap Notes

- **Release/packaging overlap (`flake.nix`)**: `jd-cli-media`, `jd-desktop-media`, and the `media` devShell were retained from `feature/media-yt-dlp-ffmpeg` (`c50586d5`). Coordinate with `feature/release-platforms` before merging to `rust-migration`.
- **Q1–Q5 scheduler activation (`rust-migration`)**: Once Q1–Q5 lands on `rust-migration`, wire `live_queue::{effective_priority, sort_activation_requests, StopMark::is_reached, GlobalControl}` into the updated candidate activation loop in `queued.rs` / `scheduler.rs`.
- **Live OS clipboard & GUI rendering**: Synthetic clipboard traits, LinkGrabber rules, and desktop-to-CLI subprocess workflows are verified offline on Linux. Live Wayland/X11/Windows/macOS clipboard sessions, Windows/macOS bundles, and interactive `Ask` collision resolution modals remain deferred to target-platform/follow-up validation.
- **Shared docs (`AGENTS.md`, `rust/FEATURE_ROADMAP.md`, `rust/HANDOFF.md`, `rust/PORT_MAP.md`)**: Intentionally untouched on this branch per coordination rules; update when promoting this PR to `rust-migration`.
