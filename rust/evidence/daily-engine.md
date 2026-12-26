# Daily Driver engine: waits, retries, daemon locking and session

Branch `daily/engine-59X4kHZJ`, base `18df29a5`. Commits: `9e62786a` (locking), `5bd102bc` (waits), `44529bb6` (session), `123f5180` (docs); continuation: `507f5c2e` (existing-file policy, forced starts), `d2aa01e9` (Retry-After deadlines), `0014af2c` (desktop decisions), then WAL compaction and docs. Local commits only. Synthetic loopback tests only; no live providers, no Java replay of the new behaviour.

## Java reference (read before porting)

| Behaviour | Java source | Recorded rule |
| --- | --- | --- |
| Result → wait | `DownloadWatchDog.java:2960–3127` (`throwableToCandidateResult`) | `ERROR_IP_BLOCKED` → `IP_BLOCKED`, default 1 h; `ERROR_TEMPORARILY_UNAVAILABLE` → `FILE_UNAVAILABLE`, default `DownloadTempUnavailableRetryWaittime` 30 min; `ERROR_HOSTER_TEMPORARILY_UNAVAILABLE` → `HOSTER_UNAVAILABLE`, default `DownloadHostUnavailableRetryWaittime` 60 min. `NoInternetConnection`/`UnknownHost`/`SocketTimeout`/`SocketException` → `CONNECTION_ISSUES` with `NetworkIssuesTimeout` 15 s; other `IOException` → `CONNECTION_ISSUES` with `DownloadUnknownIOExceptionWaittime` 10 min. `ERROR_CAPTCHA` → skip `CAPTCHA`; `ERROR_FILE_NOT_FOUND` → `OFFLINE_TRUSTED`; `ERROR_PREMIUM` → account results; hash mismatch → `FAILED_<HASH>`. |
| Host vs file scope | `DownloadWatchDog.java:1275–1325`, `WaitingSkipReason.CAUSE` | `IP_BLOCKED` and `HOSTER_UNAVAILABLE` go into the session `ProxyInfoHistory` keyed by host (every link of that host waits). `FILE_UNAVAILABLE` and `CONNECTION_ISSUES` set a `WaitingSkipReason` on the link only. Waiting links do not hold download slots. |
| Retry budget | `DownloadLinkCandidateSelector.java:120–160` | More than 5 `RETRY` or `FAILED_INCOMPLETE` results without an intervening wait result become `FILE_UNAVAILABLE` for 30 min. `maxNumberOfDownloadLinkCandidates` (`TOO_MANY_RETRIES`) is disabled (`-1`). `MaxPluginRetries` (3) is declared but has no caller in this tree. |
| Provider tables | `DirectHTTP.java:933,1132–1135`; `Bunkr.java:859–921`; `FilesterMe.java:182,218`; `PixeldrainCom.java:165,517,656–691`; `GofileIo.java:155–190,416–421` | Direct 408/503/504 → file 15 min, 429 → host 5 min. Bunkr 403 → file 10 min, 416 → host 30 s, 429 → file 1 min, 502 → host 1 min, 503 → file 2 min, maintenance/disabled → file 2 h. Filester 429 → host 1 min. Pixeldrain ISP block → host 30 min, unknown API error → file 1 min, `out_of_transfer` → file 2 h, CAPTCHA → `ERROR_CAPTCHA`. GoFile API 429 retries 5× then `ERROR_RETRY`. |
| Disk full | `DownloadWatchDog.java:822–826` | `SkipReason.DISK_FULL`: the link is skipped until the user acts; not a timed wait. |
| Restart | `DownloadWatchDog.onShutdown:5041`, `SecondLevelLaunch.java:883–890`, `GeneralSettings.getAutoStartDownloadOption` (`ONLY_IF_EXIT_WITH_RUNNING_DOWNLOADS`) | Session waits are memory only. Pause is runtime state. Downloads restart automatically only if JD closed while running or paused. |
| Defaults | `GeneralSettings.java:265–381,858–870` | `MaxSimultaneDownloads` 3, `MaxForcedDownloads` 5, `HARD_MAX_DOWNLOADS` 40, `IfFileExistsAction` `ASK_FOR_EACH_FILE`. |

## Defect 1: intermittent `live_queue_daemon` `Error: Database`

