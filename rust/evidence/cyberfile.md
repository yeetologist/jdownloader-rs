# CyberFile (YetiShare) — Java reference, Rust port and verification

Scope: approved expansion to CyberFile only (`cyberfile.me`, alias `cyberfile.su`, optional `www.`). Public files, shared collections, folder hashes and legacy numeric folders with optional `sharekey`. Generic YetiShare behaviour is ported only where CyberFile uses it; no other YetiShare host is enabled.

## Java sources (read-only, unmodified)

| Source | Revision | Licence |
| --- | --- | --- |
| `svn_trunk/src/jd/plugins/hoster/CyberfileSu.java` | 47937 | GPLv3-or-later JD-Team header |
| `svn_trunk/src/org/jdownloader/plugins/components/YetiShareCore.java` | 54345 | No per-file header; covered by the JDownloader GPLv3 licence in `svn_trunk/ressourcen/license.txt` |
| `svn_trunk/src/jd/plugins/decrypter/GenericYetiShareFolder.java` | 53513 | GPLv3-or-later JD-Team header |

Callers and inherited defaults traced: `LazyPlugin` compiles plugin patterns `CASE_INSENSITIVE`; `jd.parser.Regex`/`containsHTML` use `CASE_INSENSITIVE | DOTALL`; `Plugin.buildHostsPatternPart` quotes domains; `SizeFormatter.getSize` uses decimal units unless `ib`/`ig` occurs; `PluginForDecrypt.getUserInput` asks `UIOManager` for crawler passwords.

### Recorded reference behaviour

- Hoster pattern `https?://(?:www\.)?(cyberfile\.me|cyberfile\.su)/(?!folder|shared|account|upgrade|faq|register)[A-Za-z0-9]+(?:/[^/<>]+)?` (the reserved lookahead is a case-insensitive prefix, so `/Folder1`, `/accountx` are excluded but `/terms` is a file id). Crawler pattern `/(folder/([a-f0-9]{32}|\d+(/…)?(\?sharekey=…)?)|shared/[a-z0-9\-_]+)`; numeric ids take the legacy branch first.
- Identity `cyberfile.me://<fuid>` (case-sensitive, ignores alias, `www.` and filename). Anonymous: resumable, 1 chunk, unlimited simultaneous downloads.
- Linkcheck: `GET https://www.<host>/<fuid>~i`, `checkErrors` on `?e=`, offline when the final URL lacks `~i` or 404, `scanInfo` name/size heuristics, `Status: Deleted` offline; any other error leaves the link online.
- Download: content page → `showFileInformation(<id>)` → `POST /account/ajax/file_details u=<id>&p=true` → optional `folderPasswordForm` (POST `folderPassword`, JSON `success`) → continue link (`openUrl(…download_token=…)`, `source:`, quoted `download_token`, `/files/`, timers) or `triggerFileDownload(<id>)` → `/account/direct_download/<id>`; waits from `x-data`/`dlTimer`/`var seconds`; CAPTCHA forms are solved interactively in Java (not ported).
- `checkErrors`, `checkResponseCodeErrors` and `checkErrorsLastResort` tables (wait durations recorded in `fixtures/javafirst-providers.txt`).
- Crawler: `load_files` with `pageType=folder&nodeId=<id>` or `pageType=nonaccountshared&nodeId=` and `perPage=100`; breadcrumbs `btn btn-white` form the relative path and package; items from `dttitle…` blocks; subfolders `/folder/<32hex>` are emitted for re-crawl; `EMPTY_FOLDER` when nothing found; legacy `/folder/<digits>` parses `table#fileData` and falls back to the modern flow.


## Rust implementation

| Concern | Rust path |
| --- | --- |
| Patterns, identity, aliases, reserved paths, scoped password book | [`cyberfile.rs`](../crates/jd-download/src/cyberfile.rs) (`parse`, `canonical`, `link_id`, `redact`, `Passwords`) |
| Java-equivalent HTML/JSON parsers (`scanInfo`, `checkErrors`, response codes, last resort, continue links, waits, CAPTCHA markers, breadcrumbs, items, legacy tables) | [`cyberfile/page.rs`](../crates/jd-download/src/cyberfile/page.rs), password forms through `jd_form::DocumentParser` |
| Bounded session (4 MiB bodies, 5 validated redirects, 32 cookies on CyberFile hosts only, cancellation) | [`cyberfile/net.rs`](../crates/jd-download/src/cyberfile/net.rs) |
| Folder/shared/legacy crawl | [`cyberfile/crawl.rs`](../crates/jd-download/src/cyberfile/crawl.rs) |
| Linkcheck, file resolution, media fetch and renewal | [`cyberfile/file.rs`](../crates/jd-download/src/cyberfile/file.rs) |
| CLI recognition, expansion, crawl facts, promotion, check | [`queued.rs`](../crates/jd-cli/src/queued.rs), [`unified.rs`](../crates/jd-cli/src/unified.rs), [`commands.rs`](../crates/jd-cli/src/commands.rs) |
| Transfer target, connection cap, waits, diagnostics, exit codes 60–71 | [`transfer.rs`](../crates/jd-cli/src/transfer.rs), [`engine.rs`](../crates/jd-cli/src/engine.rs), [`diagnostics.rs`](../crates/jd-cli/src/diagnostics.rs), [`main.rs`](../crates/jd-cli/src/main.rs) |
| Session-only password intake | [`secrets.rs`](../crates/jd-cli/src/secrets.rs) (`--cyberfile-passwords-stdin`) |
| Desktop prompt, session book, messages, history chip | [`desktop/src/cyberfile.rs`](../desktop/src/cyberfile.rs), [`desktop/src/cli.rs`](../desktop/src/cli.rs) |
| Provider caps, identity, insights, waits | `insights.rs`, `insights/profiles.rs` (`HARD_MAX_CHUNKS_CYBERFILE = 1`), `collection.rs`, `collection/identity.rs`, `waits.rs` |

