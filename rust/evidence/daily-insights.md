# Daily Driver Wave 2 — Insights (History, Troubleshooting, Speed/Host Profiles, Disk Overview)

Branch `daily/insights-59X4kHZJ`, base `a6536067b2aef9d6b3f54b3da2348c01a6f07509` (desktop performance). Local verified commits only. Synthetic loopback and Rust unit/integration tests only; no live providers, no Java UI replay or parity claim.

## Java reference (traced before implementing)

All traced files under `svn_trunk/src/` are GPL-3.0-or-later behavioral references only (no source copied):

| Area | Java source & symbols | Recorded reference behavior & defaults |
| --- | --- | --- |
| Disk space & reservations | `jd/controlling/downloadcontroller/DiskSpaceManager.java` (`check`, `checkAndReserve`, `getReservedDiskSpace`, `isSameRoot`); `SingleDownloadController.java:408–440` (`DiskSpaceReservation`) | Groups reservations by filesystem root; adds `GeneralSettings.getForcedFreeSpaceOnDisk()` (default **128 MiB** = `space::FORCED_FREE`). `SingleDownloadController` computes `remainingSize = bytesTotal - max(partFile.length(), bytesLoaded)` plus `calculateAdditionalRequiredDiskSpace` so already-written partial bytes are never double-counted. |
| Global speed & concurrency defaults | `org/jdownloader/settings/GeneralSettings.java:252–395` | `getDownloadSpeedLimit` 50 KiB/s (disabled by default), `getPauseSpeed` 10,240 B/s, `getMaxChunksPerFile` default **1** (max **20**), `getMaxSimultaneDownloads` default **3** (hard max **40** `HARD_MAX_DOWNLOADS`), `getMaxSimultaneDownloadsPerHost` default **1** (disabled by default). |
| Per-host / domain rules | `org/jdownloader/controlling/domainrules/DomainRule.java` (`domainPattern`, `enabled`, `maxSimultanDownloads`, `maxChunks`, `allowToExceedTheGlobalLimit`); `DownloadWatchDog.java:400,2506,2538` | Per-domain concurrency and chunk policies evaluated by the watchdog while respecting hard global/plugin limits. |
| Provider hard limits | `DirectHTTP.java:356,578`; `GofileIo.java:140` (`getMaxChunks` → `-3`); `Bunkr.java:131` (`getMaxChunks` → `1`); `PixeldrainCom.java:196,767` (`getMaxChunks` free → `1`, `getMaxSimultanFreeDownloadNum` → `5`); `FilesterMe.java:107` (`getMaxChunks` → `-4`) | Bunkr ≤ 1 connection, Pixeldrain ≤ 1 connection & ≤ 5 simultaneous free downloads, GoFile ≤ 3 connections, Filester ≤ 4 connections, Direct ≤ 20 connections, global ≤ 40 simultaneous downloads. |
| Download cleanup / history | `org/jdownloader/settings/CleanAfterDownloadAction.java` (`NEVER`, `CLEANUP_IMMEDIATELY`, `CLEANUP_ONCE_AT_STARTUP`, `CLEANUP_AFTER_PACKAGE_HAS_FINISHED`); `GeneralSettings.getCleanupAfterDownloadAction` default **`NEVER`** | Finished links are kept by default until explicitly removed or configured. |
| Troubleshooting & waits | `DownloadWatchDog.java:1275–1325,2960–3127`; `SingleDownloadController.java:485–515` (`SkipReason`, `WaitingSkipReason.CAUSE`) | Host vs file cooldowns, disk-full skip, CAPTCHA/auth/offline/integrity/changed-file causes. |

## Gaps on base `a6536067`

- `catalog_history` only stored `(sequence, job, output, state)` with no timestamp, provider, package, size, integrity status, sanitized source, missing-file check, retention policy or duplicate review.
- No configurable named speed/host profiles or automation interface; only raw `bandwidth` rate file and global desktop limits.
- No disk overview grouping volumes, tracking unknown-size jobs, extraction estimates or preventing double counting of staged bytes/reservations.
- Desktop `Logs` tab only showed raw `diagnostics.log` lines without meaningful causes, host/job cooldown countdowns, engine-state actions or disk overview.

## Implementation (additive modules, minimal shared glue)

- **Core (`rust/crates/jd-download/src/insights/`)**:
  - `identity.rs`: Strong collection identity adapter matching Wave 1 Collection's documented tiers (`TrustedSha256` → stable `ProviderId` for Pixeldrain `/u/` `/api/file/` and Filester `/d/` → `NormalizedUrl`). Conflicting trusted SHA-256 downgrades to hint; filename + size is strictly an informational hint, never a duplicate proof.
  - `history.rs`: Versioned `STATE/history.db` (`PRAGMA user_version = 1`, WAL truncation > 1 MiB, locked per operation) + `insights_seen_jobs` table so pruned/forgotten jobs are never resurrected on backfill. Automatically backfills existing `catalog.db` + `packages.db` installs without altering `catalog.db` schema. Rich `HistoryFilter` (query, provider, package, date range, filename, integrity, min/max size, destination, sanitized source, missing-only, strong duplicates-only, pagination). Explicit `RetentionPolicy` in `STATE/history-policy.json` (version 1, default `keep-all` matching Java `NEVER`; optional `max-entries`, `max-age-days`, `completed-only`). Explicit `apply_retention` prunes only history records, never files on disk.
  - `profiles.rs`: Versioned `STATE/speed-profiles.json` (version 1, atomic write + lock). Named `SpeedProfile` + per-host `HostPolicy` rules. Inactive by default (`active: None`), preserving all existing global defaults. Enforces hard provider limits (`ProviderCaps`) and exposes `ProfileStore::resolve_for_url` + CLI automation interface.
  - `disk.rs`: `DiskOverview` grouping active/queued/paused jobs, extraction estimates, forced free margin (`space::FORCED_FREE` = 128 MiB) and external reservations by filesystem device/root. Subtracts already-staged bytes on the same filesystem, deduplicates archive extraction estimates by archive path and skips duplicate job reservations so nothing is double counted. Explicitly counts and flags unknown-size jobs (`VolumeStatus::UnknownSize`).
  - `troubleshoot.rs`: Aggregates `catalog.db` jobs, `diagnostics.log` (including engine categories `captcha`, `password`, `account`) and optional `STATE/waits.json` (version 1 contract from engine checkpoint `123f5180`; returns empty if absent, errors on corrupt/unsupported version). Maps engine state to meaningful causes, live cooldown countdowns and typed actions (`retry`, `resume`, `renew`, `clear-wait`, `check-disk`, `copy-diagnostics`). `sanitize_url` and `export_sanitized` strip credentials, query parameters and fragments so no tokens leak.
