# Checkpoint — 2026-12-18

Desktop responsiveness: local `feature/desktop-performance` on `18df29a5`, not promoted. See [matched Wayland measurements and preview](evidence/desktop-performance.md). Keep tiny-skia and the CLI path. Follow up on link checkbox and active tails, wrapped-card cold layout, small windows and frame pacing; GPU and Swing timing not verified.

Engine (`daily/engine-59X4kHZJ`): fixed the intermittent `live_queue_daemon` `Error: Database` (live queue store dropped its lock while Turso stayed open). The daemon now defers retryable failures into persistent host or file waits (`STATE/waits.json`, Java `DownloadWatchDog` tables) that free the slot and survive restarts; `waits`/`waits clear` inspect and release them. `engine-session.json` repairs a stale pause throttle after restart and drives `daemon --auto`, which the desktop runs at boot. One-shot `start` is unchanged unless `--defer`. Contracts, Java traces and gaps: [engine evidence](evidence/daily-engine.md). Continuation (approved Q12/Q13): existing files are checked before any request with policy Ask (default)/Skip/Java auto-rename/verified reuse and per-conflict confirmed atomic replacement (`policy`, `conflicts`, desktop Logs tab); forced jobs get up to 5 (1–40) extra slots within the 256-connection budget; server `Retry-After` deadlines are never shortened (24 h cap removed); live queue, catalog and package stores truncate their WAL above 1 MiB, ending linear per-command slowdown. Differences: no per-package remembered choice, `add` still refuses existing outputs, forced jobs honour an explicit per-host limit.

# Checkpoint — 2026-12-17

Archives (`daily/archives-59X4kHZJ`): persistent extraction queue in `extraction.db`, `jd-cli extraction ...`, `start --extract` extracts beside running transfers and now completes split sets whose parts finish in later runs (defect reproduced on `18df29a5`). Desktop Extraction tab with secure scoped password prompt. RAR, saved passwords and non-Linux trash remain open decisions; see [extraction evidence](evidence/extraction-queue.md).

Live UI (`2f808b05`): visible multiline LinkGrabber input, collection and queue edits during transfers, running batches admit newly queued jobs. See [live UI evidence](evidence/live-ui.md).

Native Pixeldrain (including `pixeldrain.eu.cc` official-API resolution) and Filester providers implemented end-to-end across `jd-download`, `jd-cli`, daemon and `jd-desktop`; see [Pixeldrain & Filester evidence](evidence/pixeldrain-filester.md). `bash rust/tools/javafirst-providers.sh` replays unmodified `PixeldrainCom`, `PixeldrainComFolder`, `FilesterMe` and `FilesterMeFolder` against synthetic loopback fixtures (`fixtures/javafirst-providers.txt`). Custom comparison, not a rust-anything gate.

Unified integration (`1d9704a8`): all ten feature branches integrated; see [unified integration evidence](evidence/unified-integration.md) for wiring, verification, known issues and open decisions. Media: [MEDIA_PROGRESS.md](MEDIA_PROGRESS.md) and [ADR 0004](../docs/adr/0004-media-yt-dlp-ffmpeg.md).

