# Daily Queue — Java-first recordings and evidence (`feature/daily-queue`)

Owner branch: `feature/daily-queue` (Agent B).
Scope boundary: live queue ordering, durable command/event model, priority, global low-speed pause, graceful/safe stop, constrained force start, stop marks, retry/reset/cancel/forget/delete, runtime statuses, and desktop Downloads table controls, context menus, keyboard handling, properties, and bandwidth/concurrency toolbar components.
Explicitly out of scope / owned by `rust-migration` (Java-first audit Q1–Q5): existing scheduler activation loop rewrite, per-host default switch, disk reservation cushion, and existing batch-loop replacement. Shared CLI `main.rs` and desktop `layout.rs` / `shell.rs` wiring is kept minimal with narrow tested integration hooks for coordinator integration.

## Java reference recordings (recorded before porting)

Replay command: `bash rust/tools/daily-queue-java.sh`
Harness: `rust/tools/daily_queue_java/DailyQueueCases.java`
Recorded fixture: `rust/fixtures/daily-queue-java.txt`

Java sources verified directly from unmodified `svn_trunk`:
- `svn_trunk/src/org/jdownloader/controlling/Priority.java`
- `svn_trunk/src/org/jdownloader/settings/GeneralSettings.java`
- `svn_trunk/src/jd/controlling/downloadcontroller/DownloadSession.java`
- `svn_trunk/src/jd/controlling/downloadcontroller/DownloadWatchDog.java`
- `svn_trunk/src/jd/controlling/downloadcontroller/DownloadLinkCandidateSelector.java`

Recorded outputs (20/20 cases):
- `Priority.values()` order and signed IDs: `HIGHEST=3,HIGHER=2,HIGH=1,DEFAULT=0,LOW=-1,LOWER=-2,LOWEST=-3`.
- `Priority.getPriority(int)` clamping: values `< -3` clamp to `-3` (`LOWEST`), values `> 3` clamp to `3` (`HIGHEST`).
- `DownloadWatchDog.sortActivationRequests`: effective link priority uses `link.getPriorityEnum()`, falling back to `filePackage.getPriorityEnum()` only when the link priority is `DEFAULT (0)`. Stable bucket sort preserves input order within each priority bucket (`c,a,e,d,b`).
- `GeneralSettings` defaults: `pause_speed=10240` B/s, `max_downloads=3`, `max_forced=5`, `max_per_host=1`, `per_host_enabled=false`, `speed_limit_enabled=false`, `speed_limit=51200`.
- `DownloadWatchDog.pauseDownloadWatchDog`: pure runtime state that does not mutate persisted regular speed limit or enabled flag; effective speed limit is `pause_speed` while paused, regular limit if enabled, else `0` (unlimited).
- `DownloadSession` stop mark:
  - `NONE`: `set=false`, `reached=false`.
  - `HIDDEN`: `set=true`, `reached=true`.
  - `RANDOM` when idle: resolves to `HIDDEN` (`reached=true`); toggling `RANDOM` when any mark is set clears to `NONE`.
  - Link stop mark: `isStopMark(link)=true`, `isStopMark(otherLink)=false`, `isStopMark(parentPackage)=true`.
  - Link reached when disabled, skipped, finished, removed, or has candidate history — except when the latest history entry is `IP_BLOCKED` within 60 seconds (`reached=false` fresh, `reached=true` stale >= 60s).
  - Package stop mark: `isStopMark(pkg)=true`, `isStopMark(childLink)=false`; reached only when package is removed or all children are reached.
  - Session restart: unreached stop mark is carried to the new session; reached stop mark resets to `NONE`.
  - Removing a link or package that is the active stop mark transitions it to `HIDDEN` (`DownloadWatchDog:5068–5115`).
