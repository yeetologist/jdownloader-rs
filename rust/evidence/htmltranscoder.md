# HTMLTranscoder — Linux x86-64, OpenJDK 21, 2026-12-16

The sole Java reference is [HTMLTranscoder.java](../../svn_utils/src/org/appwork/utils/encoding/HTMLTranscoder.java), author thomas, copyright © 2009–2015 AppWork GmbH. The [AppWork Utilities notice](../ports/htmltranscoder/native/LICENSE) applies: non-commercial use under GNU AGPL v3 terms; commercial use requires a paid AppWork license. AppWork includes direct or indirect income and any commercial interest, and treats uses outside strictly private or educational purposes as commercial. Contact AppWork if uncertain. This is not a blanket GPL relicense.

`jd-htmltranscoder` is a dependency-free Rust path library in `rust/ports/htmltranscoder/native`. `Encoding::Full` emits padded decimal entities for ASCII punctuation not covered by named escapes, plus tab. `Encoding::Simple` retains the Java iterator's extra advance on CRLF: a trailing CRLF produces `<br>` followed by U+FFFF. Normally U+FFFF ends processing; when consumed by that extra advance it is copied instead. The native API takes valid Unicode, including supplementary characters; isolated UTF-16 surrogates are not supported. The JNI adapter handles null text and the demo's stdout. The generated Java varargs bridge spreads `String[]`; the demo ignores its arguments, so the adapter accepts the dispatched JSON value without assuming an array.

## Verification

In a fresh directory copy only the Java reference at the same relative path and the port at `rust/ports/htmltranscoder`. Do not gate against the full mirror. With rust-anything 6.1.0, the original was recorded **before implementation** using `record rust/ports/htmltranscoder --messages --inputs rust/ports/htmltranscoder/inputs.jsonl` with default generation. `recorded-from.json` includes the SHA-256 and invocation. Of 662 inputs, 661 recorded (229 per encoder, 203 demo calls). The recorder classified the null `String[]` input as inapplicable; null array elements were recorded. Zero dropped. Both null-text exception classes and messages were compared.

`build`, exact `diff` (661/661) and `gate` passed for `encode`, `encodeSimple` and `main` with no accepted differences. Java has no built-in held-out gate check; separate `fuzz --seed 16122044` matched 446/446 fresh cases. Six unsafe sites are isolated in generated JNI with safety annotations, not formally proven. The bridge gate counts no local tests; `cargo test --workspace --locked` from the port also runs four native tests. Formatting and strict all-target Clippy passed. This is a unit comparison, not an application replay or switch.

## Benchmark

`rust-anything bench rust/ports/htmltranscoder`, ns/call, same recording. The machine was busy (load 50.45 on 16 cores); these timings are noisy. The bridge-inclusive geometric mean was **20.6× slower** than Java. The crossing dominated both encoder timings. `main` takes mutable stdout and was not timed separately.

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| encode | 1453 | 164 | 43381 |
| encodeSimple | 479 | 108 | 27615 |
| main | 7255 | — | 36870 |
