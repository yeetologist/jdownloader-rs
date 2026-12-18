# Collection pipeline: file pass, ordered rules, duplicates

Branch `daily/collection-59X4kHZJ`, base `18df29a5`. Closes the gaps listed in [unified integration](unified-integration.md) ("by-file Packagizer/filter passes", "rule conditions beyond the desktop editor's single pattern") on the CLI path that the desktop and daemon use. Earlier engine and fixture work: [daily collection](daily-collection.md).

## Java reference (read before porting)

- `jd/controlling/linkcollector/LinkCollector.handleFinalLink`: `findDupe` by LinkID; an existing *filtered* dupe does not stop the new link; then `linkChecker.check`. With link checks off, `PackagizerController.runByUrl` then `addCrawledLink`.
- `LinkCollector.linkCheckDone`: `getCrawlerFilter().dropByFileProperties(link)` → `addFilteredStuff(link, false)`; otherwise generic variants, `applyJobCrawledLinkModifier(pre)`, `PackagizerController.runByFile`, modifiers (post), `addCrawledLink`.
- `addFilteredStuff`/`getFilteredStuff`/`clearFilteredLinks`: filtered links are kept for restore (when the restore button is enabled) and released on clear. `LinkFilterController` skips a filter whose rule is the link's `matchingFilter`, so a restored link is not re-dropped by the same rule.
- `findDupe` compares plugin LinkIDs inside the LinkCollector only. Duplicates against the download list are an opt-in filter condition (`DownloadListDupeFilter`), not a default.
- `PackagizerRule` actions: package name/key, destination, filename, comment, priority, chunks, enabled, auto-add (`autoAddEnabled`), auto-start, forced start, auto-extraction, stop-after-rule. Conditions (`FilterRule`) are ANDed; there is no OR.
- Defaults: `SubFolderByPackageRule`, `SubFolderByPluginRule`, `DisableParFilesPackageRule`, `DisableRevFilesPackageRule` are shipped static rules. **Not adopted**; see open decisions.

Matched behaviour reused from the recorded fixtures (`fixtures/daily-collection.jsonl`, 15 rows, `bash rust/tools/daily-collection-java.sh`): wildcard/regex semantics, ordered Packagizer overwrite and stop-after, unknown size never drops, restore bypasses only the matching filter. The CLI now runs exactly that engine in the Java order (URL deny → check → accept/deny by file → `run_by_url` + `run_by_file`). No new Java recording was made for the CLI wiring; the comparison is the engine replay plus the Rust process tests below.

## Implementation

| Piece | Path | Notes |
| --- | --- | --- |
| OR conditions | `crates/jd-download/src/collection/conditions.rs` (`match_any`) | Native addition. Default `false` keeps Java AND. Unknown metadata never counts as a match. |
| Rule document v2 | `collection/document.rs` | Ordered packagizer, deny and accept lists; v1 bundles migrate; desktop editor bundles convert; full validation (regex limits, safe folders/names, unique IDs, ≤512 per kind, template ≤1 KiB); diff for previews; enable/move/remove. |
| Facts store | `collection/facts.rs`, `collection.db` | File name, size, availability per inbox URL; restore bypasses; per-job extraction override. Versioned schema (`user_version` 1). |
| Identity | `collection/identity.rs` | Tiers: trusted SHA-256 → stable provider file ID (Pixeldrain `/u/`, `/api/file/`, filesystem file; Filester `/d/`) → URL without fragment (scheme and query kept; Pixeldrain `#item` kept). Conflicting trusted checksums downgrade to a hint. File name (+size) is a hint only. |
| CLI wiring | `crates/jd-cli/src/collection.rs`, `collection_cli.rs`, `queued.rs` | `check` runs the file pass and prints extra `ID …` lines after the unchanged first line. `collect` dedups against inbox, queue and history; promotion skips filtered links; extraction override honoured after transfer. `collection` verb: rules, export, import, rollback, enable, disable, move, remove, preview, explain, state, confirm. |
| Desktop | `desktop/src/inbox/check.rs`, `desktop/src/inbox/advanced.rs` | Check status shows "Filtered after check by RULE". LinkGrabber → Ordered rules tab: list with enable/disable and up/down, schema-2 JSON validate (dry-run diff) and apply, undo last change, export to editor, explain a link. All through `jd-cli collection`; no table or renderer hot-path changes. |

### Deliberate differences from Java

- **File-pass filtered links keep their inbox row** (shown in `filtered`, skipped by promotion) instead of leaving the list. Inbox IDs are positional and the desktop checks in parallel; removing rows mid-check would retarget other checks. `clear-filtered` removes them.
- **Duplicates against queue/history** (native, requested): a strong identity match with a queued/running/paused job or a *completed* history job moves the new link to the recoverable filtered list as `Duplicate`. Failed/cancelled history only yields a note. Restore inserts it without re-checking.
- **Packagizer results are recomputed at promotion** from current rules and stored facts rather than frozen at check time, so rule edits apply immediately.
- **Auto-confirm** applies only when a rule explicitly sets `auto_confirm`, the link was checked available (the only "trusted" state the CLI assigns), is not filtered and has no strong duplicate. It runs only via `collection confirm`; nothing is promoted automatically by default.
- Linear-time regex instead of `java.util.regex`; no script or arbitrary code in rules.

