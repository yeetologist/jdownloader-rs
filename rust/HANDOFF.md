# Checkpoint — 2026-12-16

On `rust-migration` in `yeetologist/jdownloader-rs`, `origin` is the independent private project, `upstream` is the SVN mirror. The inherited scheduled mirror workflow is disabled on the new remote, not edited. Do not run its force-push job. Compare and review upstream changes explicitly.

Read [PORT_MAP](PORT_MAP.md), [rules](RULES.md), [dependency candidates](DEPENDENCIES.md) and the [first benchmark](evidence/edit-distance.md). The first unit passed; it is not a working downloader. Use `nix develop` or Cargo with rustfmt, Clippy, JDK 21 and rust-anything 6.1.0. The flake was locked and evaluated; local verification used the installed tools. Run the workspace checks in `../AGENTS.md` and `bash rust/tools/verify.sh` from repository root. The latter copies tracked sources to scratch so gate audit writes never change the mirror. Add each new reference directory to the script and CI sparse checkout before adding a port.

The [ordered form caller](evidence/forms.md) now uses `jd-distance` directly. The optimized build matched 256 fixed and 256 additional scenarios (seed 1294725308), 740 recorded distance cases and 553 fresh ones (seed 597310638); the distance gate passed again. The original JNI benchmark predates the ASCII optimization. Form remains partially verified by a custom harness, not gated.

[Field parser evidence](evidence/parser.md): both Java parsing paths now replay key, value and disabled state. The full verification chain passed for 470 recorded and 256 fresh HTML fragments, 512 ordered-form scenarios, 740 recorded and 551 fresh distance cases. The distance gate passed. No Form gate or app integration yet.

Next: extend the Java reference runner to record `InputField.getElementType`, `isSubmitType`, property lookups, checkbox state and select option metadata. Preserve the existing snapshots and test `Form.getPreferredSubmit` against that richer model before attempting submission. Review upstream changes before replacing any recordings.
