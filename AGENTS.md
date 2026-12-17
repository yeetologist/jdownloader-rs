# JDownloader Rust migration — agent guide

## Boundary and resume

- Goal: a standalone Rust JDownloader, not a JVM launcher. All four `svn_*` trees are read-only behavioral references. Keep the migration under `rust/` and preserve license and attribution notices. Check each source's terms, not just the application's GPL.
- Start with `git status`, `rust/HANDOFF.md`, `rust/PORT_MAP.md`, `docs/adr/`, the relevant source and `rust-anything rules .`. Continue independent units if blocked; do not reopen accepted decisions without new evidence.
- Use `rust-migration`, not `main`. `upstream` is the original mirror. Use `gh-yeet` for GitHub operations on `yeetologist/jdownloader-rs` only. Commit each completed step separately with Conventional Commits, push verified checkpoints and maintain a draft PR against the project's own main. Never force push or merge automatically.

## Java-first migration

**Read Java → reproduce its behavior in Rust → verify against Java → optimize only when measurements justify it.**

- Apply this order to every port and every delegated task. Give each agent this guide and the relevant Java entry points. Trace callers, shared helpers, defaults and overrides through to the observable result. Record the reference behavior before implementation.
- Cite Java and Rust paths and symbols, the matched inputs and results, and the remaining differences in the port map or linked evidence. Test the path the application actually uses. Rust-only tests, synthetic benchmarks and successful compilation are not Java parity. If blocked, say what is unverified.
- Reuse the established behavior, not necessarily Java's class structure. For a deliberate difference, record the reason, user decision or constraint, impact and regression check. Ask before changing user-visible semantics without an accepted decision. Do not silently substitute a new policy, weaken safety checks or treat a library default as the specification.
- Before optimizing, capture a comparable baseline. Report the workload, settings, correctness checks and before/after measurements, including regressions. Keep experiments separate from defaults until justified.

## Engineering

- Smallest complete diff. Reuse modules and compatible maintained crates before adding code. Prefer pure Rust. No speculative abstractions. Report what was skipped and outstanding risks briefly.
- No handwritten code comments except required rust-anything markers, shebangs and legally required notices. Keep rationale in docs. Leave generated files to the generator.
- Inherit workspace lints; never loosen them. Forbid unsafe, production unwrap/expect/panic, todo and unimplemented. Isolate generated JNI under `rust/ports/`; audit it separately. Keep functions under 100 lines, use typed module errors except at foreign boundaries, avoid Java getter and Manager/Service/Helper naming outside compatibility APIs.
- Isolate runs in fresh temporary directories, including app data and ports. Never use personal JDownloader state. Use synthetic offline inputs, sanitize recordings, never commit credentials, real traffic, local databases, caches or builds. Live tests need approval.

## Evidence and handoff

Before every applicable commit run from `rust/`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Include raw final Clippy and test result lines in reports. Run matching port checks separately. Record originals before porting; never edit expected cases, loosen checks or waive, attest or bind obligations. Only the user may authorize exceptions. Gate every supported port and require full app replay where available. Label custom checks separately. A passing unit does not imply integration. Report bridge-inclusive performance even if slower. Update the map and handoff at checkpoints.