- Cause: `LiveQueueStore::open` released `live_queue.db.lock` after initialisation but kept the Turso database open; later writes from that store ran unlocked. `let (store, _lock) = open_exclusive(..)` also dropped the lock before the store. A second process could open the file while Turso still held it.
- Reproduction before the fix: `crates/jd-cli/tests/engine_locks.rs` failed deterministically (`jd-cli: live queue database operation failed`). The unmodified `live_queue_daemon` test binary failed 2/24 at 8-way parallelism with `Error: Database`.
- Fix (`9e62786a`): shared stores lock and open Turso per operation behind an in-process gate (so tasks in one process queue instead of blocking the thread); exclusive stores own their lock. After the fix: `engine_locks` passes and `live_queue_daemon` passed 48/48 at 8-way parallelism.
- Cost: per-operation open made `crates/jd-download/tests/live_queue.rs` take 79 s instead of the ~3 s recorded in [daily queue evidence](daily-queue.md) (1,000 single-row `ensure_job` calls through `open`). Production daemon paths use `open_exclusive` and are unaffected; `Catalog` and `Packages` already use the same per-operation pattern. Not optimised.

## Feature: persistent waits (deferred retries)

Module `jd-download::waits` (model, Java tables, persistence) and `jd-cli::engine` (classification and glue). State file `STATE/waits.json`, version 1, atomic replace under `waits.json.lock`. Absent file = no waits; corrupt or newer file is reported, never silently cleared.

- Only the daemon (and `start --defer`) defers. One-shot `start` keeps its previous terminal `Failed` result and exit code and never creates `waits.json` (`one_shot_start_keeps_terminal_failures_and_never_creates_waits`).
- A deferred job returns to `Queued` (no catalog schema change); its partial data stays (existing resume validation unchanged). Host-wide causes block every job of that host; file causes block one job. Blocked jobs are skipped at activation and do not occupy a slot.
- Countdowns are absolute wall-clock times and survive daemon restarts. If the clock moves back, the remaining time is capped at the original wait.
- Retry-After: the wait is `max(Java default, Retry-After)` and is never shortened (`d2aa01e9`). The 24 h cap from `5bd102bc` was a provisional, unapproved choice; it only ever shortened server deadlines (all Java defaults are below 24 h) and was removed. Before: a 503 with `Retry-After: 172800` waited 86,399 s (`logs/cont-base/retry-after-demo.log`); now 172,800 s (`server_deadlines_beyond_a_day_are_kept_across_runs`). A budget-exhausted retry keeps a longer server deadline instead of 30 min. GoFile API 429 with a deadline above its 60 s in-request cap, or on the last attempt, returns `Throttled(deadline)` and is deferred instead of retried early. Native addition: Java ignores Retry-After for the deferred wait length. `Retry-After` values that overflow (more than 2^64 s) or unparsable dates are not deadlines and fall back to the Java default.
- Retry budget: `Retry` results (GoFile rate limit) re-queue immediately; the sixth consecutive one waits 30 min (Java rule above). Immediate in-request retries keep the existing `--retries`/`--retry-window` policy.
- The daemon wakes when the earliest wait expires and when `waits.json` changes.
- Interfaces: `jd-cli waits [--json]` lists scope, target, cause, remaining seconds, absolute `until_ms`, detail and retry count; `waits clear JOB_ID|--host HOST|--all`; `resume JOB_ID` on a waiting queued job clears its wait. `start` prints `ID Waiting CAUSE SECSs` for blocked jobs.
- Typed outcomes in `diagnostics.log`: new categories `captcha`, `password`, `account`; provider "missing" errors become `not-found`/`removed`. Older binaries skip unknown lines (`diagnostics::read` filters unparseable records).

| Rust failure | Wait |
| --- | --- |
| HTTP 503/504/408 (Direct, GoFile, Pixeldrain, Filester) | file, 15 min |
| HTTP 429 (Direct and others) | host, 5 min |
| Bunkr 403/416/429/502/503, maintenance, disabled | Java Bunkr table |
| Filester rate limit | host, 1 min |
| Pixeldrain rate/transfer limit | file, 1 min (Rust merges 429 and `out_of_transfer`; Java waits 2 h for the latter) |
| Pixeldrain API blocked | host, 30 min |
| GoFile rate limit | retry budget |
| Network error after in-request retries | connection, 15 s; retry-policy exhaustion without a status: 10 min |
| 404/410, integrity, destination, CAPTCHA, password, account | terminal `Failed`, typed category |
| Disk full | terminal `Failed`/`storage` (equivalent to Java `DISK_FULL` skip) |

