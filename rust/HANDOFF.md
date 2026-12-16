# Checkpoint — 2026-12-16

On `rust-migration` in `yeetologist/jdownloader-rs`, `origin` is the independent private project, `upstream` is the SVN mirror. The inherited scheduled mirror workflow is disabled on the new remote, not edited. Do not run its force-push job. Compare and review upstream changes explicitly.

Read [PORT_MAP](PORT_MAP.md), [rules](RULES.md), [dependency candidates](DEPENDENCIES.md) and the [first benchmark](evidence/edit-distance.md). The first unit passed; it is not a working downloader. Use `nix develop` or Cargo with rustfmt, Clippy, JDK 21 and rust-anything 6.1.0. The flake was locked and evaluated; local verification used the installed tools. Run the workspace checks in `../AGENTS.md` and `bash rust/tools/verify.sh` from repository root. The latter copies tracked sources to scratch so gate audit writes never change the mirror. Add each new reference directory to the script and CI sparse checkout before adding a port.

The [ordered form caller](evidence/forms.md) now uses `jd-distance` directly. The optimized build matched 256 fixed and 256 additional scenarios (seed 1294725308), 740 recorded distance cases and 553 fresh ones (seed 597310638); the distance gate passed again. The original JNI benchmark predates the ASCII optimization. Form remains partially verified by a custom harness, not gated.

[Field parser evidence](evidence/parser.md): both Java parsing paths now replay key, value and disabled state. The full verification chain passed for 470 recorded and 256 fresh HTML fragments, 512 ordered-form scenarios, 740 recorded and 551 fresh distance cases. The distance gate passed. No Form gate or app integration yet.

[Metadata and preferred submit](evidence/selection.md): the combined checkpoint passed 550 metadata scenarios through both paths, 525 typed submit scenarios, and 512 HTML-to-selection cases (FORM_SEED=1720123088). Existing form and parser replays passed, as did 740 recorded and 553 fresh distance cases and the distance gate. No Form gate or network submission.

Next: compare `Form.getFormData` against original Java using the detailed parser and submit selection together. Record ordered duplicates, null keys versus null values, non-preferred submits, disabled controls, image coordinates and synthetic file metadata without user files or network requests. Keep selection indices stable or explicitly remap after structural changes. Review upstream changes before replacing recordings.
