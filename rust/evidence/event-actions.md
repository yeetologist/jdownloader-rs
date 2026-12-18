# Safe Declarative Event Automation (`feature/event-actions`)

Base commit: `5e3c1f9b` (`rust-migration`)

## Java-First Reference Analysis & Recordings

Inspected Java sources (read-only):
- `svn_trunk/src/org/jdownloader/extensions/eventscripter/EventScripterExtension.java`
- `svn_trunk/src/org/jdownloader/extensions/eventscripter/EventTrigger.java`
- `svn_trunk/src/org/jdownloader/extensions/eventscripter/ScriptEntry.java`
- `svn_trunk/src/org/jdownloader/extensions/eventscripter/EventScripterConfig.java`
- `svn_trunk/src/org/jdownloader/extensions/shutdown/ShutdownExtension.java`
- `svn_trunk/src/org/jdownloader/extensions/shutdown/ShutdownThread.java`
- `svn_trunk/src/org/jdownloader/extensions/shutdown/ShutdownConfig.java`
- `svn_trunk/src/org/jdownloader/extensions/shutdown/ShutdownInterface.java`
- `svn_trunk/src/org/jdownloader/extensions/shutdown/Mode.java`

Recorded observable Java defaults with `rust/tools/event_actions_java/EventActionsCases.java` and `rust/tools/event-actions-java.sh` into `rust/fixtures/event-actions-java.jsonl`:
- `ScriptEntry` defaults: `enabled=false`, `eventTrigger=NONE`, empty trigger settings.
- `EventTrigger` sync defaults: `ON_DOWNLOAD_CONTROLLER_START`, `ON_DOWNLOAD_CONTROLLER_STOPPED`, `ON_PACKAGE_FINISHED`, `ON_ARCHIVE_EXTRACTED` support synchronous mode (`default_sync=false`); `ON_NEW_FILE`, `ON_DOWNLOADS_PAUSE`, `ON_DOWNLOADS_RUNNING`, `ON_DOWNLOADS_STOPPED`, `NONE` are asynchronous.
- `ShutdownConfig` defaults: `isShutdownActive()=false`, `isShutdownActiveByDefaultEnabled()=false` (disarms after trigger), `isShowWarningDialog()=true`, `isForceShutdownEnabled()=false`, `getShutdownMode()=SHUTDOWN`, `getCountdownTime()=60` with `@SpinnerValidator(min=5, max=600, step=10)`.
- `Mode` enum: `SHUTDOWN`, `LOGOFF`, `STANDBY`, `HIBERNATE`, `CLOSE`.
- `ShutdownExtension.onStateChange` & `ShutdownThread.run` guardrails: bypasses when no downloads started in session, cancels if watchdog is running/paused/stopping, waits for extraction jobs and veto checks, shows cancellable warning dialog before calling `ShutdownInterface.requestMode`.

### Deliberate Differences vs Java
1. **No arbitrary JavaScript / shell execution**: `EventScripterExtension` executes Rhino JavaScript (`ScriptThread`). Rust intentionally forbids arbitrary scripts/commands and provides only typed, schema-versioned (`SCHEMA_VERSION = 1`) declarative triggers, conditions, and approved actions.
2. **Fail-closed power guardrails**: Power actions are off by default, require separate explicit consent (`PowerConsent`) with timestamp and mode allowlist, require verified success (`all_verified_success=true`, `completed_jobs_in_run > 0`, zero pending/running jobs, zero active extractions/conversions), enforce a cancellable countdown (`5..=600`s, default `60`s), disarm after trigger by default, and fail closed on uncertain work state, clock skew, stale/missed events, or process restart (`recover_on_restart`).
3. **Bounded loop/rate/dedup controls**: Enforces hard-capped recursion depth (`<= 3`), per-event action budget, sliding-window rate limits, dedup ledger, and atomic file persistence with crash/restart recovery (`in_flight` & `pending_power`).

## Implemented Surface

