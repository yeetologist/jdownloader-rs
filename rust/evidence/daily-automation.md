# Wave 2 Automation & Mirrors — Java-First Trace and Verification Evidence

Branch: `daily/automation-59X4kHZJ` (base `a6536067b2aef9d6b3f54b3da2348c01a6f07509`, `feature/desktop-performance`).

## Scope

Owned by Wave 2 Automation:
- Dedicated desktop **Automation** tab (`Tab::Automation`, `Ctrl+7`) exposing real `jd-cli` / daemon operations for **Scheduler**, **Folder Watch**, **Event Rules**, and **Safe Execution History**.
- Dedicated desktop **Mirrors** screen (`Tab::Mirrors`, `Ctrl+8`) grouping equivalent sources as one logical download with proof badges, priority/manual selection, current source display, outage fallback, and fallback history.
- Folder Watch v1 → v2 schema migration preserving existing `direct_queue` roots while defaulting new roots to **LinkGrabber** staging with collection rules, per-root destination, self-loop protection, and explicit migration.
- Schedule `next_run_at` calculation and narrow **Insights speed profile integration contract** (`speed-profiles.json` v1).

## Java-First Reference Trace

Inspected read-only in `svn_trunk`:
- `org.jdownloader.extensions.schedulerV2.SchedulerExtension` (`needsRun`, `run`, `loadScheduleEntries`), `SchedulerConfig`: minute-level scheduling over `ONLYONCE`, `SPECIFICDAYS`, `HOURLY`, `CHOOSEINTERVAL` and queue/speed/concurrency actions.
- `org.jdownloader.extensions.folderwatchV2.FolderWatchExtension` (`parseProperties`, `addCrawlJobStorable`), `FolderWatchConfig`: submits watched `.crawljob` links to `LinkCollector` (LinkGrabber) by default; links auto-confirm/auto-start only when `autoConfirm`/`autoStart` is explicitly set.
- `org.jdownloader.extensions.eventscripter.EventScripterExtension`, `EventScripterConfig`, `EventTrigger`, `ScriptEntry`: enabled/disabled event rules per trigger (recorded defaults in `rust/fixtures/event-actions-java.jsonl`).
- `org.jdownloader.controlling.MirrorPackage`, `MirrorPackageSetup`, `jd.controlling.downloadcontroller.DownloadWatchDog`: logical mirror grouping, candidate selection, and fallback (`rust/fixtures/mirrors-java.txt`, 49 recorded assertions).

### Intentional Safety & Native Improvements
1. **Folder Watch default LinkGrabber staging & migration**: Matches Java `FolderWatchExtension` → `LinkCollector` staging by default for new roots (`ImportMode::LinkGrabber`), applying deny filters (`collection-rules.json`), deduplicating against both `links.db` and `catalog.db`, and recording per-root destination in `watch_staged_destinations` without starting hidden downloads. Existing `folderwatch.db` v1 rows migrate via `ALTER TABLE` with `DEFAULT 'direct_queue'` so existing installs preserve direct-queue behavior until explicitly migrated (`watch set-mode ID linkgrabber`). Rollback-safe (additive columns/table only).
2. **Self-loop rejection**: `WatchStore` rejects watch roots whose `destination_dir` overlaps the watch root (equal, child, or parent) or whose `processed_dir` equals or contains the watch root (`Error::SelfLoopRejected`).
3. **No arbitrary scripting or actual OS power execution**: Event Rules remain strictly declarative (`jd_download::automation`), and OS power execution remains inert (`InertPowerExecutor`).
4. **Mirror equivalence safety**: Automatic grouping requires verified cryptographic digest (`VerifiedDigest`) or authoritative provider mirror ID (`ProviderMirrorId`); manual grouping (`Manual`) rejects conflicting sizes/digests. Filename-only or name+size-only automatic equivalence and unverified cross-source partial reuse remain forbidden.
5. **Desktop responsiveness preserved**: Both `Tab::Automation` and `Tab::Mirrors` are wrapped in `view.rs::panel(...)` (clipped layer) to preserve bounded repaint damage from `desktop-performance.md`, and all CLI operations run asynchronously via `Task::perform` without being blocked while transfers run (`model.running == true`).

## Insights Speed Profile Integration Contract

- File: `<state>/speed-profiles.json` (version `1`), owned for writing/editing by Insights, read-only by Automation (`jd_download::schedule::{SpeedProfileFile, SpeedProfile, find_profile, load_profiles}`).
- Schema:
  ```json
  {
    "version": 1,
    "profiles": [
      {
        "name": "NightFast",
        "global_limit_bps": 512000,
        "max_jobs": 4,
        "per_host": 2,
        "connections": 2
      }
    ]
  }
  ```
- Safety bounds: `max_jobs` clamped to `1..=40`, `per_host` to `1..=40`, `connections` to `1..=16`. Missing profiles fail the schedule run cleanly without modifying global defaults.
- CLI: `jd-cli [--state DIR] schedule add ... --action profile --profile NAME`.

## Rust Implementation Map

| Area | Files / Symbols |
| --- | --- |
| Schedule next-run & speed profile contract | `rust/crates/jd-download/src/schedule/{eval.rs::next_run_at, profile.rs, mod.rs::ScheduleAction::ApplySpeedProfile}` |
| Folder Watch v2 migration, destination & self-loop guard | `rust/crates/jd-download/src/folderwatch/{mod.rs::ImportMode, StagedDestination, store.rs::migrate_roots, set_import_mode, set_destination, scan_root_by_id}` |
| CLI & daemon LinkGrabber staging + JSON outputs | `rust/crates/jd-cli/src/{schedule_watch.rs, schedule_watch_cli.rs, queued.rs::resolve_source, automation.rs, mirrors.rs}` |
| Desktop Automation tab | `rust/desktop/src/automation_hub/{mod.rs, model.rs, scheduler.rs, watch.rs, history.rs}` |
| Desktop Mirrors screen | `rust/desktop/src/mirrors.rs` |
| Desktop shell wiring | `rust/desktop/src/{cli.rs::run_raw, model.rs, shell.rs, view.rs, main.rs}` |

## Verification Summary

- Java reference comparisons (custom harnesses, not rust-anything gates):
  - `bash rust/tools/event-actions-java.sh`: 12 recorded cases matched.
  - `bash rust/tools/mirrors-java.sh`: 49 recorded assertions matched.
- Port gates: `bash rust/tools/verify.sh` (all 12 supported ports).
- Rust core workspace (`rust/`): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (including v1→v2 migration, self-loop rejection, LinkGrabber staging + deny filter + promotion destination, `next_run_at` DST calculation, and `ApplySpeedProfile`).
- Desktop workspace (`rust/desktop/`): `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `JD_DESKTOP_TEST_CLI=<jd-cli> cargo test --workspace -- --ignored` (including `desktop_automation_scheduler_watch_and_history_end_to_end` and `desktop_mirrors_group_priority_fallback_outage_and_active_controls_end_to_end`).

## Remaining Boundaries / Unverified Gaps

- No live-JVM Swing replay of `SchedulerExtension`, `FolderWatchExtension`, `EventScripterExtension`, or `MirrorPackage` (blocked by full JDownloader/AppWork runtime coupling in `svn_trunk`).
- Speed profile authoring UI lives in the Wave 2 Insights branch; Automation consumes `<state>/speed-profiles.json` via the documented v1 contract.
- Real OS power commands remain intentionally inert; no arbitrary scripting is permitted.