Tests: `crates/jd-download/tests/waits.rs` (tables, scope, budget, restart, clock regression, corrupt/version state, 10,000 waits), `crates/jd-cli/src/engine.rs` unit test (Rust error → Java result), `crates/jd-cli/tests/engine_waits.rs` (daemon frees the slot and keeps the countdown across a restart, `resume` clears it; host cooldown with longer Retry-After blocks a second same-host job, `waits clear --host` releases it; one-shot compatibility; 404 stays terminal; corrupt `waits.json` stops the run without touching the server; connectivity wait wakes the daemon by itself after 15 s). 10,000 waits: write 0.54 s, 10,000 indexed lookups 5.5 ms (debug build); the linear scan took 0.95 s and was replaced by `waits::Index` with a metadata-keyed cache.

## Defect 2 and feature: daemon session across restarts

- Defect: global pause writes the 10,240 B/s pause speed to `STATE/bandwidth`, but the daemon kept pause mode and the regular limit only in memory. After a daemon restart it reported running while transfers stayed throttled to 10,240 B/s, and a later resume restored "unlimited" instead of the configured limit. `restart_after_pause_restores_the_regular_limit` failed on `5bd102bc` (timed out waiting for `200000`).
- Fix: `STATE/engine-session.json` (version 1) records whether the session is running, whether it is paused and the speed policy. On start the daemon restores the speed policy and, if it was paused, rewrites `bandwidth` with the regular limit: Java does not persist pause, so a restarted session runs unpaused. Corrupt files are reported (`invalid engine-session.json`), not ignored. Removing the file resets to the previous behaviour.
- Autostart: `daemon --auto` follows Java's default `ONLY_IF_EXIT_WITH_RUNNING_DOWNLOADS`: it starts only if the previous session ended while running or paused (crash, kill, reboot). `daemon-stop` and a queue stop (`queue stop-safe`/`stop-graceful` reaching Stopped) record a stopped session; `--auto` then prints `stopped` and exits 0, and prints `running` if a daemon already holds the state. Plain `daemon` is an explicit start and always runs, as before.
- Desktop (`desktop/src/cli.rs` `Cli::attach`, used by `App::boot`): reattaches to a running daemon, otherwise runs `daemon --auto`; a failing `--auto` surfaces as a control error. No renderer change.
- Tests: `crates/jd-cli/tests/engine_session.rs` (pause → restart → regular limit, pause/resume after restart; `--auto` on fresh state, after a killed running daemon, after `daemon-stop`, after `queue stop-safe` plus kill), desktop `boot_restarts_only_a_worker_that_was_running` (opt-in `JD_DESKTOP_TEST_CLI`).
- One engine per state is unchanged: `daemon.lock` admits one daemon, `queue.lock` serialises `start`, `serve`, `mirror`, `forget` and daemon batches; one-shot `start` while the daemon idles still runs (CLI compatibility) and reports `queue busy` while a batch runs.

## Contracts for packages, insights and the desktop

- Persistence (all under `--state DIR`, additive, no catalog schema change; deleting `waits.json`/`engine-session.json`/`conflicts.json` restores the previous behaviour, deleting `engine-policy.json` restores Java defaults):
  - `engine-policy.json` `{"version":1,"if_exists":"ask|skip|rename|reuse","max_forced":1..40}` under `engine-policy.json.lock`; corrupt or newer files stop runs with an error.
  - `conflicts.json` `{"version":1,"entries":[{"job","path","existing":{"len","modified_ns","dev","ino"}|null,"since_ms","decision":null|"skip"|"rename"|"reuse"|"replace","detail"}]}` under `conflicts.json.lock`.
  - `waits.json` `{"version":1,"entries":[{"scope":{"job":ID}|{"host":"name"},"cause":"ip-blocked|host-unavailable|file-unavailable|connection|retry","since_ms","until_ms","detail","retries"}]}`, replaced atomically under `waits.json.lock`. Readers must treat unknown versions as an error.
  - `engine-session.json` `{"version":1,"running":bool,"paused":bool,"speed":{"regular_limit","regular_enabled","pause_speed"}}`, written only by the daemon.
