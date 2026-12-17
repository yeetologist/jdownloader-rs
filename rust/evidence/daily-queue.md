# Daily Queue — Java-first recordings, implementation evidence, and handoff (`feature/daily-queue`)

Owner branch: `feature/daily-queue` (Agent B).
Base branch: `rust-migration` (checked read-only at `5e3c1f9b`; Q1–Q5 scheduler activation, per-host default switch, and disk-reservation fixes remain owned by the active Java-first agent on `rust-migration` and were NOT duplicated here).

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

## Implemented vertical slices and tested commits

1. `642b363d` — `test(queue): record Java priority, pause-speed, and stop-mark references`
   - Added `rust/tools/daily-queue-java.sh`, `rust/tools/daily_queue_java/DailyQueueCases.java`, and `rust/fixtures/daily-queue-java.txt`.
2. `fe4fbc1f` — `feat(queue): add durable live queue store, priority, stop marks, and command coordinator`
   - `rust/crates/jd-download/src/live_queue/`: `priority.rs`, `stop_mark.rs`, `runtime.rs`, `commands.rs`, `reorder.rs`, `store.rs`, `ops.rs`.
   - Narrow non-breaking additions to `Catalog` (`update_output`, `reset_to_queued`, `remove_inactive`) and serde derives on `JobId`.
   - Covers: 7-level priority `-3..=3` with package fallback and stable bucket sort; durable Turso persisted order separate from visual sorting; multi-select up/down/top/bottom/drag-and-drop (`Before`/`After`/`ToIndex`); move between packages; merge/split; stop marks by stable job/package ID including 60s `IP_BLOCKED` exception, `HIDDEN` on removal, and restart carry/clear; honest `RuntimeStatus` variants without unnecessary DB schema variants; global low-speed pause (`10240` B/s default preserving regular limit even when regular limit is edited while paused); graceful/safe stop; constrained force start (`max_normal + max_forced`, never bypassing disabled/provider/disk/integrity/safety/cooldown gates); waiting-job safe rename/destination (refusing active job relocation and disk/catalog collisions); retry preserving partials vs reset requiring confirmation and safe cleanup; cancel vs forget (never deletes disk files) vs delete (explicit confirmation).
   - Verified by `rust/crates/jd-download/tests/live_queue.rs` (8 tests including Java fixture parity, 64 concurrent command tasks, and 1,000-job reorder + reopen).
3. `6d921f83` & `426aa0d5` — `feat(daemon): drain live queue commands in single authoritative daemon` + `fix(queue): hold exclusive file lock across multi-process Turso handle lifetime`
   - Extended single authoritative daemon (`rust/crates/jd-cli/src/daemon.rs`) with `drain_live_commands` hook; never creates idle databases when `live_queue.db` is absent; uses `LiveQueueStore::open_exclusive` and `LiveQueueStore::submit` advisory file locks for deterministic multi-process Turso access.
   - Verified by `rust/crates/jd-cli/tests/live_queue_daemon.rs` (5 consecutive loopback daemon runs exercising live global pause/resume preserving regular limit, live job addition over loopback HTTP, stop marks, and daemon restart continuity) and existing `rust/crates/jd-cli/tests/daemon.rs` (3/3 passed).
4. `2614654a` — `feat(desktop): add queue toolbar, context menus, properties, and focus-aware shortcuts`
   - `rust/desktop/src/table/controls.rs`, `rust/desktop/src/table/keys.rs`, `rust/desktop/src/table.rs`, `rust/desktop/src/table/view.rs`.
   - Covers: measured-count toolbar (`ToolbarMetrics::from_jobs`, `ToolbarState`, `toolbar_view` — displaying measured active jobs/connections/waiting/rate rather than configured maxima), context menu model & renderer (`context_menu_entries`, `context_menu_view`, `safe_url_for_copy` stripping credentials/query/fragment), properties draft & summary (`PropertiesDraft`, `properties_summary_view`, active-job edit lock, explicit reset/delete confirmation), and focus-aware keyboard shortcuts (`map_with_focus`: `Ctrl/Cmd+A/F/C`, `Delete`, `F2`, `F5`, `Alt+ArrowUp/Down/Home/End`, `Enter`, `Escape`).

## Verification results (raw lines)

- Java reference replay (`bash rust/tools/daily-queue-java.sh`): exit 0, 20/20 `RESULT` lines matched `rust/fixtures/daily-queue-java.txt`.
- Main Rust workspace (`rust/`):
  - `cargo fmt --all -- --check`: exit 0
  - `cargo clippy --workspace --all-targets -- -D warnings`: `Finished dev profile [unoptimized] target(s) in 0.32s` (0 warnings)
  - `cargo test --workspace`: 772 passed; 0 failed; 0 ignored
  - `cargo test -p jd-download --test live_queue`: `test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.88s`
  - `cargo test -p jd-cli --test live_queue_daemon`: 5/5 consecutive runs `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.36s`
  - `cargo test -p jd-cli --test daemon`: `test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 3.61s`
- Desktop workspace (`rust/desktop/`):
  - `cargo fmt --all -- --check`: exit 0
  - `cargo clippy --workspace --all-targets -- -D warnings`: `Finished dev profile [unoptimized] target(s) in 0.23s` (0 warnings)
  - `cargo test --workspace`: `test result: ok. 69 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.37s` (the 2 ignored tests are pre-existing CLI-binary-path tests requiring `JD_DESKTOP_TEST_CLI`).

## Baselines and measurements

- Large reorder + Turso persistence (`concurrent_commands_under_load_and_large_reorder_baseline`): 64 concurrent command submissions + 1,000-job multi-select `MoveOp::Top` reorder and readback completed in < 2.95s total debug test runtime.
- Large grouped desktop table navigation (`large_grouped_list_pages_and_navigates_quickly`): 20,000 entries grouped across 50 folders paged and navigated in < 0.37s debug test runtime.

## Outstanding coordinator integration hooks & dependencies

1. **Q1–Q5 scheduler/activation integration (waiting on `rust-migration`)**:
   - Once Q1–Q5 lands on `rust-migration`, wire `jd_download::live_queue::effective_priority`, `sort_activation_requests`, `StopMark::is_reached` (with `AttemptOutcome::IpBlocked` timing), and `GlobalControl::allows_normal_dispatch` / `allows_forced_dispatch` into the updated candidate activation loop in `queued.rs` / `scheduler.rs`.
2. **Shared CLI `main.rs` / `commands.rs` subcommands (coordinator-owned)**:
   - Expose CLI verbs for `LiveQueueStore::submit(&root.join("live_queue.db"), &QueueCommand::...)` (move/merge/split/priority/stop-mark/force-start/global-pause/graceful-stop/safe-stop/reset/delete/waiting-edit) without duplicating daemon or transport logic.
3. **Desktop `cli.rs` / `layout.rs` / `shell.rs` glue (coordinator-owned)**:
   - Connect `table::Msg::Toolbar`, `table::Msg::Context`, and `table::Nav::{FocusFilter, Rename, ReorderUp, ReorderDown, ReorderTop, ReorderBottom, ConfirmOrOpen}` to CLI/daemon command submission and text-input focus state (`keys::map_with_focus`).
