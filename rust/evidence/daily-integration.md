# Daily Driver Wave 3 staging integration

Local staging branch `daily/integration-59X4kHZJ` on `18df29a5`. Reviewed manual merges of the seven verified tips listed below, in the requested order, with `--no-ff` so each merge is a reviewable commit. Not promoted, pushed or merged anywhere else. Worker reports and raw logs were read as data; peer branches were not edited.

| Order | Tip | Branch report | Merge commit | Gate on merged tree (root tests / desktop / CLI-backed desktop) |
| --- | --- | --- | --- | --- |
| 1 | performance `a6536067` | VERIFIED | `fa8d7817` | 895 / 86 / 10 |
| 2 | engine `7970c7f4` (supersedes `123f5180`) | VERIFIED | `4b693a21` | 933 / 87 / 12 |
| 3 | archives `fb5061b2` | VERIFIED | `0e3b3be3` | 948 (+1 ignored 10k) / 88 / 13 |
| 4 | collection `e3990f15` | VERIFIED | `d3ff7dc1` | 962 / 90 / 14 |
| 5 | packages `713ceb3d` | VERIFIED | `edfbd258` | 969 / 94 / 15 |
| 6 | automation `f832e2d3` | VERIFIED | `7f43a859` | 973 / 98 / 17 |
| 7 | insights `287c932a` | VERIFIED (raw logs re-read) | `3c3ff76c` | 982 / 99 / 18 |

Packages, automation and insights already contain `a6536067`; it was merged once. All 26 original commits keep their authors (23 yeetologist, 3 Bahrul Alam Malindo). Insights' report printed the Clippy profile without backticks; its raw `rust-clippy.log` and `desktop-clippy.log` end in ``Finished `dev` profile``, its `rust-test.log` sums to 904 passed / 0 failed, desktop 87/11 and verify 24 `Gate passed.` lines.

## Manual resolutions

- Engine: `HANDOFF.md` keeps both checkpoint entries.
- Archives: jd-cli module list, parser tests and desktop `App`/`Message` keep engine decisions and extraction. Git placed the extraction enqueue in the engine's `conclude()` after the snapshot; reviewed.
- Collection: `queued.rs` keeps the archives extraction queue. Collection's per-job Packagizer extraction preference now drives it: the worker starts when `--extract` is set or a stored preference enables extraction, and `conclude()` queues a completed archive when the job preference (falling back to `--extract`) says so.
- Packages: `jd-cli` dispatches `conflicts`/`policy`, `waits` and `pkg`. `activate()` keeps the engine flow, re-reads the job before the existing-file check so pending destination edits apply, and returns the job to `Queued` if its destination changed between that read and `Queued→Running` (no publication to a stale path). Desktop inbox keeps the packages dispatcher and routes sub-views through collection's `open_view`.
- Automation: the collection filtered-list lock guards the new `import_jobs` for both modes; Extraction, Automation and Mirrors tabs coexist, Extraction is wrapped in the clipped `panel()`; tab selection moved to `select_tab()` (first gate failed `too_many_lines`, fixed, not allowed).
- Insights: usage text lists engine and insights commands; diagnostics keep engine category texts (engine owns the typed mapping; no test pinned either text); `select_tab` loads logs, decisions and insights for Logs; the view shows insights Activity/Logs screens with the other tabs.

## Cross-branch defects found and fixed

Each was reproduced first; the new test fails on the parent commit and passes after.