- CLI: `policy [--json]` → `if-exists ask` / `forced 5` (JSON `{"if_exists","max_forced","version"}`); `policy if-exists ask|skip|rename|reuse`; `policy forced N`; `conflicts [--json]` → `JOB Conflict DETAIL PATH pending|DECISION` (JSON `{"version":1,"conflicts":[{"job","path","size","modified_ms","since_ms","decision","detail"}]}`, only jobs still Queued/Paused/Failed); `conflicts JOB skip|rename|reuse` and `conflicts JOB replace --confirm` print `JOB STATE DECISION` and requeue a failed job. `start` prints `JOB Conflict DETAIL PATH` for blocked jobs in daemon mode. Diagnostics details `exists`, `skipped`, `replaced` (category `destination`). Desktop exit code for `Throttled` is 37 (GoFile rate limit).
- CLI (stable text; JSON for tools): `waits --json` → `{"version":1,"waits":[{"scope":"job|host","target","cause","remaining_secs","until_ms","detail","retries"}]}`; `waits clear JOB_ID|--host HOST|--all` prints the number removed; `resume JOB_ID` clears a job wait; `start --defer`; `daemon --auto` prints `stopped`/`running` when it declines to start. `start` output adds `ID Waiting CAUSE SECSs` lines. Deferred jobs appear as `Queued` in `list`/`status`.
- Diagnostics: `diagnostics.log` categories add `captcha`, `password`, `account`; each has an action text (`logs`).
- Insights own speed profiles and detailed UI; they should read `waits --json` and `logs` instead of parsing the files. Packages may clear waits through the CLI only.
- Library: `jd_download::waits::{Waits, Index, status, with_retry_after}` and `jd_download::live_queue::LiveQueueStore` (now safe to hold across operations in any process).

## Approved decisions implemented (Q12, Q13)

### Existing-file policy (`507f5c2e`, `0014af2c`)

Java (`DownloadWatchDog.fileAlreadyExistsHandling:4741–4966`, `findFreeAutoRenameName:4670`, `GeneralSettings.getIfFileExistsAction` default `ASK_FOR_EACH_FILE`, `getOnSkipDueToAlreadyExistsAction` default `SKIP_FILE`): checked in `localFileCheck` before the download; per-package and session choices, then a dialog. Dialog timeout → skip reason `FILE_EXISTS`; overwrite refused while another download holds the file; auto-rename appends `_2`, `_3`… (continuing an existing `_N`, 10 attempts, free on disk and not locked); "mirror" skip accepts by hash, then by size.

Rust (`jd-download::conflicts`, `jd-cli::existing`, `destination::Root::reserve_replacing`): before any request, a regular file at the output without this job's completion proof is a conflict. Policy `STATE/engine-policy.json` `if_exists`:

- `ask` (default, Java default): records the conflict in `STATE/conflicts.json` and keeps the file. Daemon: the job stays `Queued`, holds no slot and the daemon wakes when a decision is written. One-shot `start`: the job fails with `destination`/`exists` ("already exists and was kept; decide with `jd-cli conflicts`"), exit nonzero, as before but with an actionable cause.
- `skip`: job `Failed`, `destination`/`skipped`, file kept.
- `rename`: Java `_N` naming, free on disk and not used by another catalog job; the catalog output is updated before the transfer, so restarts continue with the new name.
- `reuse`: accepted only if the job has a trusted SHA-256 (`--sha256`) and the existing file hashes to it with an unchanged identity; a completion proof is recorded and the job completes without a request. Otherwise the conflict stays pending ("no trusted sha256 to verify", "existing file differs"). Size or name never count.
- Replace is never a policy: only `conflicts JOB replace --confirm` (desktop: two-step button) for one conflict. The decision is bound to the recorded identity (length, mtime, device, inode). The new file is staged completely and swapped in with an atomic rename only if the identity still matches immediately before publication; otherwise the job fails with `destination`/`replaced`, the existing file is kept and the conflict is re-recorded without a decision. A file that vanished is published normally (no clobber).
- Symlinks and directories at the output are never followed or replaced (`symlinked_destinations_are_never_followed`). Files that appear during a download fail publication (no clobber) and are recorded as conflicts.
- Base demonstration (`123f5180`): the same case failed as `interrupted` with "resume to retry" and no decision path (`logs/cont-base/demo.log`).

Tests: `crates/jd-cli/tests/engine_policy.rs` (daemon Ask without contacting the server, rename decision; one-shot fail-closed, skip, resume, confirmed replace; confirmed file changed before publication; reuse with matching, different and missing digest; Java rename counter; symlink; policy validation and corrupt policy file stops the run without requests), `crates/jd-download/tests/conflicts.rs` (rename table, decision binding, identity, atomic replacement and race refusal), desktop `decisions::tests` (parsing, and opt-in CLI-backed decision flow).

