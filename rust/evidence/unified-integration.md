# Unified integration (`integration/unified`)

Local staging branch from `rust-migration` `02052658`. Not promoted. Worker reports were used as references only; every claim below was rerun here. Custom comparisons are not rust-anything gates.

## Baseline (`02052658`)

`cargo fmt`/strict Clippy clean; `cargo test --workspace` 787 passed; desktop 64 passed, 2 ignored; `bash rust/tools/javafirst.sh` exit 0.

## Phase 1 — desktop integration, media, collection and live queue

Merged `feature/desktop-integration` `f0cc3cd6`. It carries adapted checkpoints of `feature/media-yt-dlp-ffmpeg` `2a7a566d`, `feature/daily-collection` `917638ba` and `feature/daily-queue` `caab5f4f`. A file-by-file audit found every file of the three originals either identical in `f0cc3cd6` or extended there; the only unique original content not carried was the media allowance in `AGENTS.md` and the `MEDIA_PROGRESS.md` links, restored in the docs checkpoint. The originals were not merged again.

Reconciled with the Java-first fixes:

- `queued.rs`: kept Q2 slot-time activation and immediate outcome persistence; media jobs dispatch from the same `activate` path.
- Desktop settings keep the Q1 per-host toggle; the media paste preference is a bool-compatible enum so `desktop-settings.json` is unchanged.
- `DailyCollectionCases.java` moved to `rust/tools/daily_collection_java/` because `verify.sh` compiles `rust/tools/*Cases.java` without `svn_trunk` and failed after the merge.

### Live queue at activation

Java reference: `DownloadWatchDog.nextDownloadLinkCandidate`, `canRemove`, `activateDownloads` (forced links first, normal links only until `isStopMarkReached`), `DownloadSession.isStopMarkReached` and the session restart rule, recorded in `fixtures/daily-queue-java.txt`.

Rust: `crates/jd-cli/src/activation.rs` with `queued::activate`.

- Queued jobs follow the persisted live order and start by effective priority (link priority, package fallback).
- Skipped jobs never start; disabled jobs start only when forced. Forced jobs start before normal jobs and ignore the stop mark.
- A job stop mark is reached once that job has been attempted, finished, disabled, skipped or removed; a package mark when all its jobs are. No new normal job starts after that.
- The daemon drains live commands every second during a batch, finishes graceful and safe stops when the batch ends, stops and clears a reached mark, and stops and clears a hidden mark while idle. A new `start` session clears a reached mark.
- Deliberate differences: live commands are applied only by the daemon (one-shot `start` keeps them pending, as the existing desktop media test expects); forced jobs share the normal slot limit instead of `max_normal + max_forced`; jobs added while a batch runs start in the next batch; a paused job has no attempt history.
- Tests: `crates/jd-cli/tests/live_activation.rs` (3) fail on the merge commit and pass after wiring; `daily-queue-java.sh` 20/20.

### LinkGrabber rules and clipboard

Java reference: `LinkCollector` drops by `LinkFilterController.dropByUrl` before `PackagizerController.runByUrl`; `ClipboardMonitoring` default `CLIPBOARD_SKIP_MODE.ON_STARTUP` skips the first content of the first monitoring session.

- `crates/jd-cli/src/collection.rs` reads the desktop editor's `collection-rules.json` and compiles it into the Java-verified engine (`daily-collection-java.sh` 15/15). The rule pattern is matched against `host + path`, as in the desktop preview. Deny filters run when links are collected; matches go to a bounded `filtered-links.json` (`filtered`, `restore-filtered`, `clear-filtered`). Packagizer package, folder, file name and priority apply when a link is promoted without an explicit package or output; a missing package is created only with an absolute folder.
- Desktop: the Filtered tab loads, restores and clears through the CLI; clipboard monitoring polls once per second while enabled, deduplicates, collects through the CLI, notifies and arms the opt-in auto-confirm countdown.
- Tests: `tests/collection_rules.rs`, desktop `rule_editor_filters_reach_the_cli_and_restore` and `synthetic_clipboard_text_is_collected_filtered_and_armed` (opt-in `JD_DESKTOP_TEST_CLI`), synthetic clipboard unit test. No live clipboard session.
- Not wired: by-file Packagizer/filter passes after availability checks, rule conditions beyond the desktop editor's single pattern, the `GrabberStore` and `ClipboardMonitor` in `jd-download` (the CLI inbox remains the LinkGrabber store).

### Verification

`fmt` and strict Clippy clean in both workspaces; `cargo test --workspace` 823 passed; desktop 77 passed, 7 ignored, and 7/7 ignored tests with `JD_DESKTOP_TEST_CLI`; `javafirst.sh`, `daily-collection-java.sh`, `daily-queue-java.sh` exit 0; `verify.sh` passed (24 gates).
