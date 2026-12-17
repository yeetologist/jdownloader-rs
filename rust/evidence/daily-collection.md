# Daily Driver Smart Collection, Packagizer, Filters & LinkGrabber Evidence

Owner branch: `feature/daily-collection`

## 1. Original Java Reference Behavior (Recorded Before Porting)

Reference entry points in read-only `svn_trunk`:
- `svn_trunk/src/jd/controlling/ClipboardMonitoring.java` — `ClipboardHash` (length + hash deduplication), `HTMLFragment`, adaptive polling / skip flags, password/URL extraction via `HTMLParser`.
- `svn_trunk/src/org/jdownloader/controlling/packagizer/PackagizerController.java` — `runByUrl` (pre-check), `runByFile` (post-check), `applyPackagizerRules` (ordered evaluation, AND across enabled conditions, `alwaysFilter` override, `stopAfterThisRule`), `set` (later rule overwrites field; empty replacement preserves existing field; dynamic `<jd:packagename>` resolved via `replaceDynamicTags`), replacers (`<jd:orgfilename>`, `<jd:orgfilenamewithoutext>`, `<jd:orgfiletype>`, `<jd:orgpackagename>`, `<jd:hoster:-1>`, `<jd:hoster:N>`, `<jd:source:N>`, `<jd:append>`, `<jd:prop:key>`).
- `svn_trunk/src/org/jdownloader/controlling/filter/LinkFilterController.java` — separate deny (`!isAccept()`) vs accept rules, `dropByUrl` and `dropByFileProperties`, restore bypass when `link.getMatchingFilter() != null`.
- `svn_trunk/src/org/jdownloader/controlling/filter/RuleWrapper.java` & `Compiled*Filter.java` — `createPattern` wildcard (`*` -> `.*`/`.*?`, `?` -> `.`) and regex (default `CASE_INSENSITIVE | DOTALL`), unknown metadata semantics (`checkFileSize`, `checkFileType`, `checkFileName` return `false` when metadata is unknown/unchecked and not online).
- `svn_trunk/src/jd/controlling/linkcollector/LinkCollector.java` & `svn_trunk/src/jd/controlling/linkcrawler/LinkCrawler.java` — pre-check `dropByUrl` -> link check -> post-check `dropByFileProperties` -> `runByFile` -> `addCrawledLink`; `filteredStuff` retention and `getFilteredStuff(clear)` restore; `findDupe` duplicate suppression; crawler/provider package vs packagizer package vs various package grouping.

### Isolated Java Fixture Recording

Harness: `rust/tools/daily_collection_java/DailyCollectionCases.java` invoked via `DAILY_COLLECTION_RECORD=1 bash rust/tools/daily-collection-java.sh` (JDK 21, headless, isolated temporary `user.home` and `TMPDIR`, zero edits to `svn_trunk`).

Recorded fixture file: `rust/fixtures/daily-collection.jsonl` (15 cases):
- 10 pattern cases (`RuleWrapper.createPattern` + `CompiledRegexFilter.matches`): wildcard `*` and `?`, case-insensitive default, regex capture, `CONTAINS`, `EQUALS`, `CONTAINS_NOT`, `EQUALS_NOT`.
- 2 Packagizer multi-rule cases (`PackagizerController.runByFile`):
  - `multi_rule_override`: Rule 1 sets `Archives-special_pack`, `/downloads/<jd:packagename>`, `HIGH`, `auto_extract=TRUE`, `comment=matched-r1`; Rule 2 sees updated package/comment and produces `filename=special_pack_clean.zip`, `package=Special-Archives-special_pack`, `folder=/downloads/<jd:packagename>`, `priority=HIGHEST`, `comment=matched-r1+r2`, `auto_extract=TRUE`.
  - `stop_after_rule`: Rule 3 matches and stops evaluation before Rule 4 (`package=Stopped`, `priority=DEFAULT`).
- 3 Deny filter cases (`LinkFilterController.dropByUrl` / `dropByFileProperties`):
  - `unknown_size`: unchecked link with size `-1` is not dropped (`drop_by_url=false`, `drop_by_file=false`).
  - `small_and_restore`: 512-byte online file dropped by `deny-small`; once `matchingFilter` is set for restore, subsequent `dropByFileProperties` returns `false`.
  - `thumb_filename`: `*thumb*` drops `preview_thumb.jpg` with `matched_id=deny-thumb`.

