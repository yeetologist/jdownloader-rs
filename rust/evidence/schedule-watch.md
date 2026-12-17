# Timed Scheduler and Folder Watch — Java-first Baseline and Evidence

Branch: `feature/schedule-watch` (base `5e3c1f9b` on `rust-migration`).

## Scope and Coordination Boundary

- **Owned by `feature/schedule-watch`**: daemon-side persistent timed schedules (`jd_download::schedule`), Folder Watch ingestion (`jd_download::folderwatch`), narrow typed queue control dispatch, minimal daemon loop integration (`jd-cli/src/daemon.rs`), and CLI management (`schedule` and `watch` subcommands).
- **Not owned / explicitly excluded**:
  - No second daemon or competing concurrency scheduler (`jd_download::scheduler` remains untouched).
  - No event automation engine, scripted triggers, or OS power actions (owned by `feature/event-actions`).
  - No personal folder scanning, no OS cron/systemd registration, no live services.
  - No edits to shared `rust/FEATURE_ROADMAP.md` or desktop shell.

## Java-first Behavioral Recording

### JVM Execution Boundary

`SchedulerExtension` and `FolderWatchExtension` in `svn_trunk` are tightly coupled to `DownloadWatchDog`, `LinkCollector`, `ContainerPluginController`, `CFG_SCHEDULER`, `CFG_FOLDER_WATCH`, and `org.appwork.*` runtime classes that are not built as standalone jars in this repository. Therefore, this baseline records exact observable behavior from reading the Java source and verifies our Rust implementation against synthetic offline inputs derived from the Java source. No live-JVM parity claim is made.

### 1. Java `SchedulerExtension`

Java sources inspected:
- `svn_trunk/src/org/jdownloader/extensions/schedulerV2/SchedulerExtension.java`
- `svn_trunk/src/org/jdownloader/extensions/schedulerV2/SchedulerConfig.java`
- `svn_trunk/src/org/jdownloader/extensions/schedulerV2/model/ScheduleEntryStorable.java`
- `svn_trunk/src/org/jdownloader/extensions/schedulerV2/helpers/ActionHelper.java`
- `svn_trunk/src/org/jdownloader/extensions/schedulerV2/actions/*.java`

Recorded Java behavior:
1. **Persistence**: `SchedulerConfig.getEntryList()` stores `List<ScheduleEntryStorable>` (`id`, `enabled`, `name`, `actionID`, `actionConfig`, `timeType`, `timestamp`, `intervalMinute`, `intervalHour`, `selectedDays`).
2. **Polling loop**: `Executors.newScheduledThreadPool(1).scheduleAtFixedRate(this, 60 - second, 60, SECONDS)` checks `needsRun(entry)` once per minute.
3. **Trigger types (`ActionHelper.TIME_OPTIONS`)**:
   - `ONLYONCE`: fires when `Math.abs(timestamp * 1000 - nowMs) < 30_000`.
   - `SPECIFICDAYS`: fires when local `DAY_OF_WEEK` is in `selectedDays` and local `HOUR_OF_DAY`/`MINUTE` match `timestamp`.
   - `HOURLY`: fires when local `MINUTE` matches `timestamp` within 30 s.
   - `CHOOSEINTERVAL`: fires when `(nowMin - startMin) % (60 * intervalHour + intervalMinute) == 0`.
4. **Queue/limit actions**:
   - `START_DOWNLOAD` -> `DownloadWatchDog.startDownloads()`
   - `PAUSE_DOWNLOADS` -> `DownloadWatchDog.pauseDownloadWatchDog(true)`
   - `UNPAUSE_DOWNLOAD` -> `DownloadWatchDog.pauseDownloadWatchDog(false)`
   - `STOP_DOWNLOAD` -> `DownloadWatchDog.stopDownloads()`
   - `SET_DOWNLOADSPEED` -> enables and sets global speed limit
   - `DISABLE_SPEEDLIMIT` -> disables global speed limit
   - `SET_CONNECTIONS` -> sets `MAX_SIMULTANE_DOWNLOADS`
   - `SET_CHUNKS` -> sets `MAX_CHUNKS_PER_FILE`
   - Out of scope here: reconnect, captcha service, account enable/disable, JDownloader restart.