## Java replay and comparison

`bash rust/tools/javafirst-providers.sh` compiles the unmodified Java plugins with [`CyberfileCases.java`](../tools/javafirst_providers/CyberfileCases.java) and replays them against the synthetic loopback fixtures in [`fixtures/cyberfile/`](../fixtures/cyberfile/) (route table `routes.txt`, no real traffic). The harness only rewrites hosts to loopback, follows redirects like `createNewBrowserInstance()`, and answers crawler password prompts through `UIOManager`. Its 174 `CyberfileCases` rows are recorded in [`fixtures/javafirst-providers.txt`](../fixtures/javafirst-providers.txt) (existing Pixeldrain/Filester rows unchanged).

The Rust tests in [`cyberfile/tests.rs`](../crates/jd-download/src/cyberfile/tests.rs) read those recorded rows and the same fixture files, and run the real Rust functions through an in-process route table:

| Java rows | Rust check | Result |
| --- | --- | --- |
| `pattern` (18 URLs: aliases, `www`, case, names, trailing slash, hashes, legacy ids/sharekeys, shared ids, reserved prefixes, `/terms`) | `recognition_and_identity_match_java_patterns` | identical host/crawler acceptance and link IDs |
| `info` (7) | `linkcheck_matches_java_info_rows` | identical names, sizes and offline classes; `Wait`/`Priv` stay online at linkcheck exactly as in Java |
| `errors` (13), `code` (5), `page` (2) | `error_classification_matches_java_rows` | identical `checkErrors`, `checkErrorsLastResort`, response-code classes and wait durations, CAPTCHA, timers and internal IDs |
| `download` (3, incl. wrong-then-right password) | `download_resolution_matches_java_continue_links` | identical continue links; `triggerFileDownload` resolves through `/account/direct_download/<id>` |
| `crawl` (12 cases, 106 file rows) | `crawl_matches_java_with_documented_pagination_fix` | identical names, sizes, file IDs, packages and paths per folder, empty/offline/private/password errors |

Additional Rust-only checks (labelled custom): bounded/cancellable/cycle-safe crawl, scoped passwords never printed, media resume and renewal through the stable ID, HTML/JSON media rejection, end-to-end CLI test [`jd-cli/tests/cyberfile.rs`](../crates/jd-cli/tests/cyberfile.rs) and desktop tests.

### Deliberate differences

| Difference | Reason / decision | Impact | Regression check |
| --- | --- | --- | --- |
| Pagination continues while `Next` points to `page + 1` and the page is full; Java stops (inverted condition) | Java truncates real folders (live: 100 of 191 files) | More files imported, still bounded (200 pages, 20,000 files) | `crawl_matches_java_with_documented_pagination_fix` (Java 100, Rust 103) |
| Subfolders inherit the parent path (`Share/Sub`); Java re-crawls each subfolder separately and only knows its own breadcrumb | Task requires preserved hierarchy | Nested packages/folders | e2e asserts `My Share & More/Locked/secret.bin` |
| One crawl expands nested folders (depth 16, 256 folders) with cycle protection instead of emitting folder links for later re-crawl | Avoids unbounded re-crawl loops | Folder links are never stored | `crawl_is_bounded_cancellable_and_cycle_safe` |
| A failing subfolder is reported as a partial failure (exit 71) while other files are collected; Java aborts only that crawl job | Honest partial failures | Desktop shows a partial message | `ShareA` case and e2e |
| No CAPTCHA solving, account login, premium or API-key flows | Out of scope by policy | CAPTCHA → code 70, private/premium → 69 | page/error rows |
| Passwords come only from the session book or prompt and are never stored; Java persists `setDownloadPassword` | Security requirement | Re-enter after restart | e2e scans the state directory; desktop test |
| Linkcheck name is Java's `scanInfo` name (LinkGrabber/Packagizer), final filename is the media URL leaf, matching `DownloadLinkDownloadable.updateFinalFileName` (no Content-Disposition on CyberFile) | Java parity | Collection facts keep the listing name; output uses the leaf | e2e output path |

