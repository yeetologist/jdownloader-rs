# JDownloader migration checkpoint

[Desktop performance](evidence/desktop-performance.md): `MainTabbedPane` and package-table input → native iced tab panels, bounded LinkGrabber rows and snapshot indexes. Source comparison, synthetic Wayland and CLI replay, not a Java UI gate or a new export.

Unified integration (`1d9704a8`): all ten feature branches integrated; see [unified integration evidence](evidence/unified-integration.md) for wiring, verification, known issues and open decisions. Media: [MEDIA_PROGRESS.md](MEDIA_PROGRESS.md) and [ADR 0004](../docs/adr/0004-media-yt-dlp-ffmpeg.md).

[Java-first remediation](evidence/java-first-audit.md#remediation-status) since `2d09ed41`. Fixed for the tested paths: G1, G2, D1, D2, G3, G4, G5, B1, B2, Q1, Q2, Q3. Partial: B3 (no timed host cooldown), T6 (header does not override a safe URL leaf), G6 (no password prompt), B4 (CDN URLs stay Direct). Measured, awaiting decision: T1 (stream remaining range for no-digest Direct jobs; would change `crash.rs` expectations) and T2 (segment size). Verified or preserved without change: T3, T4, T5, Q4, Q5, Q6, Q7, Q8. `bash rust/tools/javafirst.sh` replays the unmodified GoFile, DirectHTTP, Bunkr and HTTPDownloader sources against synthetic loopback fixtures and compares with [`fixtures/javafirst.txt`](fixtures/javafirst.txt); `bash rust/tools/rangeplan.sh BIN` measures request plans. Custom comparisons, not rust-anything gates.

Original audit baseline: `2d09ed41`.

Recognized GoFile entries and Bunkr file pages use Java plugin chunk caps and scoped media referrers. Bunkr jobs now keep the file page as identity, so the policy survives restart. Offline Rust tests are not Java gates or live performance measurements. See [transfer modes](crates/jd-cli/README.md#transfer-modes).

GoFile conditional parallel transfers and provider checksum verification are native additions, not new Java gates. See [full download timings](HANDOFF.md).

Batch 7: [standalone reliability checks](evidence/e2e.md) exercise large files, fault handling and restart. Provider renewal, mixed imports, split archives and desktop monitoring are native behavior, not new Java gates or recordings.

[GoFile streaming resume](crates/jd-download/tests/probe.rs) checks interrupted bodies and conditional suffix requests independently of Java. GoFile public shares are a standalone Rust feature based on `GoFileIoCrawler` and `GofileIo`. Synthetic checks and live import, metadata and queue promotion, not a Java gate or recording.

Batch 6 extends standalone Rust behavior only: CLI/desktop policies, diagnostics, lifecycle, table and inbox workflows, bounded 7z extraction, Bunkr transfer checks and Nix distribution. No new Java gates or recordings.

Baseline: `224b8d9d`, rust-anything 6.1.0. **3 of 636 analyzer packages complete; 6 more have partial bridge coverage.** [Progress](PROGRESS.md) lists all twelve passing export gates, 6,564 matching recordings and retained methods. The two new complete packages preserve a constant toolbar string and an always-false email stub. They do not implement a toolbar or email validation. The [direct downloader](crates/jd-cli/README.md) runs without Java. The [native desktop client](desktop/) uses the CLI, not Swing. No app replay, shadow, switch or lift.

| Source | Native library | Verification | Status |
| --- | --- | --- | --- |
| [EditDistance](../svn_browser/src/jd/utils/EditDistance.java) | [jd-distance](crates/jd-distance) | [JNI](ports/edit-distance), [audit](evidence/edit-distance-audit.jsonl) | 3/3 methods gated, not enabled |
| [Form and InputField](../svn_browser/src/jd/parser/html/) | [jd-form](crates/jd-form) using jd-distance | [Custom Java comparison](evidence/forms.md) | Ordered operations, [partial HTML parsing](evidence/parser.md), [metadata and preferred submit](evidence/selection.md) and [ordered form data](evidence/parts.md), [document forms and HTTP(S) actions](evidence/document.md); no Form gate |
| [Browser and RequestHeader](../svn_browser/src/jd/http/) and [requests](../svn_browser/src/jd/http/requests/) | [jd-form](crates/jd-form/src/plan.rs) | [Custom Java comparison](evidence/requests.md) | Partial plans, [offline checks, file bytes, cookies and redirects](evidence/offline-http.md); neither HTTP package gated |
| [HTTPConnectionImpl and HTTPConnectionUtils](../svn_utils/src/org/appwork/utils/net/httpconnection/) | [jd-form](crates/jd-form/src/response.rs) | [Offline response replay](evidence/responses.md) | Partial metadata and response processing, plus Browser redirect policy and server cookie operations; no HTTP gate; standalone transport is separate |
| [ChunkedInputStream and LimitedInputStream](../svn_utils/src/org/appwork/utils/net/) and HTTP codecs | [jd-form](crates/jd-form/src/streaming.rs) | [Offline framing and decoding](evidence/streaming.md) | Bounded buffered replay and [incremental reader-to-writer replay](evidence/incremental.md), partial Java comparisons and Rust policies; no HTTP gate |
| Download policies | [jd-download](crates/jd-download) | [Rust integration tests](evidence/download.md) | [Offline resume and publication](evidence/engine.md), Turso queue and checkpoints; [range comparison](evidence/rangeflow.md), no Java gate |
| Direct download | [jd-cli](crates/jd-cli) | [Loopback tests](crates/jd-cli/tests/download.rs) | [Transport](crates/jd-download/src/transport.rs) and [sequential runner](crates/jd-download/src/runner.rs), one full GET per invocation; no persistent resume |
| Persistent queue | [jd-cli](crates/jd-cli/README.md) | [Process tests](crates/jd-cli/tests/persistent.rs), [restart](crates/jd-download/tests/rangeget.rs) | Concurrent dispatch, pause/cancel, proof recovery, conditional ranges, retries, per-job sessions; not a Java gate |
| Link collection and packages | [CLI](crates/jd-cli/README.md) | [Process tests](crates/jd-cli/tests/persistent.rs) | Local extraction, native registry, Direct plugin, ordered Turso inbox and package priority; no Java plugin execution |
| Bunkr album and file pages | [Link extraction](crates/jd-download/src/grab.rs) | [Synthetic HTML](crates/jd-download/tests/grab.rs) and [offline queue test](crates/jd-cli/tests/persistent.rs) | Static files and dynamic download buttons with fresh signing; queue-only live check, synthetic expiry recovery; not a Java gate |
| Live queued transfers | [Transfer paths](crates/jd-cli/src/transfer.rs) | [Interruption and overlap](crates/jd-cli/tests/crash.rs) | Conditional resume, durable parallel recovery, unknown-length streams, shared rate limits and snapshots; synthetic loopback only |
| Desktop and monitoring | [iced client](desktop/), [loopback HTTP](crates/jd-download/src/local.rs) | [Process tests](crates/jd-cli/tests/persistent.rs) and desktop tests | Themed client, selection, folders, persistent preferences, background control, history, read-only API; not a Java gate |
| Live LinkGrabber and queue edits | [jd-cli](crates/jd-cli/src/queued.rs), [run_feed](crates/jd-download/src/parallel.rs), [desktop](desktop/src/model.rs) | [Concurrent CLI test](crates/jd-cli/tests/concurrent.rs), [desktop live test](desktop/src/live.rs) | Follows AddLinksDialog/LinkCollector and DownloadWatchDog refill as read; [evidence](evidence/live-ui.md); no Java replay |
| Waits, retries and daemon session ([DownloadWatchDog](../svn_trunk/src/jd/controlling/downloadcontroller/DownloadWatchDog.java), [DownloadLinkCandidateSelector](../svn_trunk/src/jd/controlling/downloadcontroller/DownloadLinkCandidateSelector.java)) | [waits](crates/jd-download/src/waits.rs), [engine](crates/jd-cli/src/engine.rs), [session](crates/jd-cli/src/session.rs) | [Engine evidence](evidence/daily-engine.md), [daemon tests](crates/jd-cli/tests/engine_waits.rs) | Java result→wait tables, host/file scope, retry budget, persistent countdowns, restart session, existing-file policy ([conflicts](crates/jd-download/src/conflicts.rs), [existing](crates/jd-cli/src/existing.rs)), forced-start lane, Retry-After deadlines; source-read only, no Java replay |
| ZIP, TAR, TAR.GZ and 7z extraction | [archive](crates/jd-download/src/archive.rs) | [Synthetic archives](crates/jd-download/tests/archive.rs) | Bounded manual and opt-in post-download extraction, not a Java gate |
| Standalone distribution | [Portable previews](packaging/) | [Custom loopback benchmark](evidence/standalone-bench.md) and synthetic bundle tests | Native Linux debug pair checked; other native runners unverified |
| UnixSplitInputStream | [unixsplit](ports/unixsplit/native) | [Filename suffixes](evidence/unixsplit.md) | Two static filename exports gated, not file I/O or stream reading |
| WebView2UrlFilter | [webviewhosts](ports/webviewhosts/native) | [Host extraction](evidence/webviewhosts.md) | One export gated; two address methods remain Java |
| Two-hop redirects | [jd-form](crates/jd-form) | [Java comparison](evidence/browserflow.md) | Secure cookie replacement differs; queued transfers use a separate same-origin redirect loop |

`units.jsonl` is the source inventory, not completion evidence. Analyzer results: 7,202 sources (1,046,970 LOC), 204 ready and 432 caution units; 223 tests and one build-path file outside source units are listed in `outside-analysis.txt`. One parse error in `svn_trunk/src/org/jdownloader/crosssystem/macos/` makes that unit partial. The server classification and zero UI files are not reliable for Swing. Hoster/decrypter directories contain 1,436/865 Java files; none verified.

The analyzer reported zero internal dependency edges. `tools/inventory.py` estimates package dependencies from explicit imports (8,601 candidate edges). It overcounts split packages, misses reflection, qualified uses and same-package references; review before choosing a migration order. `status` is analyzer readiness, not a pass. Regenerate from the repository root:

```sh
plan=$(mktemp)
rust-anything analyze . --lang java --whole-app --include 'svn_*/**' --json -o "$plan"
python3 rust/tools/inventory.py "$plan"
rm "$plan"
```

The Java harness compiles every source under the bridge root. Use the original leaf directory as the root for standalone files, a relative manifest root, and `rust-anything map rust/ports/edit-distance --crates rust/ports --check`. Repository-wide `map --write` misses these nested source roots and would overwrite this summary. Gate writes a local audit under the source root; archive new evidence outside the mirror, never commit inside `svn_*`.
| [PixeldrainCom and PixeldrainComFolder](../svn_trunk/src/jd/plugins/hoster/PixeldrainCom.java) | [pixeldrain](crates/jd-download/src/pixeldrain.rs) | [Java replay](evidence/pixeldrain-filester.md), [unit & CLI tests](crates/jd-cli/tests/providers.rs) | Public `/u/`, `/l/` (incl. `#item`), `/d/` filesystem, `pixeldrain.eu.cc` official-API resolution; SHA-256 verification, 1-chunk `/u/` cap, CAPTCHA/abuse surfacing; no premium login; not a Java gate |
| [FilesterMe and FilesterMeFolder](../svn_trunk/src/jd/plugins/hoster/FilesterMe.java) | [filester](crates/jd-download/src/filester.rs) | [Java replay](evidence/pixeldrain-filester.md), [unit & CLI tests](crates/jd-cli/tests/providers.rs) | Public `/d/` files and `/f/` paginated nested folders, v2 download API with token renewal, SHA-256 verification, 4-chunk cap, `JD_FILESTER_PASSWORD` env support; not a Java gate |
