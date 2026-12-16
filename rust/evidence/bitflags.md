# BinaryLogic — partial JNI coverage, native flags

Linux x86-64, JDK 21, rust-anything 6.1.0. The only source in this scratch mirror was [BinaryLogic.java](../../svn_utils/src/org/appwork/utils/BinaryLogic.java). Copyright © 2009–2015 AppWork GmbH. The [AppWork Utilities notice](../ports/bitflags/native/LICENSE) offers AGPL v3 for non-commercial use. Commercial use (including indirect income or commercial interest, broadly anything not strictly private or educational) requires a paid AppWork license. No blanket GPL relicensing.

Recorded the unmodified original before implementation with default generation and `--messages --inputs rust/ports/bitflags/inputs.jsonl`. Exact replay: 365/365 (203 main including captured output, 162 removeFromSet including high bits and negative longs). No dropped cases or accepted differences. The recorder classified one input, a null argument array, as inapplicable. Null elements are covered. The Java wrapper forwards the array as `Object...`, so the JNI adapter receives the first nullable string rather than a vector. Like the original it ignores arguments and emits `8` plus LF. Windows line endings are untested. Separate fuzz seed 16122044: 172/172.

**Known bridge limitation, outside the recording:** a direct scratch call to `BinaryLogic.main((String[]) null)` printed `8` on the original. The generated Java wrapper instead threw `NullPointerException` at `Arrays.asList` in `BitflagsNative.effects`, before Rust ran. The wrapper and recording are unchanged. This is not a drop-in replacement.

## Custom comparison, not part of the gate

The generator automatically excludes `containsAll`, `containsNone` and `containsSome` from the bridge because they are variadic. The [JNI-free crate](../ports/bitflags/native) implements all three for non-null slices, plus removal. Each flag needs only one overlapping bit, not full containment. A zero flag never overlaps. Both all and none hold for an empty slice. Four native tests passed. Compared all three results on 1,034 Java rows (10 targeted and 1,024 seeded with 16122044), recorded separately before Rust. To reproduce from the isolated mirror root:

```sh
p=rust/ports/bitflags/native
javac -d classes svn_utils/src/org/appwork/utils/BinaryLogic.java "$p/tests/Membership.java"
java -cp classes Membership > membership.txt
test "$(wc -l < membership.txt)" -eq 1034
cargo run --locked --manifest-path "$p/Cargo.toml" --example membership < membership.txt
```

## Reproduction

Use an isolated copy of `rust/ports/bitflags` and only the source linked above at its original relative path. Run from that scratch root, never against the full mirror. The original recording command is shown for provenance; replay uses the committed recording.

```sh
p=rust/ports/bitflags
rust-anything record "$p" --messages --inputs "$p/inputs.jsonl"
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 16122044
rust-anything gate "$p"
rust-anything bench "$p"
```

Only generated JNI code has unsafe sites (7 annotated sites for exported symbols, exception creation and UTF-16 handling; no formal proof).

## Verification and performance — 2026-12-16

The original source SHA-256 matched the pre-port recording. The gate passed for both generated exports. Java held-out testing is not built into this gate. No application integration or replay.

One local `rust-anything bench` run, ns/call on a busy machine. The last column includes the bridge. A dash means no separate native timing; zero is a rounded measurement.

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| `main` | 10865 | - | 104703 |
| `removeFromSet` | 61 | 0 | 570 |

Overall **9.5x slower** across JNI (geometric mean). Do not switch callers for speed.