| Area | Defect on the merged tree | Fix | Test (before → after) |
| --- | --- | --- | --- |
| Scheduler speed profiles ↔ insights | Automation read `global_limit_bps`/`per_host`/`connections`, insights writes `global_speed_bps`/`max_per_host`/`max_connections`; every field defaults, so a scheduled insights profile silently lost speed, per-host and connection limits, and host policies never activated | serde aliases on both readers; the scheduler action also activates the profile in the insights store (documented `profile activate` interface) without touching the throttle beyond automation's own apply | `jd-cli/tests/daily_integration.rs` scheduler/profile tests: 0/2 → 2/2 |
| History duplicate tiers ↔ collection identity | Insights computed its own provider keys (`pixeldrain:ID`) and URL rules | `insights::identity` delegates URL, checksum and provider identity to `collection::identity`; history keys equal collection keys | `jd-download/tests/daily_identity.rs`: 0/2 → 2/2; insights' own 6 tests unchanged and passing |
| Disk overview ↔ `extraction.db` | Disk overview ignored the persistent extraction queue | active entries (waiting/queued/running/password) add one demand per on-disk volume keyed by path, deduplicated with pending downloads; running entries subtract extracted bytes | `jd-download/tests/daily_disk.rs`: 0 B → 2,800 B, done entries ignored |
| Folder Watch staging ↔ collection duplicates | Watch staging only compared exact catalog URLs and silently skipped them | staging classifies with the collection identity snapshot; strong duplicates of queued/completed jobs go to the recoverable filtered list with a reason | `daily_integration.rs` watch test fails → passes |
| Diagnostics ↔ engine waits and conflicts | Insights replaced the Logs body, leaving engine conflict decisions only under "Raw Diagnostic Log"; host cooldowns had no clear action | "Existing Files" sub-view for conflict decisions/policy; "Clear wait" per host cooldown runs `waits clear --host` | ignored CLI-backed desktop test `host_waits_clear_and_conflicts_open_from_diagnostics` |
| Mirror fallback (pre-existing on `18df29a5`) | A digest-verified mirror over a range-capable source panicked with a nested Tokio runtime in `start` and the daemon | run the transfer on a scoped thread | `daily_integration.rs` mirror test panics → passes |

## Critical cross-branch checks

| Check | Result on the staging tip | Evidence |
| --- | --- | --- |
| Live daemon activation + hierarchical package operations | `pkg rename` applied while the daemon transferred; destination edits apply to queued jobs and a mid-activation change returns the job to Queued | `daily-e2e.py` "package rename applies while running"; packages tests |
| Speed profiles from scheduler and per-host settings | fixed (see above) | `daily_integration.rs` |
| `extraction.db` reservations without double counting | fixed; volume-keyed demands | `daily_disk.rs` |
| History and duplicate tiers use collection identities | fixed; one documented fallback | `daily_identity.rs` |
| `waits.json` and waits clear in diagnostics | daemon defers a 503 into a 900 s job wait (≥ Retry-After 3 s), troubleshoot shows countdown/actions, `resume` clears it; host waits clear from the desktop | `daily-e2e.py`, desktop ignored test |
| Post-check Packagizer + watch staging | file pass filters `.exe` after `check`; Packagizer folder/package/extraction applied on promotion; watch stages to LinkGrabber with collection dedup, no hidden downloads | `daily-e2e.py`, `daily_integration.rs` |
| Performance panel clipping and LinkGrabber virtualization | `panel()` wraps Downloads, LinkGrabber, Extraction, Automation, Mirrors; `inbox/rows.rs` windowing kept | release measurements below |
| All new views exposed | 9 tabs and 4 diagnostics sub-views (Troubleshooting, Disk, Existing Files, Raw log) build; private-compositor screenshots show the full tab bar | `view.rs` test, `logs/shots` (not committed) |
| Explicit replacement and no-clobber | default `ask`; daemon defers, file kept; `replace` without `--confirm` refused; confirmed replace publishes the verified copy | `daily-e2e.py` |

## Combined workflow replay

`python3 rust/tools/daily-e2e.py BIN [--report FILE]` (custom check, synthetic loopback on 127.0.0.1–3, fresh temp state): baseline download → paste with blocked URL, history duplicate and repeated URL → post-check rules → promotion with Packagizer → cooldown job and digest-verified mirror pair → daemon with live limit and package rename → SIGKILL mid-transfer → `daemon --auto` restart → wait/resume → range resume and SHA-256 integrity → existing-file conflict → extraction queue → history and disk → scheduler notification → Folder Watch. Result: 41/41 on the debug CLI and 3/3 runs × 41/41 on the release CLI at `f0c6a41f`+test-only changes.

