# Offline HTTP response replay — 2026-12-16

Ten simultaneous Freehand sessions (Claude Opus 5.5, medium), isolated worktrees at `f263ba13`. Synthetic inputs only. Java 21 adapters invoke the original `HTTPConnectionImpl`, `HTTPConnectionUtils`, `Browser` or `Cookies` in memory. These are custom comparisons, **not** rust-anything gates. `svn_utils/.../net/httpconnection` adds one partially checked package, not another completed unit.

| Session | Scope | Recorded | Per fresh seed |
| --- | --- | ---: | ---: |
| 4a2f1b | Header blocks, duplicates and lookups | 256 | 256 |
| 9219f0 | Status checks and allowed code merging | 883 | 256 |
| c853fe | Content-Type and charset | 299 | 256 |
| 71fe04 | Content length and complete range size | 1,568 | 256 |
| 8762c4 | Disposition filename | 307 | 256 |
| 2224b2 | Cookie Max-Age and Expires | 298 | 256 |
| d2e176 | Ordered server cookie mutations | 278 | 256 |
| 31a74c | Redirect chain limit and cycles | Rust policy | — |
| dcc2b0 | Redirect header filtering | Rust policy | — |
| f0b03b | Raw response bytes, status, headers and body | 197 | 256 |
| Coordinator | Combined exchanges | 12 | 256 |
| Total | Nine Java suites | 4,098 | 2,304 |

## What the comparisons mean

- Byte-for-byte regeneration concerns the Java JSONL. Replay compares the fields captured in each suite, not all Java behavior. Status merging checks Java integer HashSet iteration order, including collision cases. Null array exceptions are fixture checks, not a nullable Rust setter. Length and response numeric errors check exception classes, not all messages. The charset replay exercises the fallible API. Filename extraction is not filesystem sanitization.
- `exchange` checks response data against Java, then independently exercises the Rust jar, redirect chain and forwarding policy on applicable rows. The chain tracks canonical URL plus method and limits redirects to 21 as in `Browser`. Early cycle rejection and rejecting non-HTTP absolute locations before Java-compatible resolution are Rust policy. Header filtering is separate: no sending cookies, no HTTPS downgrade, limited cross-origin allowlist. None of this authorizes a network destination or a body replay.
- `httpdate` handles standard comma-form GMT dates, not every Java format or server clock skew. Max-Age is measured against creation time and tested with an injected clock. Jar operations cover synthetic server cookies only, with no automatic expiry eviction, send policy or persistence.
- In-memory compatibility parsing only. No streaming, chunk decoding, compression, HEAD semantics, transport, filesystem writes by the Rust adapter or app integration. Do not treat the parser as an HTTP framing validator or an input size limiter.
- The disposition worker recorded Java before timing out; the coordinator implemented the port. Coverage includes quoted, plain and extended parameters, percent escapes, UTF-8, ASCII and Latin-1. No RFC 2047 encoded words, continuation parameters or general Java charset coverage. ICY coverage is limited; an absent response message compares as the empty string.

## Verification and timings

`FORM_SEED=16122028 bash rust/tools/verify.sh` regenerated and compared all nine fixed fixtures, ran fresh replays and included all previous suites. Three additional seeds (16122029–16122031) ran separately through each new test with `JD_<UPPERCASE_SUITE>_CASES` pointing to `bash rust/tools/form-reference.sh <suite> <seed>` output. Total 4,098 recorded plus 9,216 generated rows (13,314, not necessarily unique). Workspace: 128 tests, formatting and strict Clippy passed.

`bash rust/tools/form-reference.sh exchange bench` and `cargo run --manifest-path rust/Cargo.toml --release -p jd-form --example response` use the same short HTTP 200 message. Six rounds of 2,000 parses; median of the last five: Java 13,670 ns, native Rust 1,923 ns per response. Checksum 434,000 each round (status, duplicate count, charset length, content length and body size). Java allocates an adapter and URL per iteration; Rust parses a byte slice. Cold Java rounds varied substantially. No HTTP JNI bridge or network transfer; not an application speedup. Existing POST planning benchmark: Java 84,171 ns, Rust 9,472 ns, checksum 98,000. See [distance](edit-distance.md) for the existing bridge-inclusive measurements.

EditDistance: 740/740 recorded, 560/560 separate fresh cases (seed 452021836), gate passed. Built-in held-out checks are skipped for Java.
