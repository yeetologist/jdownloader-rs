# HTMLEncoding — Linux x86-64, OpenJDK 21, rust-anything 6.1.0

Only reference file needed: `svn_utils/src/org/appwork/utils/encoding/HTMLEncoding.java`. Its unchanged SHA-256 is in [recorded-from.json](../ports/htmlescape/recorded-from.json). The scratch mirror contained no other Java under the manifest root. The original was recorded before implementing Rust.

**License:** Copyright (c) 2009–2026 AppWork GmbH. [Original AppWork Utilities terms](../ports/htmlescape/native/LICENSE) preserved with the port, including the entity table derived from the 253 Java entries. Non-commercial use under GNU AGPL v3 terms; AppWork requires a paid license for commercial use, including indirect income or commercial interest, and considers use outside strictly private or educational purposes commercial. Contact `e-mail@appwork.org` if uncertain. No GPL relicensing or permission for broader distribution inferred.

## Bridge scope

`escapeTitle` and `escapeAttribute` are the only generated exports. Exact comparison with messages enabled matched 476/476 (238 each; no exceptions, drops or accepted differences). The 30 additional inputs cover null, HTML delimiters and pre-escaped entities, multi-line titles, Unicode, NUL and long runs. Separate fuzz seed `16122044` matched 280/280 fresh cases. Generated JNI has six safety-annotated unsafe sites, separate from the safe adapter and the JNI-free `jd-html-encoding` library. Valid Unicode inputs only: isolated surrogate input is not established. No caller switch or app replay.

In an isolated scratch tree with only the above reference and tracked port files, from the scratch root:

```sh
p=rust/ports/htmlescape
rust-anything record "$p" --messages --inputs "$p/inputs.jsonl"
(cd "$p" && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace)
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 16122044
rust-anything gate "$p"
rust-anything bench "$p"
```

## Overloads: custom verification only

The generator leaves both `escapeText` and `unescape` in Java because they are overloaded. `Context::Text` implements default text and `true`, `Context::Attribute` implements `false`. Native `unescape` defaults in Java to `trim = false`; `true` trims units through U+0020 after decoding. Output uses UTF-16 units to preserve even numeric surrogate references. The numeric parser uses JDK 21 BMP decimal ranges and fullwidth hex digits. HTML5 entities would change both the vocabulary and values such as `lang` and `rang`.

A temporary offline Java oracle recorded 2,338 inputs before porting: null, all 253 names, 36 edge strings and 2,048 seeded mixtures (Python seed 16122044) of names, malformed references, signed/overflowing integers, surrogate and supplementary references, whitespace and punctuation. Native comparison matched all 14,028 calls (default, false and true for each method) by UTF-16 units, null, or exception class and exact message. 590 inputs triggered `IllegalArgumentException` on each unescape path. This was a one-off check, not a gate. Six persistent [native tests](../ports/htmlescape/native/tests/encoding.rs) cover these semantics.

## Gate and benchmark

The gate passed for both exports with no accepted differences. It does not run held-out Java checks or count the native crate's six tests; the separate fuzz and workspace test runs above passed. The overloaded methods remain outside this gate.

`rust-anything bench`, ns/call, same recording. The bridge-inclusive geometric mean was **18.6× slower** than Java. JNI and dispatch cost more than the native work on both methods. Load was 46.51 on 16 cores, so these timings are noisy.

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| escapeTitle | 3571 | 65 | 14190 |
| escapeAttribute | 262 | 98 | 22744 |
