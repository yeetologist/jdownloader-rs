# Offline response framing and decoding — 2026-12-16

Ten simultaneous Freehand sessions, Claude Opus 5.5 medium, isolated at `77a8a7be`. Original sources unchanged. Synthetic Java 21 comparisons, **not** HTTP gates.

| Session | Suite | Fixed rows |
| --- | --- | ---: |
| f7f984 | chunked | 245 |
| 5332e3 | fixedbody | 640 |
| aa0f58 | bodymode | 336 |
| 032c21 | gzip | 430 |
| cc77b5 | deflate | 443 |
| 57d085 | brotlidecode | 365 |
| Coordinator | streaming | 36 |

Rust policy tests: `4ec72e` limits, `0a156c` cookiecache, `349a67` replaybody, `82b088` streamhead. The coordinator integrated the replay path and finished Brotli compatibility after the worker stopped on a metadata difference.

`bash rust/tools/form-reference.sh SUITE` reproduced all 2,495 rows byte-for-byte. Decimal seeds 16122032–16122035 plus 16122036 in `FORM_SEED=16122036 bash rust/tools/verify.sh` passed: 256 rows per suite per seed, 8,960 generated. Replay a file with `JD_STREAMING_CASES=/path/to/file cargo test -p jd-form --test streaming` from `rust/` (substitute uppercase suite and test name). Integrated cases use identity, gzip and zlib deflate over fixed, chunked and EOF framing with 1, 7 and 1024 byte reader buffers. Brotli is separately compared and tested through replay.

The workspace passed fmt, strict Clippy and 188 tests. EditDistance: 740 recorded and 559 separate fresh cases (293266746), gate passed. The Java gate itself skips held-out cases.

## Behavior and boundaries

- `streaming::replay` accepts one synthetic message. The bounded head reader stops at the blank line. Fixed reads reject short bodies and leave suffixes unread. EOF and chunked modes collect through EOF; the encoded cap includes chunk framing. No connection reuse, pipelining, streaming to disk or live transport. Decoded and ratio limits constrain returned bytes, not total allocator or codec memory. Raw headers still describe the wire representation.
- `bodymode` reflects Java (length before 204, no special 304). The mode harness includes a nonempty header and observes selection, not decoded chunk bytes. Replay suppresses HEAD, 1xx, 204 and 304 bodies and rejects conflicting or repeated framing. The separate chunk decoder follows Java's permissive parsing, rejects incomplete EOF and excessive output, and does not interpret trailers. This is not a strict HTTP parser.
- `flate2` with `zlib-rs` matched Java corrupt-stream behavior better than the default backend. Gzip tests compare complete inflater diagnostics, including the symbol-count failure observed with seed 16122033. Deflate dictionary requests can return empty output as in Java. No transfer counters or stacked encodings.
- `brotli-decompressor` uses its strict state. Java reads an extra non-final flag after a nonempty metadata length. For the observed byte-aligned, one-length-byte form, the adapter retries once on the specific metadata padding error with that flag cleared in a private copy. The original bytes and expected output are unchanged. This is partial compatibility, not a general bitstream rewrite. Malformed Brotli comparisons check rejection, not exception text.
- Cookie cache and redirect body planning remain separate offline policies. No persistent store, destination authorization or sending. Same-origin POST replay only; method changes discard the body.

## Timing

From the root, run `bash rust/tools/form-reference.sh streaming bench` and `bash rust/tools/form-reference.sh streaming wire | cargo run --release --manifest-path rust/Cargo.toml -p jd-form --example streaming`. Same 139-byte chunked gzip message, six rounds of 2,000. Each round summed 1,792,000 decoded bytes. Java ns/op: 75987, 29245, 41877, 44857, 40060, 20104. Native Rust: 2844, 3100, 2925, 2648, 2872, 2872. Medians 40,968.5 and 2,872. Includes adapter construction in Java and in-memory replay in Rust; no HTTP JNI bridge, network, or application speed claim.
