# Checkpoint — 2026-12-16

On `rust-migration` in `yeetologist/jdownloader-rs`, `origin` is the independent private project, `upstream` is the SVN mirror. The inherited scheduled mirror workflow is disabled on the new remote, not edited. Do not run its force-push job. Compare and review upstream changes explicitly.

Read [PORT_MAP](PORT_MAP.md), [rules](RULES.md), [dependency candidates](DEPENDENCIES.md) and the [first benchmark](evidence/edit-distance.md). The first unit passed; it is not a working downloader. Use `nix develop` or Cargo with rustfmt, Clippy, JDK 21 and rust-anything 6.1.0. The flake was locked and evaluated; local verification used the installed tools. Run the workspace checks in `../AGENTS.md` and `bash rust/tools/verify.sh` from repository root. The latter copies tracked sources to scratch so gate audit writes never change the mirror. Add each new reference directory to the script and CI sparse checkout before adding a port.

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

Next: implement a reusable offline queue runner with explicit resource bindings, bounded dispatch, backoff, cancellation and crash reconciliation after publication. Check Windows and macOS CI. Define timeouts and cookie scope before transport. No live traffic, personal data or automatic uploads. Review source licensing before broader use.
