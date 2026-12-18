# JDownloader Rust migration — agent guide

## Boundary and resume

- Goal: a standalone Rust JDownloader, not a JVM launcher. All four `svn_*` trees are read-only behavioral references. Keep the migration under `rust/` and preserve license and attribution notices. Check each source's terms, not just the application's GPL.
- Start with `git status`, `rust/HANDOFF.md`, `rust/PORT_MAP.md`, `docs/adr/`, the relevant source and `rust-anything rules .`. Continue independent units if blocked; do not reopen accepted decisions without new evidence.
- Use `rust-migration`, not `main`. `upstream` is the original mirror. Use `gh-yeet` for GitHub operations on `yeetologist/jdownloader-rs` only. Commit each completed step separately with Conventional Commits, push verified checkpoints and maintain a draft PR against the project's own main. Never force push or merge automatically.

## Choosing migration work

**Every migration task must either fix an observable defect, enable a required feature, improve measured performance, or satisfy a necessary architectural dependency. Otherwise, defer it.**

- Before starting or delegating, name the affected workflow or dependency and how to verify success. Apply the Java-first rule below to the work selected.
- Do not chase analyzer counts, port unrelated utilities or obsolete behavior, recreate JVM architecture, duplicate compatible crates, or expand beyond GoFile and Bunkr without an approved need. Media sites, playlists, HLS/DASH manifests, stream muxing, transcoding and media verification are approved to use external `yt-dlp`, `ffmpeg` and `ffprobe` processes via `rust/crates/jd-media` (see `docs/adr/0004-media-yt-dlp-ffmpeg.md`) without domain-by-domain Java extractor ports or reimplementing codecs; preserve native GoFile, Bunkr and direct HTTP paths and existing Turso queue, scheduler and publication infrastructure. Prefer application tests over repeated helper benchmarks and concise evidence over documentation that substitutes for fixes.
- Prioritize download correctness, interruption recovery and queue controls during active transfers. Then compare Java, Rust and a browser under matched conditions, validate complete GoFile folders and Bunkr albums, and address daily desktop, LinkGrabber and archive workflows. Check sustained resource use, large queues and target-platform packaging before release. Live tests still require approval.

For the [Java-first audit](rust/evidence/java-first-audit.md), use this order unless new evidence changes the impact:

1. **Essential:** G1, G2, D1, D2, G5, B1, B2, Q1, Q2, Q3. Start with safety and file integrity.
2. **High value:** G3, G4, B3, T1, T2, T6. Measure response reuse and chunk allocation before changing performance defaults.
3. **Defer until needed:** G6, B4, T3, Q4, Q6, Q7. Keep deferred items open, not counted as fixes.
4. **Preserve by default:** T4 transactional staging, T5 redirect protections, Q5 per-job pause and Q8 safe extraction defaults and limits. Document intentional differences. Profile staging before changing it; add global pause separately if required. Never trade safety for parity or speed.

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