## Desktop responsiveness (release, private Xvfb + niri, `desktop-perf.py`)

| p95 ms (30 samples) | perf evidence 10k active | staging 10k active | staging 10k idle | staging 67 idle |
| --- | ---: | ---: | ---: | ---: |
| LinkGrabber tab | 23.3 | 20.5 | 20.4 | 18.3 |
| Downloads tab | 20.7 | 19.9 | 20.0 | 19.1 |
| Download row focus | 27.1 | 28.3 | 16.6 | 15.8 |
| Link selection | 21.6 | 21.8 | 20.6 | 20.2 |
| Context menu | 26.7 | 27.2 | 26.3 | 25.7 |

Startup 92 ms (perf 94.3). 10k peak RSS 45.5 MiB active / 46.1 MiB idle work (perf 38.3 / 37.9 MiB): about +7 MiB, not investigated. Active work CPU 8.0 % (perf 10.7 %), settled idle 0 %. Real-CLI 67 run: row focus 15.6, job checkbox 15.4, menu 25.2. Package collapse/expand, typing, scroll and folder grouping were **not** re-measured: the harness uses fixed coordinates and the merged UI moved those controls (packages added "Group by package" to the Downloads toolbar and header buttons; collection added the "Ordered rules" sub-tab), so those probes time out on layout, not on latency. Screenshots confirm the controls work.

## Other checks

- `bash rust/tools/verify.sh`: 24 `Gate passed.`, exit 0.
- Java comparisons (custom, fixtures unchanged): daily-queue, daily-collection, javafirst, javafirst-providers, mirrors, event-actions — all exit 0.
- Clippy: only the installed stable 1.99.1 toolchain is available; no separate toolchain compared.

## Open decisions and limitations

