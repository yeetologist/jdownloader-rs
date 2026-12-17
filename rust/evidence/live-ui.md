# Live LinkGrabber input and queue edits during transfers

Branch `feature/live-ui-n3AoWvQc`, base `e272d9bf`. Local commits only; not promoted.

## Java reference (read before changing Rust)

- `org/jdownloader/gui/views/linkgrabber/addlinksdialog/AddLinksDialog.java`: the input is a plain, visible, multiline `ExtTextArea`. Each confirmation creates an independent `LinkCollectingJob` from `input.getText()`.
- `jd/controlling/linkcollector/LinkCollector.java` `addCrawlerJob`: every job gets its own `JobLinkCrawler`. Mutations are serialized on the collector `QUEUE` (a `QueueAction` per change), so the UI is not blocked and several jobs can collect at once. `dupeCheckMap` deduplicates by link ID.
- `jd/controlling/downloadcontroller/DownloadWatchDog.java` `activateDownloads`: forced links start first, up to `maxSimultaneDownloads + maxForcedDownloads`. Normal links then fill slots up to `maxSimultaneDownloads` unless the stop mark is reached. The watchdog loop calls this again whenever a structure change occurs (`onDownloadControllerAddedPackage` resets `lastStructureChange`) or a slot frees. It waits `maxWaitTimeout = 5000` ms for new activation requests before it stops. Newly added links therefore start in a running session without pressing Start again.

## Defects reproduced on the base

- CLI, synthetic loopback slow server: while `start` transferred, `grab -`, `add` and `list` exited 1 with `jd-cli: queue busy`. Only `status` worked. Two causes: `queue.lock` was held for the whole batch, and Turso held an exclusive `fcntl` lock on `catalog.db`, `packages.db` and `links.db` while a handle was open.
- The runner dispatched a fixed snapshot. Jobs queued after Start waited for another Start.
- Desktop: `Model::idle()` was false during a run, so input, paste, drop, Collect, Grab all, promotion, resume and inbox actions were ignored. The input was a single-line `text_input(..).secure(true)`. Text over 1 KiB or containing a newline showed only `N bytes masked`.
- Wayland reproduction: the same automated scenario (below) on a desktop built from the base collected 0 links (`logs/wayland-base-locked.png`, outside the worktree).

## Changes

- `jd-download::session_lock`: `Catalog`, `Packages` and `Inbox` open Turso for each operation under a blocking `{db}.lock` flock, the pattern `LiveQueueStore::submit` already uses. The file lock lasts only for the operation.
- `jd-cli` `queued::locked_with`: `queue.lock` stays exclusive for `start`, `serve`, `mirror` and `forget`. Collection, inbox, check and package commands do not take it. While a batch runs, `add`, `add-links`, `list` and `resume` run alongside it. `pause` and `cancel` send the existing signal (the running job stops as before) and immediately apply to waiting jobs. Recovery still runs only for the lock holder.
- `jd-download::parallel::run_feed`: the scheduler admits jobs that are queued later, every 500 ms and whenever a slot opens. Global and per-host caps, live priority and `Live::admit` decisions (pause, stop mark, safe or graceful stop, disabled or skipped) still apply. Jobs refused by admission are not offered again within the run. The run ends when nothing is active or pending. A one-shot `start` lingers 0 s (Java waits 5 s; the daemon still polls every second).
- Desktop: a visible multiline `text_editor` with scrolling and selection. Its default bindings provide Ctrl+A/C/V/X, and Ctrl+Enter collects. The 1 MiB limit rejects an oversized edit and keeps the current text. Each Collect or Grab all submission runs independently. Completion clears the input only if it still equals the submitted text. Refreshes that arrive while a write is pending are deferred, and refreshes keep live progress. A run no longer gates input, collection, promotion, resume or inbox actions. Forget stays disabled during a run. Debug output for `Edit`, `Input` and `Collected` remains discriminant-only.

## Verification

- `crates/jd-download/tests/parallel.rs`: `running_feed_admits_new_jobs_as_slots_open`, `idle_feed_lingers_for_late_jobs`.
- `crates/jd-cli/tests/concurrent.rs`: during an active run it checks paste-style grab with dedup, links, add, add-links, pause of a waiting job and list. The new jobs complete in the same run while the first transfer continues, and a second `start` reports busy.
- `desktop/src/model.rs` `input_stays_editable_and_async_results_keep_newer_edits` and the updated lock tests.
- `desktop/src/live.rs` (opt-in `JD_DESKTOP_TEST_CLI`): drives `App::update` against the built CLI and a slow loopback server. It covers collecting during a run, keeping newer edits, promoting during the run, completion without another Start, and final states.
- Wayland, isolated: nested `niri 26.04` on a private `Xvfb :87`, a private `XDG_RUNTIME_DIR`, HOME and XDG dirs and `--state`. Keyboard and mouse input came through XTEST on the private display only; the real clipboard was never accessed. Release `jd-desktop` mapped a `JDownloader` window. Ctrl+S started a 4 MB slow loopback transfer. Ctrl+2, typing two lines, Ctrl+A/Backspace and Ctrl+Enter collected while the transfer kept running, and typing continued afterwards (`logs/wayland-collect-during-run.png`). The `?token=` line is shown in the editor; the existing Direct inbox policy then rejects query URLs, as before.
- Java scripts `daily-queue-java.sh`, `daily-collection-java.sh` and `javafirst.sh` exited 0 with the fixtures unchanged. These are custom comparisons, not gates, and do not replay the new concurrency.

## Not verified or different from Java

- No Java replay of concurrent collection or watchdog refill timing. The parity claim covers only the behavior read from the sources above.
- One-shot `start` exits as soon as it is idle instead of waiting 5 s. Jobs added after it exits need Start or the daemon.
- `forget`, `serve`, `mirror` and a second `start` stay exclusive during a run.
- The inbox still rejects URLs with queries or credentials (unchanged Direct plugin policy, not Java's LinkCrawler).
- `live_queue_daemon` fails intermittently with `Error: Database` under parallel load. The base fails 8/24 and this branch 5/24 at 8-way parallelism, so the flake predates this work. A single rerun passed.
