# Port rules

- Prefer maintained compatible Rust libraries; verify behavior, not API resemblance. Keep observable Java errors, Unicode semantics, side effects and edge cases. Investigate regressions without assuming a JNI benchmark predicts native performance.
- Profile representative workloads before optimizing. Analyze all four trees. Port dependency leaves first, then networking, resumable downloads, plugins, link collection, packages and accounts, optional MyJDownloader integration and desktop workflows. Use Tokio, local embedded Turso and a GUI-independent core. Validate iced before adopting it. Local operation must work offline without an account.
- Record generated and domain-specific cases. Compare exception messages, fuzz, gate and benchmark. Use isolated custom harnesses for unsupported constructs and distinguish those results from native gates. Re-record stale sources; never silently accept behavioral changes.
