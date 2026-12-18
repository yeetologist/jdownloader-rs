# Incremental offline responses — 2026-12-16

`jd_form::incremental::replay` streams one synthetic HTTP response from `BufRead` to `Write`. It shares the bounded header and mode selection with [buffered replay](streaming.md). `Receipt.head.body` stays empty. `encoded` counts framed payload before decompression, not chunk delimiters. `written` counts decoded bytes accepted by the writer. Trailers are separate from initial headers. The adapter does not flush or close the writer.

- `FixedReader` rejects premature EOF. `ChunkReader` requires CRLF, validates extensions and stops after the zero line. `trailers::read` consumes the final blank line and rejects framing and routing fields. Fixed and chunked successes preserve the next response. EOF framing consumes the remainder.
- `Limits.head` caps the head, individual chunk lines and the trailer section separately. `encoded` also caps chunked wire bytes including trailers. The decoded bound applies while writing. For unknown lengths, the interim ratio budget uses the encoded cap; the final ratio uses actual payload bytes. A malformed trailer, codec failure or final ratio rejection can occur **after writes**. Discard partial output on any error. Do not publish it or reuse the input. These are byte budgets, not bounds on all codec allocations or CPU.
- Gzip accepts multiple members. Raw and zlib deflate use the existing prefix heuristic and Java dictionary behavior. Brotli uses strict decoding without the buffered metadata retry. The compatibility-only fixture is explicitly tested as rejected. Streaming errors are not Java exception strings. No stacked encodings.
- `transfer::copy` retries interrupted operations and reports read/write progress on transfer failures. `Cancellable` checks before reads and retries; cancellation cannot preempt blocking I/O or invalidate already buffered bytes. `sequence::replay` bounds interim responses per request and stops on errors or upgrades. `reuse::eligible` is a conservative HTTP/1 policy, not a connection pool. The caller supplies version, completion and request-close state. The shared response parser remains Java-oriented, not a strict transport parser.

## Checks

`JD_STREAMING_CASES` supplied the concatenated output of `bash rust/tools/form-reference.sh streaming SEED` for seeds 16122037–16122041. Both paths matched all 36 recorded and 1,280 generated responses at buffer widths 1, 7 and 1,024. The generator covers identity, gzip and zlib deflate with fixed, chunked and EOF framing. Additional Rust tests compose an informational response, chunked Brotli with trailers, a fixed response and a suffix. These are custom checks, not an HTTP gate. No expected recordings changed.

The preceding PR run failed for seed 929824246. Java rejected a corrupt gzip CRC before inspecting the incomplete size field; buffered Rust read both first and reported EOF. Reproduced from the original generator, changed the validation order and added a regression case.

## Timing

Run `bash rust/tools/form-reference.sh streaming bench` and `bash rust/tools/form-reference.sh streaming wire | cargo run --release --manifest-path rust/Cargo.toml -p jd-form --example incremental`. Six rounds of 2,000 replays of the same 139-byte chunked gzip response summed 1,792,000 output bytes per round. Java ns/op: 64207, 25873, 40083, 37685, 38459, 19894 (median 38,072). Native Rust: 2935, 3099, 2927, 2908, 2904, 2910 (median 2,918.5). Java constructs the adapter and reads all bytes; Rust writes into a new vector per iteration. Offline harness only, no HTTP JNI bridge or application speed claim.
