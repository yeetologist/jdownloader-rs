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

Harness: `rust/tools/DailyCollectionCases.java` invoked via `DAILY_COLLECTION_RECORD=1 bash rust/tools/daily-collection-java.sh` (JDK 21, headless, isolated temporary `user.home` and `TMPDIR`, zero edits to `svn_trunk`).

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