Intentional Rust improvements over Java `SchedulerExtension`:
- **Injectable clock & IANA timezone/DST**: Java uses ambient `Calendar.getInstance()`. Rust uses an injectable `Clock` and `chrono_tz::Tz` with explicit DST policies (`NextValid` or `Skip` for spring-forward gaps; `Earliest` or `Latest` for fall-back ambiguity, never firing twice for the same local wall-clock slot).
- **Interval safety**: Rust rejects zero intervals and never fires before `start_utc` (Java's modulo fires before `startMin` and throws `ArithmeticException` on `0`).
- **Startup triggers & active windows**: Rust adds `Startup` (deduplicated per daemon boot) and optional local `ActiveWindow` (supporting overnight ranges).
- **Missed-run policy & restart-safe deduplication**: Rust persists claimed `(schedule_id, slot_key)` rows in `schedules.db` with `UNIQUE(schedule_id, slot_key)`, defaulting to `MissedRunPolicy::Skip` (no surprise catch-up storms) with opt-in `RunOnceIfMissed { max_delay_secs }`.

### 2. Java `FolderWatchExtension` and `.crawljob`

Java sources inspected:
- `svn_trunk/src/org/jdownloader/extensions/folderwatchV2/FolderWatchExtension.java`
- `svn_trunk/src/org/jdownloader/extensions/folderwatchV2/FolderWatchConfig.java`
- `svn_trunk/src/org/jdownloader/extensions/folderwatchV2/CrawlJobStorable.java`
- `svn_trunk/src/org/jdownloader/extensions/folderwatchV2/explain.txt`
- `svn_trunk/src/org/jdownloader/controlling/Priority.java`

Recorded Java behavior:
1. **Polling**: Default interval `10_000` ms, default folder `"folderwatch"`. Non-recursive `folder.listFiles()`, skips 0-byte files.
2. **`.crawljob` formats**:
   - **JSON array**: if trimmed content starts with `[`, parsed as `ArrayList<CrawlJobStorable>`.
   - **Property format**:
     - `#` lines are comments.
     - Bare lines starting with a URL protocol accumulate into `rawFile` text.
     - Lines without `=` (or `=` at index 0), including blank lines and `->NEW ENTRY<-`, finalize the current entry if `text` is non-empty.
     - Duplicate key within the same entry starts a new entry.
     - Special key `resttext` (case-insensitive) appends the remainder of the line and all subsequent non-empty lines into `text`.
     - String values unescape JSON/backslash escapes (`\\` -> `\`).
     - `BooleanStatus`: `TRUE`, `FALSE`, `UNSET`, `null` -> `UNSET`.
     - `Priority`: `HIGHEST` (3), `HIGHER` (2), `HIGH` (1), `DEFAULT` (0), `LOW` (-1), `LOWER` (-2), `LOWEST` (-3).
3. **Post-import file handling**: Java's `finally { move(file); }` moves files into `<parent>/added/<name>` (with `.1`, `.2` suffixes on collision) even when parsing or importing throws an exception.

Intentional Rust improvements over Java `FolderWatchExtension`:
- **Explicit local watch roots only**: no default scanning of personal or ambient directories.
- **Supported formats**: `.txt`, `.urls`, `.json`, and compatible `.crawljob` (both property and JSON array forms). Unknown/script extensions are rejected.
- **Unsupported `.crawljob` options reported explicitly**: `extractAfterDownload`, `extractPasswords`, `downloadPassword`, `overwritePackagizerEnabled`, `setBeforePackagizerEnabled`, `deepAnalyseEnabled`, `addOfflineLink`, and unknown keys are recorded in structured diagnostics instead of silently dropped.
- **Safety & stability**: symlink and path traversal rejection, bounded file size and entry counts, stability check across observations before ingesting partially written files.
- **Durable idempotency & retention**: SHA-256 content ledger in `folderwatch.db` prevents duplicate imports across crashes/restarts; files are moved to optional `processed_dir` *only after* durable import succeeds; rejected files are retained with persisted diagnostics.

## Integration Instructions for Coordinator (`feature/desktop-integration`)

(Updated upon completion of implementation and tests.)

## Rust Implementation Map

| Java reference | Rust module / symbol | Notes |
| --- | --- | --- |
| `SchedulerExtension`, `ScheduleEntryStorable`, `ActionHelper` | `jd_download::schedule::{ScheduleStore, ScheduleSpec, ScheduleEntry, Trigger, DstPolicy, ActiveWindow, MissedRunPolicy, ScheduleAction, ActionDispatcher, Clock, ManualClock, SystemClock}` | Persisted in `<state>/schedules.db` via Turso SQLite; `UNIQUE(schedule_id, slot_key)` guarantees restart-safe deduplication; IANA timezone + DST via `chrono-tz`. |
| `FolderWatchExtension`, `FolderWatchConfig`, `CrawlJobStorable`, `explain.txt` | `jd_download::folderwatch::{WatchStore, WatchRootSpec, WatchRoot, FileFormat, parse_content, ImportJob, UnsupportedOption, ImportRecord, JobImporter}` | Persisted in `<state>/folderwatch.db`; supports `.txt`, `.urls`, `.json`, and `.crawljob` (property + JSON array); explicit unsupported option diagnostics; symlink/path/size/stability checks; SHA-256 idempotent dedup; optional `processed_dir` move only after durable import; rejected items retained with diagnostics. |
| Daemon loop + queue controls | `jd-cli/src/schedule_watch.rs::{step, QueueDispatcher, CatalogImporter, is_queue_paused}`, `jd-cli/src/daemon.rs::run` | Integrated into the existing `jd-cli daemon` loop; no second daemon or concurrency scheduler. |
| CLI management | `jd-cli/src/schedule_watch_cli.rs::{run_schedule, run_watch}` | Registered via minimal hooks in `commands.rs` and `queued.rs`. |

## Measured Verification Evidence

Commands run from `rust/` with `CARGO_BUILD_JOBS=1` and isolated `CARGO_TARGET_DIR`:
- `cargo fmt --all -- --check`: exit 0
- `cargo clippy --workspace --all-targets -- -D warnings`:
  - `Finished 'dev' profile [unoptimized] target(s) in 0.28s` (0 warnings)
- `cargo test --workspace`:
  - Total: **140 suites, 785 passed, 0 failed, 0 ignored**
  - Raw final lines for feature test suites:
    - `jd-download/tests/schedule.rs`: `test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s`
    - `jd-download/tests/folderwatch.rs`: `test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s`
    - `jd-cli` unit tests (includes `schedule_watch::tests::daemon_step_combines_watch_schedule_running_job_and_crash_recovery`): `test result: ok. 20 passed; 0 failed; 0 ignored; 0 measured; 19 filtered out; finished in 0.10s`
    - `jd-cli/tests/commands.rs` (includes `parses_schedule_and_watch_subcommands`): `test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s`
    - `jd-cli/tests/schedule_watch.rs`: `test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.32s`

## Integration Instructions for Coordinator (`feature/desktop-integration`)

1. **Minimal shared-file touchpoints**:
   - `rust/crates/jd-cli/src/main.rs`: adds `mod schedule_watch; mod schedule_watch_cli;` and `Error::Schedule` / `Error::Watch`.
   - `rust/crates/jd-cli/src/commands.rs`: adds `Command::Schedule(Vec<OsString>)` and `Command::Watch(Vec<OsString>)`.
   - `rust/crates/jd-cli/src/queued.rs`: dispatches `Command::Schedule` and `Command::Watch` to `schedule_watch_cli`.
   - `rust/crates/jd-cli/src/daemon.rs`: invokes `schedule_watch::step(root, &SystemClock, &boot_id)` on each daemon tick and respects `step.queue_paused` / `step.start_requested`.
2. **Desktop UI wiring**:
   - Desktop panels can invoke `jd-cli --state <DIR> schedule ...` and `jd-cli --state <DIR> watch ...` or link directly against `jd_download::schedule::ScheduleStore` and `jd_download::folderwatch::WatchStore` on `<state>/schedules.db` and `<state>/folderwatch.db`.
3. **Remaining boundaries / non-goals**:
   - No live-JVM replay of `SchedulerExtension` / `FolderWatchExtension` (blocked by full JDownloader/AppWork runtime coupling in `svn_trunk`).
   - `.crawljob` extraction/password/packagizer/deep-analysis keys are reported as `UnsupportedOption` diagnostics rather than silently executed.
   - Event automation triggers and OS power actions remain with `feature/event-actions`.