No hashes are offered by CyberFile (Java and live): integrity uses validated length/`Content-Range`, `ETag`/`Last-Modified` resume validation and optional user `--sha256`.

## Application verification (synthetic loopback)

`cargo test -p jd-cli --test cyberfile` runs the real binary against a loopback server built from `routes.txt` (media bodies scaled ×1024): paste (offline collect, alias/`www`/name dedup, reserved path ignored) → recognition → `grab --expand` with a scoped folder password on stdin → crawl (2 pages + nested folders) → collection facts → inbox duplicate suppression → `check` (online and offline) → promotion with `--sha256` → password-required promotion exits 63, then succeeds with a file-scoped password → `start` interrupted mid-body and killed → restart resumes with `Range` (asserted offset > 0) → digest verified → nested path `My Share & More/Locked/secret.bin` → completed-history duplicate moved to filtered → `history --provider cyberfile` → state directory scanned for the password. The server asserts at most one concurrent media connection per file although `--connections 4` is requested.


## Live smoke (approved resources only)

Bounded sequential harness outside the repository (raw TLS byte accounting via `ssl.MemoryBIO`, persistent ledger reserved before every request, host/path allow-list, redirect validation, 1 MiB page cap, 16 KiB media sample with cancellation, challenge stop). Only sanitized structural facts were recorded; no ids, names, tokens or bodies are committed.

| Probe | Requests | Result |
| --- | --- | --- |
| File info page, content page, `file_details` (×3 runs) | 9 | 200 HTML, session cookie, `showFileInformation`, `openUrl` with a `download_token` on a CyberFile media subdomain; no wait, CAPTCHA, password or hash offered |
| Media sample (`Range: bytes=0-16383`) | 1 | 206, `Accept-Ranges`, `Content-Range`, `ETag`, `Last-Modified`, no `Content-Disposition`; cancelled at 16 KiB |
| Shared collection landing + `load_files` | 4 | `nonaccountshared` session flow; root has one subfolder and no files |
| Subfolder landing + `load_files` pages 1–3 | 6 | 100 + 91 + 0 items; Java's `Next` regex yields `2` on page 1 |
| Total | 20 | 1,470,805 bytes including TLS overhead (limit 100,000,000); 1 cancellation |

Finding: `GenericYetiShareFolder` stops when the `Next` page equals `page + 1` (inverted condition), so Java imports only the first 100 of 191 files in that subfolder.

Live samples, cookies, ledger and harness were kept outside the repository under the launcher temporary directory and removed after the run. The live media sample was not compared against a full download (none was made).

## Gate results (Linux, 2026-12-18)

- Workspace: `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace --no-fail-fast` 179 targets, 1,001 passed, 0 failed (one existing ignored test). Provider regressions in that run: `providers.rs` (Pixeldrain/Filester), `download.rs` (direct), `journeys.rs`, `daily_integration.rs`, `engine_waits.rs`, `live_queue*.rs`, `mirrors.rs`, GoFile and Bunkr unit/CLI tests.
- Desktop (separate manifest): fmt and strict Clippy clean; 103 passed, 19 opt-in ignored, with and without `JD_DESKTOP_TEST_CLI`. With `--include-ignored` and the matching CLI, `live::active_run_keeps_linkgrabber_and_queue_live` times out only inside the full parallel suite and `cli::tests::one_instance_per_state_directory` fails intermittently; both reproduce identically on the unmodified base `60c1329b` (exported with `git archive`, built in a separate target). The live-queue UI test passes alone 3/3 on this branch. Not waived; reported as pre-existing.
- `bash rust/tools/javafirst-providers.sh` (compare mode) matches; `bash rust/tools/verify.sh` "Gate passed"; `python3 rust/tools/daily-e2e.py CLI`: 41 passed, 0 failed.
- `nix build --offline .#jd-desktop` built the matched desktop and bundled CLI from this tree; `nix run --offline .#jd-desktop -- --state "$(mktemp -d)"` stayed up until a timeout with isolated state, and its bundled `jd-cli` recognizes CyberFile links.

## Limitations

- CAPTCHA, account, premium and API flows are reported, not implemented. Waits and limits follow Java durations; no bypass.
- A running background worker keeps the password book it was started with; enter passwords before starting it, or stop/start it after a new prompt.
- File-scoped passwords for files in protected folders reach later commands only through the desktop session book (from `cyberfile-protected URL INDEX` markers) or a CLI user's own stdin book.
- The legacy `/folder/<id>` flow and `triggerFileDownload` are verified only against synthetic fixtures; the live resources used the modern flow.
- Windows/macOS and target-platform packaging were not exercised.