## Verification

Process tests (`crates/jd-cli/tests/collection_pipeline.rs`, synthetic loopback, fresh temp state):

- `file_pass_filters_after_check_and_drives_placement`: size deny only after check; accept exception; capture template `Pkg-<jd:orgfilename:1>`; promotion refused while filtered; explain trace; explicit confirm queues one job into the package folder; restore bypass survives re-check; `collection state` JSON.
- `duplicates_across_queue_are_recoverable_and_weak_hints_stay_hints`.
- `ruleset_import_validates_previews_orders_and_rolls_back`: invalid regex rejected without writing; dry-run; OR rule in URL and file pass; move/disable/rollback; export → re-import is a no-op; desktop bundle conversion.
- `scale_paste_import_display_and_live_edits_during_transfer`: 50 rules, 100 pasted, 1,000 imported, 10,000 inbox entries, rule edit and collection while a 400,000-byte loopback transfer runs; transfer completes intact.

Unit tests: identity (4), document (3), facts reopen (1), engine OR (1), desktop note (1), desktop rule listing (1), command parse (1). Desktop-to-CLI (`JD_DESKTOP_TEST_CLI`): `advanced_panel_validates_applies_toggles_and_rolls_back_via_cli`. Existing desktop-to-CLI tests with `JD_DESKTOP_TEST_CLI` cover the synthetic clipboard path through the same `grab` command.

### Measurements (debug build, shared Linux host, not controlled)

Baseline: base commit `18df29a5` CLI built separately, same input (three files of 1,000 offline `http://127.0.0.1:9/bulk/N.bin` links, no rules):

| Step | Base | This branch |
| --- | --- | --- |
| grab 1,000 (empty inbox) | 29.27 s | 0.55 s |
| grab next 1,000 | 80.38 s | 0.64 s |
| grab next 1,000 | 129.19 s | 0.64 s |
| `links-wal` after 3,000 | 29,499,232 B | 0 B |

Cause: every inbox insert reopened Turso, which re-read an ever-growing WAL (quadratic). Fix: one transaction per collect (`Inbox::insert_many`) and a WAL checkpoint. The base run overlapped a background test build, so the base column is an upper bound.

Pipeline test line (50 rules, transfer running): `paste_100_ms=527 import_1000_ms=1039 repeat_100_ms=468 import_8900_ms=7173 links_10000_ms=177 state_10000_ms=486 explain_ms=614 rules=50 transfer_overlapped=true`. Every step is a separate process over the same state directory, so each measures a cold restart and reload.

## Interfaces for other agents

Read-only, versioned; do not depend on uncommitted peer work.

- `jd-cli collection state` → one JSON object, `schema: 1`: `inbox[]` (`id`, `url`, `facts{filename,size,available,sha256,checked_at}`, `filtered{url,rule_id,rule_name,pass,reason}`, `identities[{tier,key}]`, `duplicates[]`, `hints[]` with `place` `inbox|filtered|queue|history`, `reference`, `state`, `tier`, `hint`, `reason`), `filtered[]`, `records[]` (all indexed inbox/filtered/queue/history evidence) and `rules[]` (`kind`, `position`, `id`, `name`, `enabled`, `match_any`). Insights and history can consume this without opening databases.
- `jd-cli collection explain ID` / `preview URL [--name --size --available]`: human-readable reasons per pass and rule.
- Library: `jd_download::collection::identity::{identities, Index, Evidence, Record, Lookup}` for identity decisions; `facts::FactStore::{all, bypasses, extractions}` for read access to `collection.db`; `document::{parse, RuleDocument, diff}` for rule files.
- Packages: Packagizer package/folder/priority are applied by existing `add-links` placement; per-job extraction overrides live in `collection.db` `job_extraction`.
- Automation: trigger explicit auto-confirm with `jd-cli collection confirm [--dry-run]`; it reuses `add-links` promotion and the queue lock.
- Files: `filtered-links.json` gained optional `pass`/`reason` (older binaries ignore them); `filtered-links.lock` serialises filtered-list writers (collect, check, restore, Folder Watch).

## Limits and open items

- Compatibility: no existing schema changes. `links.db`, `catalog.db` and the desktop `collection-rules.json` (schema 1) are untouched; new state lives in `collection.db` and `collection-ruleset.json`. Older binaries ignore both and the optional filtered-entry fields, so downgrading loses only the new behaviour. Rule edits keep `collection-ruleset.prev.json` for `collection rollback`.

- Open decisions: enable Java's four static default Packagizer rules? Auto-confirm trigger beyond the explicit `collection confirm` (e.g. daemon tick)? Should `links` hide file-filtered rows (requires stable IDs first)?
- The Ordered rules tab edits schema-2 JSON as text plus enable/order buttons; there is no form builder for individual conditions. The simple desktop editor and its file are unchanged. The tab was exercised through its CLI calls (`advanced_panel_validates_applies_toggles_and_rolls_back_via_cli`), not visually rendered.
- Checksums: only catalog digests and stored facts feed the checksum tier; provider SHA-256 from Pixeldrain/Filester metadata is not yet recorded at check time.
- GoFile/Bunkr identity falls back to the URL tier (their URL leaf can be a file name, not an ID).
- No live provider, clipboard session or Java recording of the CLI wiring.
