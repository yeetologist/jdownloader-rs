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
