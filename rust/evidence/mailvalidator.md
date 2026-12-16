# Validator.isEmail — constant-false compatibility stub

Linux x86-64, JDK 21, rust-anything 6.1.0. The only source in this scratch mirror was [Validator.java](../../svn_utils/src/org/appwork/utils/validators/Validator.java). Copyright © 2009–2015 AppWork GmbH. The [AppWork Utilities notice](../ports/mailvalidator/native/LICENSE) offers AGPL v3 for non-commercial use. Commercial use (including indirect income or commercial interest, broadly anything not strictly private or educational) requires a paid AppWork license. No blanket GPL relicensing.

The [JNI-free crate](../ports/mailvalidator/native) reproduces the stub; **it is not email validation**. Null, plausible addresses, quoted local parts, plus tags, Unicode domains, whitespace and malformed addresses all yield false. Recorded the unmodified original before implementation with default generation and `--messages --inputs rust/ports/mailvalidator/inputs.jsonl`. Exact replay: 221/221. No dropped cases or accepted differences. Separate fuzz seed 16122044: 141/141. Native stub test passed.

## Reproduction

Use an isolated copy of `rust/ports/mailvalidator` and only the source linked above at its original relative path. Run from that scratch root, never against the full mirror. The original recording command is shown for provenance; replay uses the committed recording.

```sh
p=rust/ports/mailvalidator
rust-anything record "$p" --messages --inputs "$p/inputs.jsonl"
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 16122044
rust-anything gate "$p"
rust-anything bench "$p"
```

Only generated JNI code has unsafe sites (6 annotated sites for exported symbols, exception creation and UTF-16 handling; no formal proof).

## Verification and performance — 2026-12-16

The original source SHA-256 matched the pre-port recording. The gate passed for the sole generated export. Java held-out testing is not built into this gate. No application integration or replay.

One local `rust-anything bench` run, ns/call on a busy machine. The last column includes the bridge. A dash means no separate native timing; zero is a rounded measurement.

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| `isEmail` | 30 | 0 | 39746 |

Overall **1347.3x slower** across JNI (geometric mean). Do not switch callers for speed.
