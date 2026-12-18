# Offline range and resume comparison

Run `bash rust/tools/rangeflow.sh` from the repository root with JDK 21 and the locked Cargo dependencies cached. The script compiles the originals in a fresh directory, compares the new recording byte-for-byte with [66 fixed rows](../fixtures/rangeflow.jsonl), then runs the [Rust replay](../crates/jd-download/tests/rangeflow.rs) offline. It never updates the fixture. In addition to the browser and AppWork sources and libraries, sparse checkouts need `svn_trunk/src/jd/plugins/download/raf/{ChunkRange,HTTPChunk}.java`. AppWork reference sources retain their own license terms; no Java runtime dependency was added.

## What ran

[RangeflowCases](../tools/RangeflowCases.java) supplies headers and an in-memory entity stream to the original `URLConnectionAdapterDirectImpl`. The script supplies a fixed verified size of eight, a non-cancelled downloader with a counting sink and compile-time collaborators for unused paths. It calls the original [HTTPChunk.run](../../svn_trunk/src/jd/plugins/download/raf/HTTPChunk.java) synchronously with a **reused** connection. The adapter, `ChunkRange`, reuse branch of `openConnection`, bounded read loop, `getExpectedLength`, error and valid-loaded flags are original Java code. The driver is loaded reflectively so the existing browser-only wildcard build doesn't need the trunk classes.

Each JSON line is an array of eight simple ASCII strings: case, status, Content-Range, Content-Length, header variant, body, Java adapter triple (or `none`), and `request:error:loaded:valid`. Empty header strings mean absent; semicolons separate repeated values. The default ETag is `"v1"`. Bodies are supplied directly, not parsed from wire framing. The 33 scenarios run with both `bytes=4-7` and `bytes=4-`.

Rust checks both request forms, the Java range triple against `jd_form::length::range` with separate adapter fallback assertions, the validator and `contentrange::Request` decisions, and delivered lengths for appendable ranges. Only the 33 closed requests also run `resume::Plan::run`: a known total produces closed segments. Each starts with synced `abcd`, a Turso checkpoint at four and the trusted SHA-256 of `abcdefgh`. The replay checks the outgoing Range and If-Range, the specific failure or verified result, final bytes and stored checkpoint.

## Results and intentional differences

| Closed requests | Count | Observation |
| --- | ---: | --- |
| Java valid, Rust verified | 2 | Exact 206, with either Content-Length or a chunked response header |
| Java not valid, Rust stopped | 10 | Ignored range, both 416 cases, absent or insufficient metadata, wrong start or total, unsatisfied 206, premature EOF or empty body |
| Java valid, Rust stopped | 21 | Stricter checks below; no Rust policy changes |

All 31 failed closed requests preserved the four original bytes and checkpoint generation. Java marked 23 chunks valid in each request form. **Chunk validity is not file verification.** These measurements do not say that a full Java download would accept those files.

- The adapter infers missing 206 ranges from a matching length: `4:7:-1` for closed, `4:7:8` for open. Rust requires an explicit range and known matching total for this checkpoint. It rejects missing endpoints, braces, wrong units, reversed or out-of-bounds intervals and a short segment. Java marked the three-byte short range valid, but not a three-byte body for the full range.
- The reuse branch can read matching range metadata even on 200, 412 or 503. Rust restarts on 200, 412 and 416, rejects 503 and requires matching validator evidence on 206. A 416 is not integrity evidence: the lower-level range check reports still satisfiable for `*/8` and a changed total for `*/4`.
- Rust rejects repeated range or length fields, conflicting lengths, ambiguous framing, gzip and multipart. Java's reused chunk sees the first field and an already supplied stream. The harness does not exercise connection establishment, upstream status checks, decoding or the fresh-connection `validateConnection` path.
- With a surplus byte Java counts four bytes for closed and five for open. Rust's bounded copy rejects surplus; the final digest also catches a same-size substitution. The Java sink neither persists nor hashes bytes.

This is a custom comparison, not a rust-anything gate, transport test, application replay or publication test. No sockets, personal state or original source edits are required.