[Java-first remediation](evidence/java-first-audit.md#remediation-status) since `2d09ed41`. Fixed for the tested paths: G1, G2, D1, D2, G3, G4, G5, B1, B2, Q1, Q2, Q3. Partial: B3 (no timed host cooldown), T6 (header does not override a safe URL leaf), G6 (no password prompt), B4 (CDN URLs stay Direct). Measured, awaiting decision: T1 (stream remaining range for no-digest Direct jobs; would change `crash.rs` expectations) and T2 (segment size). Verified or preserved without change: T3, T4, T5, Q4, Q5, Q6, Q7, Q8. `bash rust/tools/javafirst.sh` replays the unmodified GoFile, DirectHTTP, Bunkr and HTTPDownloader sources against synthetic loopback fixtures and compares with [`fixtures/javafirst.txt`](fixtures/javafirst.txt); `bash rust/tools/rangeplan.sh BIN` measures request plans. Custom comparisons, not rust-anything gates.

Original audit baseline: `2d09ed41`.

Provider transfer policy: fresh desktop settings now use one connection per file (`GeneralSettings.getMaxChunksPerFile`). GoFile entries cap at three and Bunkr file pages at one. Media requests carry the GoFile homepage or validated Bunkr file page as Referer. Bunkr now streams the remaining range without a supplied digest; GoFile verifies available MD5 on this path too. Offline checks only; the earlier timings below do not measure this change.

GoFile full-file follow-up: a 262,840,948-byte archive completed in 48.47 s via the prior one-connection CLI. Two isolated desktop runs with 10 connections took 131.27 and 159.26 s from Start queue through publication. Both passed gzip validation and byte comparison against a browser copy. Runs were not simultaneous or controlled for CDN load. A separate single-connection desktop run failed with a network error after 10 MiB. Restarting the desktop with the ten-connection build and manually resuming started at 10,485,760 bytes, completed in another 135.34 s and matched the browser copy. See [transfer modes](crates/jd-cli/README.md#transfer-modes). Browser speed parity remains unresolved; the earlier CLI time is not a controlled baseline.

Batch 7: use LinkGrabber → Grab all for mixed direct links, Bunkr albums and GoFile shares. Collect stays offline. See [CLI](crates/jd-cli/README.md), [desktop](desktop/README.md) and [recovery checks](evidence/e2e.md). The CLI now pools HTTP connections, accounts for assembly space and retries missing bytes within interrupted ranges. Recheck live provider behavior separately. Adaptive connection counts, continuous clipboard monitoring and a persistent extraction queue are still outstanding.

Earlier GoFile live check (top-level only): An approved live share returned 21 files, zero duplicates on repeat, a successful HTTP 206 metadata probe and one queue promotion. Full transfer and resume remain unverified. See the CLI README.

Batch 6: persistent desktop state, worker reattachment and shared queue policies, rolling diagnostics, grouped Downloads, LinkGrabber checks and naming, 7z extraction, disk preflight, Bunkr stale-link recovery and Nix packaging. Run `nix run .#jd-desktop` at the repository root. The worker now reloads desktop queue settings between batches, superseding Batch 5 below. Test with isolated state. Live transfers and native non-Linux validation remain outstanding.

Bunkr update: `jd-download::bunkr` supports the recognized download button, bounded metadata and signing. Dynamic queue entries retain only a stable public page and output name. An authorized file page passed live import, queue promotion, reopen and separate signing checks without requesting media. Transfer and expiry tests use synthetic data. Live CDN acceptance, full transfer and resume remain unverified. This supersedes older static-only notes below.

Batch 5: the [desktop](desktop/README.md) now has Downloads, LinkGrabber, Packages, Activity and Settings. The [CLI](crates/jd-cli/README.md) has a background worker, history, terminal-job cleanup and opt-in extraction. See the [loopback measurements](evidence/standalone-bench.md) and [portable preview](packaging/README.md). These are standalone features, not Java gates. Linux synthetic checks only; verify native Windows and macOS artifacts separately. Background mode uses CLI defaults, not saved desktop limits. Packaging is manual, unsigned and does not publish a release.

On `rust-migration` in `yeetologist/jdownloader-rs`, `origin` is the independent private project, `upstream` is the SVN mirror. The inherited scheduled mirror workflow is disabled on the new remote, not edited. Do not run its force-push job. Compare and review upstream changes explicitly.

Read [PORT_MAP](PORT_MAP.md), [rules](RULES.md), [dependency candidates](DEPENDENCIES.md) and the [first benchmark](evidence/edit-distance.md). See [current gate counts](PROGRESS.md) and [standalone CLI usage](crates/jd-cli/README.md). Earlier checkpoints below are historical. Use `nix develop` or Cargo with rustfmt, Clippy, JDK 21 and rust-anything 6.1.0. The flake was locked and evaluated; local verification used the installed tools. Run the workspace checks in `../AGENTS.md` and `bash rust/tools/verify.sh` from repository root. The latter copies tracked sources to scratch so gate audit writes never change the mirror. Add each new reference directory to the script and CI sparse checkout before adding a port.

The [ordered form caller](evidence/forms.md) now uses `jd-distance` directly. The optimized build matched 256 fixed and 256 additional scenarios (seed 1294725308), 740 recorded distance cases and 553 fresh ones (seed 597310638); the distance gate passed again. The original JNI benchmark predates the ASCII optimization. Form remains partially verified by a custom harness, not gated.

[Field parser evidence](evidence/parser.md): both Java parsing paths now replay key, value and disabled state. The full verification chain passed for 470 recorded and 256 fresh HTML fragments, 512 ordered-form scenarios, 740 recorded and 551 fresh distance cases. The distance gate passed. No Form gate or app integration yet.

[Metadata and preferred submit](evidence/selection.md): the combined checkpoint passed 550 metadata scenarios through both paths, 525 typed submit scenarios, and 512 HTML-to-selection cases (FORM_SEED=1720123088). Existing form and parser replays passed, as did 740 recorded and 553 fresh distance cases and the distance gate. No Form gate or network submission.

[Ordered form data](evidence/parts.md): `jd_form::form_data` now combines preferred submit filtering, image coordinates and synthetic file metadata. Custom Java comparisons passed for 512 payload, 763 image, 529 upload and 512 mixed scenarios (FORM_SEED=2171414429). Existing comparisons passed; EditDistance gate passed with 740 recorded and 559 separately fuzzed cases (seed 874474425). No actual file upload or network submission.

[Document forms](evidence/document.md): five parallel ports integrated. 4,362 fixed and seeded Java comparisons passed (FORM_SEED=1910751274), plus previous suites. EditDistance gate passed, 740 recorded and 565 separately fuzzed (94417660). Form remains custom-verified only.

[Offline request plans](evidence/requests.md): 8,279 comparisons across ten parallel jobs and integrated plans (FORM_SEED=16122026); 2,560 additional URL checks. EditDistance gate passed, 740 recorded and 555 separate fuzz cases (324654893). 40 workspace tests. No HTTP gate or network submission.

[Offline HTTP checks](evidence/offline-http.md): ten parallel jobs plus two integration suites, 6,434 rows including 340 delimiter harness rows (FORM_SEED=16122027). 91 workspace tests. EditDistance gate passed, 740 recorded and 555 separate fuzz cases (34214311). HTTP packages still partial, not gated or connected. `ParsedForm::checked_plan` supports explicit in-memory files; no implicit reads.

[Offline response checks](evidence/responses.md): nine Java suites, 4,098 fixed plus 9,216 generated rows (16122028–16122031); 128 workspace tests. EditDistance gate passed, 740 recorded, 560 separate fuzz cases (452021836). One gated unit; four other packages partially checked. No HTTP gate or transport.

[Offline framing and decoding](evidence/streaming.md): seven Java suites, 2,495 fixed plus 8,960 generated (16122032–16122036); 188 workspace tests. EditDistance gate passed, 740 recorded and 559 separate fresh cases (293266746). One gated unit and five additional packages partially checked. The replay adapter buffers bodies; it is not a transport.

[Incremental offline replay](evidence/incremental.md): fixed and chunked readers, trailers, streaming gzip/deflate/Brotli, bounded transfer, cooperative cancellation, reuse policy and response sequences. 235 workspace tests passed. Both replay paths matched 36 recorded and 1,280 generated responses (16122037–16122041). Full verification passed with 16122041 and again after fixing the previous CI gzip failure with 929824246. EditDistance gate passed with 740 recorded and 555 separate fresh cases (491903817) on the final run. No change in formal gate count.

[Offline output and resume](evidence/download.md): `jd-download` now stages complete GET replays, verifies SHA-256, seals and publishes without overwriting existing files. Separate resume components cover range planning, validators, response decisions, progress, cancellation, tail rollback and embedded Turso. A restart simulation verifies synced bytes ahead of a stored checkpoint. Linux workspace: 359 tests passed. Existing regression suite passed (16122042), EditDistance 740 recorded and 563 fresh (515365259), gate count unchanged. No live transport or automatic resume loop.

[Offline transfer engine](evidence/engine.md): `Transfer::run` joins automatic sequential range resume to verified publication and reports checkpoint cleanup separately. A scripted queue-to-publication test coordinates retry, lifecycle, scheduling and events. Bandwidth and out-of-order assembly remain separate. Linux: 464 tests, formatting and strict Clippy passed. Existing Java comparisons (16122043), 740 recorded and 554 fresh EditDistance cases (650014814) and gate passed. No new Java gate.

## Hybrid batch 1 — direct download

From `rust/`, run `cargo run -p jd-cli -- download URL --output PATH [--sha256 HEX]`. The rustls transport requests identity encoding, sets a 10 s connect and 30 s read timeout, and disables proxies, redirects and automatic retries. The CLI obtains a full HTTP 200 with known length, then runs one staging and publication attempt through a temporary Turso queue. No cookies, credentials, persistent jobs, automatic resume, plugin execution or desktop UI. HTTPS is implemented but not exercised against an external server.

`runner::run_batch` processes a bounded number of jobs sequentially, with explicit in-memory bindings, retry backoff, cooperative cancellation and optional reconciliation by trusted length and SHA-256. It stops and requeues on dispatch failure. Recovery requires quiescent workers and rebinding. Do not infer that the CLI persists those bindings or retries a consumed stream.

Linux: formatting, strict Clippy, 485 workspace tests and eight progress tests passed. Independent loopback test: 8,388,611 bytes matched exactly; bad SHA-256 left no output and an occupied destination was preserved. Java replays passed with `FORM_SEED=16122060`, including [browser flows](evidence/browserflow.md) and [66 range rows](evidence/rangeflow.md). Rust retains a Secure cookie in a case where Java replaces it, and rejects some ranges Java marks valid. These are custom comparisons, not additional gates.

Ten isolated gates passed (5,821 recorded cases). All ten source maps checked together. See [package totals and gaps](PROGRESS.md), [URLEncode](evidence/urlencode-domain.md) and [Swing conversion](evidence/plainhtml.md). Java gates skip built-in held-out checks; separate fuzzing is not app replay. Bridge-inclusive timings were slower than Java, from 2.2× for MathUtils to 1,347.3× for the constant validator. See individual evidence files for noisy per-method results and AppWork license restrictions. No JNI dependency in the CLI.

Next: bind persistent jobs to trusted destinations and resource identities, reconnect the range engine to fresh GETs and test interrupted transfers through verified publication across process restarts. Check Windows and macOS CI. No external live tests without approval.

## Hybrid batch 2 — persistent CLI

[Queue usage and limits](crates/jd-cli/README.md) supersede the earlier next step. The persistent catalog is separate from the one-shot runner. An exclusive process lock protects Turso. `start` marks a snapshot running, dispatches scoped workers and persists results after joining. An interrupted batch reconciles on the next command. Live pause/cancel are asynchronous; `list` and `resume` require the lock. Outputs are never replaced. No plugin execution or GUI.

Local Linux: formatting, strict Clippy, 521 workspace tests, eight reporting tests. Additional temporary loopback experiment: killed a 2,400,000-byte transfer during its second range, reopened the catalog, saw the metadata GET followed by `bytes=1048576-2097151` and `bytes=2097152-2399999`, and compared the whole file. Also paused a running full stream from a second process, resumed it and required two same-host requests to meet at a barrier with both limits set to two. No external downloads or HTTPS exercise.

[WebView2 host extraction](evidence/webviewhosts.md) passed 270 recorded cases and 135 separate fuzz cases. JNI-inclusive benchmark 113.4× slower. No new complete package: 3/636 complete, five partial, 11 audited gates and 6,091 matches. This checkpoint ran the new port gate, not a full application replay or rerun of the ten historical gates. Overload verification remains outstanding.

Next: replace the initial full GET with a bounded probe where possible, add automated process-kill coverage, reconcile retained partial files and explore queue inspection during active runs. Check cross-platform CI before assuming parity.

## Hybrid batch 3 — local link collection and transfer controls

See [CLI usage](crates/jd-cli/README.md). Ten parallel Freehand GPT-6.3 Astra medium assignments, integrated on `rust-migration`. Local text/HTML and stdin → native registry and built-in Direct → Turso inbox → selected links and priority packages → queued HTTP(S). `status` and `events` read snapshots, not an authoritative catalog or continuous stream. The queue lock still protects catalog operations. Limits are live and persistent. Each parallel request clones probe session state so responses need not arrive before other range requests start.

Linux formatting, strict Clippy, 587 workspace tests and eight progress tests. [CLI process tests](crates/jd-cli/tests/crash.rs) cover forced termination with and without an expected digest, pause/cancel, retry exhaustion, no-clobber and overlapping requests with out-of-order replies. Additional synthetic loopback experiment: duplicate stdin URLs produced one link; an 8 KiB/s limit yielded a live snapshot at 8,190 B/s, then removing it from another process completed all 262,144 bytes exactly. Replayed Java response and exchange fixtures with previous CI seed 2982915156 after preserving a bare final CR. Windows disk path normalization needs hosted confirmation. No public downloads, live TLS, desktop UI, Java plugin runtime or full app replay.

[Unix split filename exports](evidence/unixsplit.md): 473/473 recorded, 138/138 additional fuzz cases, four native tests. JNI-inclusive geometric mean 9.1× slower. Only one of three package files covered. Totals: 3/636 complete, six partial, 12 passing audits and 6,564 matches. Earlier gates were not rerun locally. Separate HexFormatter experiment blocked on a null-array bridge mismatch; no waiver. Retained Java overload comparisons still outstanding.

Next: check hosted CI, reconcile package bindings across catalog/database interruptions, support interrupted parallel assembly and explicit state cleanup, and add a second native plugin. Sequential resume relies on validators; a computed local digest is not an authenticated expected hash. Preserve origin restrictions and private state directories.

## Album discovery follow-up

Explicit HTTPS Bunkr album import and saved HTML filtering are supported. One live album page yielded 52 file pages and zero duplicates on offline reimport. No media fetched or real fixture committed. File-page resolution remains unsupported. Linux formatting, strict Clippy and 589 workspace tests passed.

## Bunkr public file pages

Bunkr is the only host-specific target for this phase. Album import stays lazy; queue promotion now resolves explicit download anchors and public MP4 or full-size image fallbacks. Saved file pages use the same HTML parser. This is synthetic Rust coverage, not a Java gate. No individual live file pages or media were tested. Intermediate pages, dynamic links, query URLs and other host plugins are out of scope for this checkpoint. See [CLI usage](crates/jd-cli/README.md#bunkr-albums-and-public-file-pages).

## Batch 4 — standalone client

The [native desktop client](desktop/README.md) is a separate iced workspace. Build both binaries and set `JD_CLI` to the absolute CLI executable or put them beside each other. See [CLI usage](crates/jd-cli/README.md) for bulk inbox selection, availability checks, package edits, ZIP extraction, loopback monitoring and temporary links. `serve PORT --start` runs one queue snapshot, not an always-on scheduler. Queued full responses may have unknown length. Parallel recovery requires an expected SHA-256, usable ranges and a matching validator; restart with multiple connections to reuse chunks.

Linux: strict Clippy and formatting passed in both workspaces. 653 main tests and 6 desktop tests passed, including killing a parallel transfer and reusing an out-of-order chunk, failed server bind without dispatch, and a desktop subprocess test. Additional synthetic smoke checks: rendered the queue on a private Xvfb display and extracted a deflated ZIP without overwriting an existing destination. No Java source or bridge changes; no new formal gate or app replay.

Bunkr remains the only host-specific target. The previous live check reached a dynamic download page but did not transfer media. Static intermediate parsing and the one-shot `download-temporary` path for an already available direct URL were tested synthetically. No script execution, dynamic generation or automatic renewal. Real Bunkr download and resume remain unverified. No additional live site requests in this batch.
