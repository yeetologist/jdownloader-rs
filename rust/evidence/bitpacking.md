# LongUtils bit packing — Linux x86-64, JDK 21, 2026-12-16

The only reference is `svn_utils/src/org/appwork/utils/LongUtils.java` (Daniel Wilhelm, copyright 2009–2026 AppWork GmbH). Its [AppWork Utilities license](../ports/bitpacking/native/LICENSE) permits noncommercial use under AGPL v3. AppWork treats use outside strictly private or educational purposes, including indirect income or commercial interest, as commercial and requires a paid license. Contact e-mail@appwork.org if unsure. This port is not relicensed under the application's GPL.

`jd-bitpacking` is a dependency-free safe Rust library in the bridge's own Cargo workspace. Test independently with `cargo test --locked --manifest-path rust/ports/bitpacking/native/Cargo.toml`. The bridge is verification infrastructure, not an application integration. Only generated code contains unsafe operations: five JNI exports with `no_mangle` and five unsafe blocks for exception construction and UTF-16 handling, each annotated by the generator. No formal safety proof.

## Scope and reproduction

Copy only the above file unchanged into a scratch directory at the same relative path, and copy `rust/ports/bitpacking` there without caches or builds. Run from the scratch root. The record command is shown for provenance; replay uses the committed recording. The original was recorded before Rust implementation. The committed manifest points to `../../../svn_utils/src/org/appwork/utils` relative to the port. Do not gate against the full mirror.

```sh
p=rust/ports/bitpacking
rust-anything record "$p" --messages --inputs "$p/inputs.jsonl"
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 16122026
rust-anything gate "$p"
rust-anything bench "$p"
```

rust-anything 6.1.0 emitted 11 exports. Exact replay matched 1,186/1,186, including 455 exceptions with messages, zero dropped cases and no accepted differences. The tool classified 332 of 1,518 candidates as inapplicable. It recorded 460 of 461 domain inputs, including signed boundaries, all byte and short positions, invalid indices, length errors, infinities, subnormal floats, NaN and negative zero. It excluded `packBytes(null)`; a separate Java call through the generated JNI entry matched the original's `java.lang.IllegalArgumentException: Array muss genau 8 Bytes lang sein.`

The generator excludes overloaded `pack`, `packShorts`, `packChars` and UTF-16 `unpackChars`, `getChar`, `setChar`. These are **native-only**, not gated. Before porting, a scratch Java check unpacked each of the eight 64-bit patterns in `native/tests/packing.rs::java_overload_round_trips` and repacked via both integer and float pairs, and both scalar and array variants for shorts and chars. Every result equaled the input. The native test checks these vectors with fixed four-element arrays for scalar groups and checked slices for variable lengths. Additional tests check NaN payloads by raw bits (not observable in JSON), isolated surrogate units, neighboring bits, and typed errors. Java null short and char arrays have no native slice equivalent.

## Verification and performance — 2026-12-16

The original source SHA-256 matched the pre-port recording. The gate passed for all 11 generated exports. Java held-out testing is not built into this gate. Separate fuzz seed 16122026 matched 258/258 fresh cases. Five native tests passed. No application integration or replay.

One local `rust-anything bench` run, ns/call on a busy machine. The last column includes the bridge. A dash means no separate native timing; zero is a rounded measurement.

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| `getHighInt` | 91 | 1 | 58 |
| `getLowInt` | 85 | 2 | 60 |
| `getHighFloat` | 56 | 2 | 83 |
| `getLowFloat` | 83 | 0 | 81 |
| `packBytes` | 7429 | 138 | 38847 |
| `unpackBytes` | 78 | 10 | 14551 |
| `getByte` | 3664 | 75 | 22605 |
| `setByte` | 3809 | 49 | 17986 |
| `unpackShorts` | 21 | 12 | 14255 |
| `getShort` | 3637 | 99 | 19337 |
| `setShort` | 3720 | 88 | 19252 |

Overall **6.0x slower** across JNI (geometric mean). Do not switch callers for speed.
