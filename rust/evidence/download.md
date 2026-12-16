# Offline file output and resume policies

`jd-download` is original Rust policy, not a translated Java unit or a new rust-anything gate. Ten concurrent GPT-6.3 Astra medium sessions each completed two steps in an isolated worktree. The coordinator combined exports, separated publication failure details from ownership of the retry file, and exercised both paths below. All tests use synthetic inputs and temporary directories. No transport, personal data or app replay.

## Complete response

`atomic::download` requires an already authorized trusted directory, portable destination leaf, expected decoded byte count and trusted SHA-256. A cancellable buffered GET replay writes through a bounded cancellable hash writer into a same-directory stage. Only a completed HTTP 200 with successful decoding, framing, trailer validation, digest and length checks, file sync and a final cancellation check reaches no-clobber publication. A failure can consume input. It does not make that input reusable. Staging cleanup on drop is best-effort. Cancellation cannot interrupt a blocking system call or reverse publication after the final check.

`tests/atomic.rs` checks fragmented chunked input at widths 1, 7 and 1024, suffix preservation, collision, truncation, wrong length and digest, bad trailers, non-200 responses and cancellation before input and at EOF. `publish` also supports bounded numbered retries and returns a retryable tempfile directly on error. No directory sync or universal crash-atomicity claim: `tempfile::persist_noclobber` may use a hard-link fallback and cleanup may leave another link. Callers must control the directory and exclusively own open partial files.

## Restart simulation

`tests/restart.rs` syncs one byte before advancing a local Turso checkpoint, then syncs another without recording it. On reopen the file is ahead. Only explicit confirmation discards the excess; a short file is never extended. The test plans a range, attaches If-Range and identity encoding, checks a synthetic 206 against both validators and byte bounds, accounts for new writes, verifies the entire file and deletes the checkpoint. This is an integration test, not an automatic resume loop. A 416 alone never proves integrity. The caller must bind the validator, digest, destination and job to the same resource; the test keeps validator evidence separately in memory.

Turso 0.9.0-pre.10 uses local storage, default features disabled, pure-Rust crypto enabled, and no cloud sync. Schema v1 stores numeric job IDs, immutable totals, durable prefixes and generations, not URLs, validators or paths. Sizes are limited to signed 64-bit values. Unknown versions are rejected. Tests cover competing updates, stale generations after job reuse, failed transactions, invalid schemas and real reopen. These checks are not power-loss tests. Database and file commits are distinct; always sync bytes first and reconcile before resuming. Do not treat the database as encrypted secret storage.

## Reproduction

From `rust/`, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. For the existing Java regression suites, run `FORM_SEED=16122042 bash rust/tools/verify.sh` from the root with the reference JDK and rust-anything installed. The latter passed during this batch on the existing Java adapters. EditDistance matched 740 recorded and 563 separately fuzzed cases (seed 515365259); Java held-out checks remain skipped by the tool. No timing or JNI speedup claim.

Linux workspace result: 359 tests passed, including 124 additional tests. Formatting and strict Clippy passed.