- **CLI (`rust/crates/jd-cli/src/insights.rs`)**:
  - `jd-cli history` (no args) preserves exact existing text contract; `history --json|--query|--provider|--package|--filename|--integrity|--min-size|--max-size|--destination|--source|--from-ms|--to-ms|--missing|--duplicates|--offset|--limit|--check-presence`, `history policy ...`, `history prune`, `history redownload JOB_ID` (allocates a safe non-colliding output path avoiding both existing files and reserved catalog outputs).
  - `jd-cli profile list|show|save|host|activate|deactivate|remove|resolve ...` (automation interface). Active profile limits and per-host policies are enforced in `queued.rs` (`begin`) and `transfer.rs` (`connections`), with zero default changes when inactive.
  - `jd-cli disk [--json]` and `jd-cli troubleshoot [--json] [--job ID] [--export]`.
  - `queued.rs::finish` records enriched history entries automatically; `history.rs::forget` removes them from `history.db`.
- **Desktop (`rust/desktop/src/insights/`)**:
  - `Activity` tab: adds searchable/filterable History panel with 25-row pagination, missing-file badges, strong duplicate review, explicit retention policy controls, and user-triggered `Redownload`, `Reveal` (safe `opener::reveal`, never executes downloaded content) and `Forget`.
  - `Logs` tab: adds `Troubleshooting`, `Disk Overview`, and `Raw Diagnostic Log` sub-views with host cooldown countdowns, meaningful causes, engine-state actions, disk volume breakdown and sanitized diagnostics clipboard export.
  - `Settings` tab: adds `Speed & Host Profiles` editor displaying hard provider caps.
  - Preserves all `desktop-performance` optimizations: `Downloads` (`table.rs`), `LinkGrabber` (`inbox/rows.rs`, `inbox/sift.rs`) and `view.rs::panel` clipped layers are untouched.

## Native improvements vs Java

- Persistent searchable history database (`history.db`) with missing-file detection, strong identity duplicate review, sanitized source storage and explicit retention policies (`max-entries`, `max-age-days`, `completed-only`), while keeping Java's `NEVER`/`keep-all` default.
- Named speed + per-host profiles with explicit CLI/library automation interface and visible hard provider cap clamping.
- Unified per-volume Disk Overview separating known remaining bytes, already-staged bytes, extraction estimates, forced free space and unknown-size job warnings without double counting.
- Dedicated Troubleshooting view reading both `diagnostics.log` and engine `waits.json` with token-free diagnostic export.

## Narrow integration contracts & sibling branch status

- **Automation**: use `jd-cli profile activate NAME` / `deactivate` / `list --json` / `resolve URL --json` or `jd_download::insights::profiles::{ProfileStore, SpeedProfile, HostPolicy, EffectivePolicy}`.
- **Engine (`123f5180`)**: `troubleshoot.rs` reads the documented `STATE/waits.json` v1 schema and `diagnostics.log` categories (`captcha`, `password`, `account`) directly. Combined live verification with the final engine branch (`waits clear`, daemon cooldown persistence) remains for integration staging.
- **Collection (`e3990f15`)**: `insights::identity` mirrors Collection's documented strong identity tiers; on integration merge it can delegate directly to `jd_download::collection::identity`.
- **Archives (`fb5061b2`)**: `disk::summarize` accepts `ExtractionDemand` records deduplicated by archive path; wiring live `extraction.db` rows into `collect_from_state` remains for integration staging when Archives is merged.

## Verification

- `jd-download` tests (`crates/jd-download/tests/insights.rs`): 6 passed, including 10,000-entry history scale test (`history_10k insert_ms=12015 query_ms=233` in debug build).
- `jd-cli` end-to-end synthetic loopback tests (`crates/jd-cli/tests/insights_cli.rs`): 2 passed (real loopback download → enriched history → missing detection → redownload → retention prune; speed/host profiles with hard provider cap clamping → disk overview → failed 404 + `waits.json` troubleshooting + sanitized export → deactivate restores defaults).
- `jd-desktop`: unit tests + opt-in `JD_DESKTOP_TEST_CLI` roundtrip test against matching built `jd-cli`.
- Workspace `cargo fmt --check`, strict Clippy (`-D warnings`), workspace tests, desktop tests and `bash rust/tools/verify.sh` all passed (see `../verification.md` for raw final lines).