- `pixeldrain.eu.cc/api/file/ID` counts as a Pixeldrain identity in history review only (insights' expected case); collection and the provider do not recognise that form. Decide whether collection should.
- Folder Watch rejects a whole watched file when one URL carries a fragment (existing automation behaviour).
- `pkg resume` does not clear engine job waits (`resume JOB` does); Packagizer folders must exist before promotion (existing behaviour).
- The scheduler writes profile limits into `desktop-settings.json` (automation design) and now also activates the insights profile; insights `profile deactivate` resets the throttle to 0.
- No Java GUI/Swing replay, no live providers, no Windows/macOS, no GPU renderer, no `nix build` of the flake in this run; RAR stays blocked; saved passwords stay session-only.


## Finalization pass (`daily/finalization-YwAFAtfb` on `60c1329b`)

### User-approved fixes (each reproduced before fix, gated on root + desktop)

- **Pixeldrain `pixeldrain.eu.cc/api/file/ID` (`d398c60c`):** `pixeldrain::parse_target` now accepts validated `https://[www.]pixeldrain.eu.cc/api/file/<ID>` (no query/fragment, alphanumeric ID >= 2 chars) as `Target::File(ID)`, mapping canonically to `https://pixeldrain.com/u/<ID>` and `pixeldrain.com://<ID>` across provider recognition, collection, duplicates and history (`insights::identity::extract_provider_id` delegates solely to `collection::identity::provider_id`). Resolution contacts only official Pixeldrain API domains; selected album links (`#album=ID&item=N`) and invalid path rejections (`/u/`, traversal, queries, subdomains) are preserved.
- **Folder Watch per-link processing (`6d7dea68`):** `import_to_linkgrabber` and `import_direct_queue` process supported links individually even when another link in the same watched file carries a query or fragment. Validated provider parameters/fragments (`pixeldrain.com/l/ID?embed#item=N`, `pixeldrain.eu.cc/#album=ID&item=N`) are preserved in `direct::inbox_allowed` without stripping parameters or widening Direct policy; `pixeldrain.eu.cc/api/file/ID` is canonicalized. Rejected links report partial counts and sanitized `scheme://host[:port]/path` diagnostics with credentials, queries and fragments stripped; all-unsupported files still record `ImportStatus::Rejected`.
- **Package resume, Retry Now & binding server deadlines (`401e7d88`):** `Wait` records optional `server_until_ms` for binding server `Retry-After` / provider throttle deadlines (backward-compatible v1 JSON). `Waits::clear_eligible_job` clears only eligible temporary per-job waits, clamping local excess wait to `server_until_ms` while strictly preserving active binding server deadlines and never clearing `Scope::Host` waits. `pkg resume` aligns with single-job paused-job resume (`Paused -> Queued` only); explicit `retry ID` / `pkg retry` and desktop "Retry now" actions clear eligible temporary per-job waits and transition `Failed -> Queued`. `queue force-start` also refuses jobs blocked by host waits or binding server deadlines.
- **Packagizer safe subdirectory auto-creation (`8ccf9710`):** `destination::ensure_safe_subdir` auto-creates missing Packagizer subdirectories at promotion only under canonical authorized destination roots (never `state_root`), walking component-by-component with `validate_name` segment validation (depth <= 16), symlink/traversal/file-collision/race rejection, write-permission probe and `space::ensure` disk-space check, with no silent redirection or overwrite.

### Repaired `desktop-perf.py` & full 10k re-measurement (`5aa19c66`)

Old fixed-coordinate targeting missed because collection added the "Ordered rules" LinkGrabber sub-tab (shifting "Group by package" right of `x=495`, so `(465, 187)` clicked "Clipboard") and packages added "Group by package" to the Downloads grouping `pick_list` (shifting the pick_list to `x=245..394` and moving "Group by folder" to index 2 of 4, so `(400, 250)` clicked "Columns"). `rust/tools/desktop-perf.py` now dynamically locates both controls from the private compositor output and verifies post-action state transitions (folder fold/unfold, package group/ungroup, collapse/expand, search type/erase, non-zero scroll frames), retaining the same methodology and supporting both 3-option and 4-option layouts.

| Action (p50 / p95 / p99 ms, n=30) | perf `a6536067` 10k active | final 10k active | final 10k idle | final 67 active | final real-CLI 67 (n=20) |
| --- | ---: | ---: | ---: | ---: | ---: |
| LinkGrabber tab | 18.7 / 23.3 / 26.0 | 19.8 / 21.5 / 22.3 | 19.2 / 20.3 / 20.7 | 17.6 / 19.3 / 25.3 | 17.4 / 18.8 / 19.5 |
| Downloads tab | 18.6 / 20.7 / 23.5 | 18.9 / 20.5 / 26.0 | 18.9 / 20.2 / 21.6 | 18.7 / 20.0 / 20.9 | 18.4 / 19.5 / 20.9 |
| Download row focus | 14.5 / 27.1 / 45.6 | 14.8 / 25.7 / 33.7 | 13.5 / 15.0 / 15.3 | 14.4 / 27.1 / 38.4 | 14.5 / 15.7 / 15.8 |
| Link selection | 18.4 / 21.6 / 27.7 | 19.7 / 20.6 / 20.8 | 19.6 / 21.1 / 21.8 | 19.2 / 20.6 / 20.7 | 19.0 / 20.1 / 20.8 |
| Package collapse | 15.2 / 17.3 / 17.7 | 17.7 / 19.8 / 19.9 | 18.0 / 18.8 / 19.1 | 15.7 / 17.2 / 17.4 | — |
| Package expand | 15.3 / 16.1 / 16.2 | 17.2 / 21.1 / 27.1 | 17.3 / 18.3 / 18.6 | 15.1 / 16.2 / 16.9 | — |
| Search type | 9.8 / 10.7 / 11.3 | 10.9 / 12.3 / 12.4 | 10.5 / 12.3 / 12.3 | 9.9 / 12.1 / 14.2 | — |
| Scroll frames (120/120) | 16.7 / 22.8 / 24.1 | 16.4 / 23.6 / 30.1 | 16.2 / 22.6 / 32.3 | 16.2 / 22.8 / 25.0 | — |
| Folder fold / unfold | — | — | — | — | 14.7/16.4/17.0 · 30.3/32.8/33.4 |
| Context menu | 23.9 / 27.6 / 42.0 | 24.2 / 34.5 / 36.1 | 24.1 / 26.4 / 26.4 | 23.9 / 38.5 / 45.2 | 25.3 / 27.2 / 27.8 |

LinkGrabber virtualization survived intact: 120/120 scroll frames at 10k active (p95 23.6 ms), 0.0% idle CPU, 10.7% active work CPU, and 46.5 MiB peak RSS (vs 223.5 MiB pre-virtualization).

### +7 MiB peak RSS investigation vs `a6536067`

Controlled interleaved 3-run repeats (`a6536067` vs HEAD on the same host/harness) and `/proc/<pid>/smaps` + merge-commit bisection show no memory leak:
- **Sustained growth check (6 full tab + group + collapse + scroll cycles at 10k):** `46,044 → 46,168 → 46,184 → 46,196 → 46,208 → 46,208 KiB` (0 KiB growth after settling).
- **Exact breakdown at 10k rest (`+7,200 KiB` total):**
  - `+932 KiB RssFile`: read-only mapped binary code/rodata growth (`jd-desktop` 21 MiB → 23 MiB across +7,786 LOC of new desktop screens).
  - `+6,256 KiB RssAnon`: bisected to two merges (`+3,768 KiB` in `m2–m4` from `cli.attach()` startup concurrency distributing 10k-item `list`/`links` allocations across multiple glibc Tokio worker arenas — `[anon]` 4.1 + 3.5 MiB vs single 3.3 MiB arena in `a6536067`, confirmed via `/proc/<pid>/smaps` and `MALLOC_ARENA_MAX=2` saving 1.3 MiB; `+2,676 KiB` in `m5-packages` from `Job` growing +32 B/item for aggregate progress/speed/ETA, `pkg tree --json` `.await` in `refresh()`, and a temporary 10k `BTreeSet` in `prune()`, now skipped when `assignments` is empty).

### Release readiness & toolchain checks

- **Rust 1.99.1 (default) and Rust 1.100.1 (`4f528cbc`):** both pass `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` on root (997 passed, 0 failed, 1 ignored) and desktop (100 passed, plus 19/19 `JD_DESKTOP_TEST_CLI` opt-in on 1.99.1).
- **Combined replay (`daily-e2e.py`):** 42/42 on debug CLI and 3/3 × 42/42 on release CLI (now also verifying `resume` preserves the binding `Retry-After: 3` deadline without waiting the full 900 s local cooldown).
- **Port gates & Java comparisons:** `bash rust/tools/verify.sh` passes 24 `Gate passed.`; all 6 Java comparison scripts exit 0.
- **Nix offline & bundle:** `nix flake show --offline`, `nix flake check --offline --no-build`, and `nix build ...#checks.x86_64-linux.package --offline` (building `jd-cli`, `jd-cli-media`, `jd-desktop`, `jd-desktop-media`, `jd-package-check`) all succeeded on an isolated source copy. Release bundle passed `sha256sum -c`, `smoke_bundle.py`, `jd-doctor.py` (`Overall: OK`), and isolated NixOS Wayland preview launch.
- **CyberFile (`feature/cyberfile-yetishare`):** left separate (worker still active with uncommitted files and no `exit`/`verification.md` at check time).
