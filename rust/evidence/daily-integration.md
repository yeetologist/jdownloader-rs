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
