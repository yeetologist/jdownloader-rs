# Offline transfer engine

`jd-download` is native Rust policy, not a Java port. The new checks are synthetic and require no download server. Run from `rust/`:

```sh
cargo test --locked -p jd-download --test engine
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Transfer contract

[Transfer::run](../crates/jd-download/src/engine.rs) takes an existing checkpoint, an exclusively held readable/writable partial file, an explicit tail policy, a trusted reservation, cancellation and an injected range responder. The caller binds a unique job to the approved resource, validator, total, digest and file; a matching total is not proof of identity. Do not reuse the ID or let other writers modify the file or job. Only approve stable, trusted directories. Reservations coordinate this process, not arbitrary external writers.

[Plan::run](../crates/jd-download/src/resume.rs) reconciles local length, requests sequential identity ranges, checks validator continuity and exact delivery, and syncs before advancing the Turso generation. Short files fail; excess bytes require explicit discard. A failed database advance can leave synchronized but unrecorded bytes. The final SHA-256 covers the entire file, including an existing prefix. A complete checkpoint is verified again without fetching.

The engine copies into a same-directory stage and checks length and SHA-256 again. This costs an extra read, write and temporary copy but retains the caller's partial file on collision. Publication never intentionally overwrites a destination. The returned `Published` separates success from checkpoint cleanup: a delete error must not trigger a second download. The caller remains responsible for the partial file. Queue, checkpoint and publication do not form a single crash-atomic transaction. Cancellation is cooperative; blocking file operations and callbacks are not preempted.

## Evidence and limits

[Engine tests](../crates/jd-download/tests/engine.rs) cover a priority queue claim and scheduler lease, injected timeout, virtual backoff, durable prefix and resumed GET, lifecycle transitions, event replay and completion. Additional cases reject changed validators, preserve an existing destination, reopen a complete checkpoint for a numbered publication without fetching, and inject a database delete failure after success. The test driver coordinates these policies; there is no autonomous queue runner. Queue recovery requires quiescent workers. The queue and checkpoint databases are separate local Turso files with no paths, URLs or credentials in their job records.

Bandwidth grants and out-of-order assembly are separately tested alternatives, not automatic stages of the sequential loop. Fairness is by eligible turn, not byte weight. Advance the limiter clock explicitly and withdraw abandoned requests. Assembly requires a known total and segment size and does not persist segment metadata. The scripted source is synthetic, not HTTP transport.

Linux: 464 workspace tests passed (105 more than the previous checkpoint), formatting and strict Clippy passed. The unchanged Java comparisons ran separately with `FORM_SEED=16122043`; EditDistance passed 740 recorded and 554 fresh cases (650014814) and the rust-anything gate. No new gated unit. Earlier CI exposed Apple filename encoding and Windows path length assumptions in filesystem tests. The Windows fixture still exercises a 252-byte leaf using 84 Unicode characters. Remote checks are separate from these local results.
