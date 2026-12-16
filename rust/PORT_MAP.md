# JDownloader migration checkpoint

Baseline: `224b8d9d`, rust-anything 6.1.0. **1 of 636 source units gated, 5 additional packages partially checked, 0 integrated into a runnable app.** The desktop app is not ported. No app replay, shadow, switch or lift has taken place.

| Source | Native library | Verification | Status |
| --- | --- | --- | --- |
| [EditDistance](../svn_browser/src/jd/utils/EditDistance.java) | [jd-distance](crates/jd-distance) | [JNI](ports/edit-distance), [audit](evidence/edit-distance-audit.jsonl) | 3/3 methods gated, not enabled |
| [Form and InputField](../svn_browser/src/jd/parser/html/) | [jd-form](crates/jd-form) using jd-distance | [Custom Java comparison](evidence/forms.md) | Ordered operations, [partial HTML parsing](evidence/parser.md), [metadata and preferred submit](evidence/selection.md) and [ordered form data](evidence/parts.md), [document forms and HTTP(S) actions](evidence/document.md); no Form gate |
| [Browser and RequestHeader](../svn_browser/src/jd/http/) and [requests](../svn_browser/src/jd/http/requests/) | [jd-form](crates/jd-form/src/plan.rs) | [Custom Java comparison](evidence/requests.md) | Partial plans, [offline checks, file bytes, cookies and redirects](evidence/offline-http.md); neither HTTP package gated |
| [HTTPConnectionImpl and HTTPConnectionUtils](../svn_utils/src/org/appwork/utils/net/httpconnection/) | [jd-form](crates/jd-form/src/response.rs) | [Offline response replay](evidence/responses.md) | Partial metadata and response processing, plus Browser redirect policy and server cookie operations; no transport or HTTP gate |
| [ChunkedInputStream and LimitedInputStream](../svn_utils/src/org/appwork/utils/net/) and HTTP codecs | [jd-form](crates/jd-form/src/streaming.rs) | [Offline framing and decoding](evidence/streaming.md) | Bounded buffered replay and [incremental reader-to-writer replay](evidence/incremental.md), partial Java comparisons and Rust policies; no HTTP gate |
| New offline download policies | [jd-download](crates/jd-download) | [Rust integration tests](evidence/download.md) | [Offline resume and publication](evidence/engine.md), Turso queue and checkpoints; no live transport or Java gate |

`units.jsonl` is the source inventory, not completion evidence. Analyzer results: 7,202 sources (1,046,970 LOC), 204 ready and 432 caution units; 223 tests and one build-path file outside source units are listed in `outside-analysis.txt`. One parse error in `svn_trunk/src/org/jdownloader/crosssystem/macos/` makes that unit partial. The server classification and zero UI files are not reliable for Swing. Hoster/decrypter directories contain 1,436/865 Java files; none verified.

The analyzer reported zero internal dependency edges. `tools/inventory.py` estimates package dependencies from explicit imports (8,601 candidate edges). It overcounts split packages, misses reflection, qualified uses and same-package references; review before choosing a migration order. `status` is analyzer readiness, not a pass. Regenerate from the repository root:

```sh
plan=$(mktemp)
rust-anything analyze . --lang java --whole-app --include 'svn_*/**' --json -o "$plan"
python3 rust/tools/inventory.py "$plan"
rm "$plan"
```

The Java harness compiles every source under the bridge root. Use the original leaf directory as the root for standalone files, a relative manifest root, and `rust-anything map rust/ports/edit-distance --crates rust/ports --check`. Repository-wide `map --write` misses these nested source roots and would overwrite this summary. Gate writes a local audit under the source root; archive new evidence outside the mirror, never commit inside `svn_*`.