### Forced starts (`507f5c2e`)

Java (`DownloadWatchDog.activateDownloads:2500–2550`, `DownloadLinkCandidateSelector.getDownloadLinkCandidatePermission:226–352`): forced links are processed first while active downloads < `MaxSimultaneDownloads + MaxForcedDownloads`; a forced candidate is `OK_FORCED` while running forced downloads < `MaxForcedDownloads` (default 5, validator 1..`HARD_MAX_DOWNLOADS` 40), else it needs a normal slot. Plugin and account limits are checked before; the user per-host limit is not.

Rust: `engine-policy.json` `max_forced` (default 5, 1–40) via `policy forced N` or the desktop. `Scheduler::dispatch_forced` gives forced jobs (from `queue force-start`) first choice of up to `max_forced` extra slots, then normal slots; normal jobs never use the extra lane. Hard cap: `(jobs + extra) × connections ≤ 256`, the existing CLI connection budget. Difference: an explicit per-host limit below the global limit still applies to forced jobs (safety for rate-limited hosts); without one, the host limit grows with the extra lane. Forcing needs the live queue, i.e. the daemon (one-shot `start` never drained `queue` commands, unchanged).

Before (`123f5180`, jobs 1): force-starting three jobs while one ran never exceeded one transfer (`logs/cont-base/demo.log`). After: `max_forced 2` → three concurrent (1 + 2), `max_forced 5` → four (1 + 3 forced jobs available); slots are released and all jobs complete (`forced_downloads_*`, `crates/jd-download/tests/scheduler.rs`).

## Live queue store cost and daemon failure recheck

Matched measurements, same machine, debug builds, `logs/cont-perf.log`:

| Workload | Base `18df29a5` | `123f5180`/before fix | After compaction |
| --- | --- | --- | --- |
| `crates/jd-download/tests/live_queue.rs` (incl. 1,000 single-row `ensure_job` through `open`) | 3.86 s, 3.94 s | 35.75 s, 35.72 s (79 s earlier under load) | 7.95 s, 8.06 s |
| CLI `queue force-start`, median of 20 | 13.7 ms | 15.8 ms | 15.7 ms |
| CLI `queue priority` after 1,300 commands | 15.6 → 29.1 ms at 400 (growing) | 18 → 140 ms (growing) | 18–20 ms (flat) |
| CLI `add`, last 200 of 600 | — | 35 → 120 ms (growing) | 27 → 43 ms |

Cause: Turso never truncated the write-ahead log (`live_queue.db-wal` 11 MB after 1,300 commands, `catalog.db-wal` 6.5 MB after 600 adds), and every per-operation open reads the whole log; this predates the locking fix, which doubled the number of opens. Fix: after a committed write, while the cross-process lock is still held, stores run `PRAGMA wal_checkpoint(TRUNCATE)` when the log exceeds 1 MiB (live queue, catalog, packages). Best effort: a failed checkpoint leaves the log and does not affect the committed write. `crates/jd-download/tests/wal.rs` failed before (5.2 MB) and passes after. Per-operation opening stays for cross-process safety; the remaining 2× in the store test is that open cost.

Daemon failure recheck under contention: `live_queue_daemon` 0/48 failures and `engine_locks` 0/16 at 8-way parallelism (`logs/cont-flake`).

## Not verified or different from Java

- No Java replay of the watchdog; the tables are read from source.
- Direct HTTP 500/502 stay terminal (DirectHTTP has no wait for them).
- IP_BLOCKED has no Rust trigger (no reconnect support).
- Waits persist across restarts; Java keeps them only in memory. User request; makes restart cheaper on rate-limited hosts.
- Deferred waits are not bounded in count or length (server deadlines are kept); `waits clear` releases them.
- Existing-file policy: no per-package or session-wide remembered choice and no "mark as finished if mirror" by size; `add` still refuses an output that already exists (CLI contract, exit 24), so conflicts arise at download time. Media jobs keep `jd-media`'s own collision policy. Auto-rename does not shorten over-long names (Java `maxFilenameLength`); such candidates are skipped. Replacement has a short window between the identity check and the rename (no portable exchange without new dependencies); a concurrent change in that window is replaced.
- Skip ends `Failed`/`skipped` (Java: skipped, not failed), so one-shot `start` exits nonzero.
- Forced jobs honour an explicit per-host limit (Java does not).
- Inbox (`links.db`) writes are not compacted; not measured.
