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

## Phase 2 — mirrors (`9ded4182`)

Java reference recorded on the branch (`MirrorPackage`, `DownloadWatchDog` mirror handling; `mirrors-java.sh` 49/49 here). Mirror groups run before ordinary jobs in each batch, after live commands drain.

- Fixed: the branch filtered catalog jobs whose IDs matched mirror member IDs, but member IDs come from `mirrors.db`, so ordinary job 1 was hidden whenever mirror member 1 existed (`mirror_member_ids_do_not_hide_catalog_jobs_with_the_same_number`).
- Fixed: the daemon watched only `catalog.db`, so mirror groups added while idle never started (`daemon_downloads_a_mirror_group_registered_while_idle` fails before, passes after).
- Limitation: CLI and daemon only; no desktop mirror UI.

## Phase 3 — timed scheduler and Folder Watch (`77051a41`)

Java reference: `jd.controlling.downloadcontroller.DownloadWatchDog.stopDownloads`, Scheduler extension `ActionHelper`, `FolderWatchExtension` (branch evidence `schedule-watch.md`).

- Scheduled stop now pauses running and queued jobs resumably and requests a live safe stop, instead of cancelling running jobs. A scheduled start also starts the live queue; a live start or resume releases the scheduler's pause gate (`scheduled_stop_pauses_resumably_and_a_live_start_releases_the_gate`).
- Concurrency changes create a desktop-compatible version 4 settings file with the Q1 per-host default and one connection.
- Folder Watch imports pass through the LinkGrabber deny filters.
- Open decisions: Folder Watch imports go straight to the queue (the branch's tested behavior), and the default watch output is `<state>/downloads`.

## Phase 4 — event automation (`8f1977f6`)

Java reference: EventScripter triggers and `pauseDownloadWatchDog` (`event-actions-java.sh` matches).

- Automation runs after each start batch from the Q2 activation outcomes; the pause action submits a live global pause (`pause_action_after_a_completed_download_pauses_the_live_queue`).
- Desktop Settings shows the rule editor with trigger and action pickers; create, toggle, remove and power consent go through `jd-cli rules` (`automation_editor_saves_toggles_and_lists_rules_via_cli`).
- Power and media conversion actions remain inert, as on the branch.

## Phase 5 — legacy import (`1b0e1abb`)

Java reference: `PackagizerSettings`/`LinkFilterSettings` list files recorded by the branch harness (`rust/tools/legacy_import_java/`).

- Imported Packagizer and filter rules keep filename, host and source conditions and feed the live collection evaluator; accept rules act as filter exceptions, as in `LinkFilterController`. Rollback removes them (`imported_java_rules_drive_live_collection_until_rolled_back`).
- Preferences import keeps Q1: missing `maxdownloadsperhostenabled` means disabled; settings are written as version 4.
- Catalog jobs are now registered in the live order (unpackaged under "Various files"), so live priority, move, enable and skip commands reach ordinary jobs; a job is deferred when a waiting job in the same batch now outranks it (`daemon_applies_priority_to_ordinary_jobs_while_a_transfer_runs`).
- Desktop Settings shows the import wizard with existing-file confirmations (`wizard_previews_applies_and_rolls_back_through_the_cli`).

## Phase 6 — browser companion (`f7264cde`)

Java reference: `ExternInterfaceImpl.cleanupPackageName` (branch). Native Messaging replaces the port-9666 listener; no transport parity claim.

- With media integrated, the host advertises `media_pipeline` and queues media-intent links with `jd-cli media add` into the desktop's default download directory; without it the request is refused, as in the desktop media grabber (`media_intent_queues_through_the_media_pipeline_into_the_default_directory`, generated HLS over loopback).
- Extension: `npm run build` and `npm test` 11/11 with Node 24, including the framed Node → host → `jd-cli` round trip. No browser registration and no live browser session.

## Phase 7 — release platforms (`d5770f5d`)

- `flake.nix` uses the release branch's media packaging. `x86_64-darwin` stays out of Nix `systems`: the pinned nixpkgs refuses to evaluate it (checked offline). `nix flake show --offline --all-systems` evaluates.
- Linux x86_64 debug pair: standard and media bundles are byte-reproducible, `SHA256SUMS` verify, offline smoke passes for both, and media upgrade from standard passes. `test_bundle.py` and `test_workflows.py` pass.
- Unverified: macOS, Windows and Linux ARM64 builds and launchers, remote CI and a full `nix flake check` build.

## Phase 8 — combined regression

`crates/jd-cli/tests/combined.rs`: collect with a deny filter and Packagizer priority → promote → daemon download → kill mid-transfer → live priority edit → recovery → published bytes → history (10/10 repeated runs). Desktop-to-CLI tests with `JD_DESKTOP_TEST_CLI` (9/9) cover mixed links, live queue controls, generated media, filtered links, synthetic clipboard, automation and legacy import. `jd-cli` media tests use generated media with local `yt-dlp` 2026.10.26 and FFmpeg.

## Final verification (`9ca93825`)

- `cargo fmt --all -- --check`: exit 0 (both workspaces).
- `cargo clippy --workspace --all-targets -- -D warnings`: `Finished` with no warnings (both workspaces).
- `cargo test --workspace`: 882 passed, 0 failed. Desktop: `test result: ok. 82 passed; 0 failed; 9 ignored`; with `JD_DESKTOP_TEST_CLI`: `test result: ok. 9 passed; 0 failed`.
- `javafirst.sh`, `daily-collection-java.sh`, `daily-queue-java.sh`, `mirrors-java.sh`, `event-actions-java.sh`: exit 0. `verify.sh`: exit 0, 24 gates passed.

## Known issues and open decisions

- `jd-download` `tests/transport.rs` `partially_read_body_does_not_poison_next_request` fails about 2.5% of runs under CPU load (16/640). The code and test are unchanged since `rust-migration`; the second request appears to reuse the first, server-closed connection.
- Not wired: by-file Packagizer/filter passes; desktop UI for mirrors, schedules and Folder Watch; CI step for the browser extension tests; the browser host is not in portable bundles.
- Open decisions: Folder Watch target (queue or LinkGrabber) and default output; whether one-shot `start` should apply pending live commands (now daemon only); forced jobs share the normal slot limit.