### Intentional Safety & Daily Driver Refinements

- **Safe regex only**: Rust uses the linear-time `regex` crate with compile size limits instead of backtracking `java.util.regex.Pattern`.
- **Mandatory safety checks cannot be bypassed**: Restoring a filtered link bypasses only its ordinary matching deny filter, never credentials-in-URL rejection, path traversal checks, malicious flags, or unsafe schemes.
- **Clipboard opt-in off by default**: Unlike Java's default-on clipboard monitor, Rust defaults clipboard monitoring to OFF, never stores clipboard history or secrets, and uses a synthetic clipboard trait in tests.
- **Auto-confirm off by default**: Optional countdown auto-confirm only applies to explicitly eligible trusted items and never promotes blocked, filtered, offline, or ambiguous entries.
- **Provider metadata ahead of URL guessing**: Native GoFile, Bunkr, direct and media handoff metadata take precedence over filename/path guessing.

## 2. Implemented Architecture & Commits

Branch: `feature/daily-collection` (isolated from `main` and `rust-migration`; no edits to `svn_*`, shared `main.rs`, `layout.rs`, queue internals, or provider extractors).

- `636ff62b` — `test(collection): record Java reference fixtures for packagizer and link filters`
  - `rust/tools/daily_collection_java/DailyCollectionCases.java`, `rust/tools/daily-collection-java.sh`, `rust/fixtures/daily-collection.jsonl`
- `0f88ada7` — `feat(collection): add Packagizer, deny filters, typed conditions, dry-run, and JSON rule bundles`
  - `rust/crates/jd-download/src/collection.rs`, `conditions.rs`, `rules.rs`, `engine.rs`
  - Shared concrete typed conditions (filename, category, extension, size, host, source URL, package name, status, origin, duplicate, comment, provider, resolution, duration, creator, playlist), Exact/Contains/StartsWith/EndsWith/Wildcard/safe-Regex, AND semantics, unknown metadata modeling, ordered `run_by_url` / `run_by_file` + `<jd:...>` substitutions, `drop_by_url` / `drop_by_file`, restore bypass limited strictly to ordinary matching filter, side-effect-free `dry_run`, versioned JSON import/export with preview & rollback, and optional disabled templates.
- `3cb77ed2` — `feat(collection): add persistent Turso grabber store, smart clipboard monitor, async metadata checker, and auto-confirm`
  - `rust/crates/jd-download/src/collection/clipboard.rs`, `store.rs`, `rust/crates/jd-download/tests/daily_collection.rs`
  - Persistent Turso `GrabberStore` (STRICT tables, `schema_version = 2`, WAL-checkpointed `backup_to` / `restore_from_backup`, corruption quarantine recovery via `open_or_recover`), package hierarchy, bounded filtered area (cap 2,000), duplicate suppression across inbox/queue/history with explicit `add_again` and distinct media variants, promotion handoff through existing `Catalog` + `Packages` interface.
  - Opt-in clipboard monitor (off by default, 5m / 30m / until-restart / permanent suspend, restricted fallback, SHA-256 fingerprint deduplication, mixed text+HTML extraction, zero clipboard history or secrets).
  - Bounded async cancellable `MetadataChecker` (`tokio::sync::Semaphore` + `CancelToken`, preserves offline mode) and opt-in `AutoConfirmCountdown` (cancel/review/add-now, trusted non-malicious non-ambiguous items only).
- `f04715ac` — `feat(desktop): add LinkGrabber clipboard controls, rule builder, filtered area, grouped view, and auto-confirm UI`
  - `rust/desktop/src/inbox/clipboard.rs`, `rules.rs`, `filtered.rs`, localized wiring in `rust/desktop/src/inbox.rs`
  - Sub-views inside Inbox (`Links`, `Filtered`, `Rules`, `Clipboard`), grouped collapsible packages, dynamic display filters separate from stored deny filters, visual rule builder CRUD/duplicate/reorder/templates/dry-run/JSON import+export+rollback, bounded filtered area with restore/clear, honest `?` / `~size` / `size` display, native notification hook (`notify-rust`), and auto-confirm countdown bar.