- Core library (`rust/crates/jd-download/src/automation/`):
  - `model.rs`: `RuleSet` (v1), `Rule`, `TriggerKind` (`None`, `FileCompleted`, `PackageCompleted`, `TransferFailed`, `LowDiskSpace`, `AllWorkDone`, `MediaReady`), `ConditionSet` (`TextPredicate` with `Exact`/`Contains`/`StartsWith`/`EndsWith`/`Wildcard`, `SizeBound`, extensions, `FailureFilter`, `free_bytes_below`, `MediaKind`, `require_all_verified_success`), `ActionSpec` (`Notify`, `MoveToApprovedDestination`, `PauseQueue`, `ExtractArchive`, `ConvertMediaPreset`, `PowerAction`), `ApprovedRoot`, `PowerConsent`, `ExecutionLimits`.
  - `adapters.rs`: Narrow safe adapter traits (`Notifier`, `QueueController`, `DestinationMover`, `ArchiveExtractor`, `MediaConverter`, `PowerExecutor`) with real local implementations (`ApprovedDestinationMover` using `destination::Root` + no-clobber staging, `LocalArchiveExtractor` using `archive::extract_with`) and inert fakes (`RecordingNotifier`, `FakeQueueController`, `InertMediaConverter`, `InertPowerExecutor`).
  - `power.rs`: `evaluate_power_gate`, `check_work_state`, `PowerCountdown`, `PowerBlockReason`, `CountdownStatus`.
  - `store.rs`: `AutomationStore` (locked atomic JSON persistence for `rules.json` and `ledger.json`, `recover_on_restart`).
  - `engine.rs`: `AutomationEngine` (`dry_run`, `dispatch`, `tick_power_countdown`).
  - `queue_bridge.rs`: `event_from_bus_event`, `low_disk_event`, `work_state_from_catalog`, `QueueAutomationTracker`.
  - `scheduler_bridge.rs`: Typed `ScheduledActionRequest`, `ScheduledActionOutcome`, `run_scheduled_action` for `feature/schedule-watch`.
- Headless CLI (`rust/crates/jd-cli/src/automation.rs`, minimal hooks in `main.rs`, `commands.rs`, `queued.rs`):
  - `jd-cli [--state DIR] rules list|add-root|create|edit|remove|enable|disable|test|dry-run|power-consent|history|recover ...`
  - Opt-in queue hook in `queued::start` (no-op unless at least one rule is enabled).
- Desktop GUI component (`rust/desktop/src/automation.rs`, single `mod automation;` declaration in `rust/desktop/src/main.rs`):
  - Self-contained `iced` `AutomationEditorState`, `AutomationMessage`, `ActionDraft`, `CountdownBanner`, rule editor form, validation, CLI argument builders, explicit power-consent toggle, and cancellable countdown banner.

## Integration Instructions for Coordinators

- **`feature/desktop-integration`**: Wire `desktop::automation::AutomationEditorState` into a tab/panel in `shell.rs`/`view.rs` and dispatch `build_create_cli_args()` / `build_power_consent_cli_args()` through `desktop::cli::Cli`. Remove `#[allow(dead_code)]` on `mod automation;` in `rust/desktop/src/main.rs` once wired.
- **`feature/schedule-watch`**: Call `jd_download::automation::run_scheduled_action(&store, &request, &mut adapters, now_unix_secs)` to execute typed scheduled actions with missed-schedule/clock-skew fail-closed checks, deduplication, and power consent enforcement.
- **`feature/daily-collection` / `feature/media-yt-dlp-ffmpeg`**: When merged, `MediaConverter` can be backed by the approved ffmpeg preset adapter and `TextPredicate` can optionally share predicate types if unified.

## Verification Evidence

- Java reference check: `bash rust/tools/event-actions-java.sh` → exit 0 (12 JSONL reference cases match).
- `rust/`:
  - `cargo fmt --all -- --check` → exit 0
  - `cargo clippy --workspace --all-targets -- -D warnings` → exit 0 (`Finished dev profile [unoptimized] target(s) in 7.95s`)
  - `cargo test --workspace` → exit 0 (139 test binaries/suites, **784 passed, 0 failed, 0 ignored**)
    - `jd-download` `tests/event_automation.rs`: `test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s`
    - `jd-cli` `tests/event_automation_cli.rs`: `test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s`
    - `jd-cli` `tests/commands.rs`: `test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s`
- `rust/desktop/`:
  - `cargo fmt --all -- --check` → exit 0
  - `cargo clippy --workspace --all-targets -- -D warnings` → exit 0 (`Finished dev profile [unoptimized] target(s) in 4.11s`)
  - `cargo test --workspace` → exit 0 (`test result: ok. 66 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.35s`; includes 2 new `automation::tests::*` tests; the 2 ignored tests are pre-existing `JD_DESKTOP_TEST_CLI` tests)

## Remaining Boundaries

- Real OS power commands (`systemctl`, `shutdown.exe`, `pmset`) are intentionally not invoked; only the `PowerExecutor` trait and `InertPowerExecutor` test double are wired.
- Real media conversion execution awaits integration of `feature/media-yt-dlp-ffmpeg` via the `MediaConverter` trait.
- Shared desktop shell tab wiring is left to `feature/desktop-integration`.