## 3. Verification Results (Raw Final Lines)

### Java Reference Comparison
- Command: `bash rust/tools/daily-collection-java.sh`
- Result: exit `0` (zero diff against 15 recorded Java fixture rows in `rust/fixtures/daily-collection.jsonl`).
- Rust replay (`collection::engine::tests::replays_recorded_java_fixtures`): 15/15 matched.

### Rust Main Workspace (`rust/`)
- `cargo fmt --all -- --check`: exit `0`
- `cargo clippy --workspace --all-targets -- -D warnings`:
  `Finished dev profile [unoptimized] target(s) in 4.73s` (0 warnings)
- `cargo test --workspace`: exit `0`, 0 failures across all crates, including:
  - `jd-download` unit tests: `test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s`
  - `jd-download` `daily_collection` integration & scale tests: `test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.21s`
  - `jd-cli` unit tests: `test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.45s`

### Rust Desktop Workspace (`rust/desktop/`)
- `cargo fmt --all -- --check`: exit `0`
- `cargo clippy --all-targets -- -D warnings`:
  `Finished dev profile [unoptimized] target(s) in 2.89s` (0 warnings)
- `cargo test`:
  `test result: ok. 69 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 0.37s`
  (2 pre-existing tests ignored because they require `JD_DESKTOP_TEST_CLI` pointing to a built `jd-cli` binary.)

## 4. Measured Baselines (Unoptimized Debug Build, Local Linux)

Recorded from `cargo test -p jd-download --test daily_collection -- --nocapture`:
```text
DAILY_COLLECTION_BASELINES paste_100_ms=291 import_1000_ms=2575 dryrun_10000x50rules_ms=972 clip_50_repeat_us=401 restart_1100_ms=344
```

- **100 pasted links** (extract + 50 active rules + Turso persist): `291 ms`
- **1,000 imported links** (50 active rules + Turso persist): `2,575 ms`
- **10,000 displayed entries × 50 active rules** (dry-run evaluation): `972 ms`
- **10,000 displayed entries grouped in desktop UI** (`inbox::filtered::tests::honest_size_formatting_and_10000_display_grouping`): `< 500 ms`
- **50 repeated clipboard events** (SHA-256 fingerprint dedupe): `401 µs` (1 extracted, 49 suppressed)
- **Restart & reload 1,100 persisted links from Turso**: `344 ms`

## 5. Precise Coordinator Integration Hooks & Outstanding Shared Wiring

To avoid rewriting shared `main.rs`, `layout.rs`, or CLI command parsers owned by the coordinator, the following narrow tested hooks are ready for final integration:

1. **Desktop boot & toolbar/tray status (`rust/desktop/src/main.rs`, `desktop.rs`, `view.rs`)**:
   - Load persisted collection prefs & rules on boot via `inbox::clipboard::Prefs::load(&cli.state)` and `inbox::rules::RulesState::load(&cli.state)`.
   - Surface toolbar/tray clipboard status via `app.inbox.clipboard_status_label()` and `app.inbox.clipboard_tray_badge()`.
   - Trigger optional native notifications on clipboard arrival via `app.inbox.notify_collected(count)`.
   - Wire `iced::time::every(Duration::from_secs(1))` tick into `inbox::clipboard::Countdown` when armed, and wire OS clipboard polling (when `clipboard_enabled && suspend.is_active(now)`) using `jd-download::collection::clipboard::ClipboardMonitor` (falling back to `restricted_fallback = true` on restricted Wayland/X11 sessions without bypassing).
2. **CLI / Daemon bridge (`rust/crates/jd-cli/src/`)**:
   - Wire `GrabberStore` into CLI subcommands for persistent LinkGrabber ingest, rule CRUD/dry-run/import/export, filtered restore/clear, and `promote_selected` into `Catalog` + `Packages`.
3. **Unverified / Deferred Scope**:
   - Live OS clipboard polling on Wayland/X11/Windows/macOS desktop sessions (synthetic `ClipboardSource` tested; live desktop session intentionally not started).
   - Live provider network calls (synthetic fixtures and isolated loopback only per policy).
