# Unix split filename suffixes

Only reference: [UnixSplitInputStream.java](../../svn_utils/src/org/appwork/io/unixsplit/UnixSplitInputStream.java), SHA-256 in [recorded-from.json](../ports/unixsplit/recorded-from.json). AppWork Utilities, copyright © 2009–2015 AppWork GmbH, author daniel. [Original notice](../ports/unixsplit/native/LICENSE): AGPL v3 for non-commercial use; a paid AppWork license is required for commercial use, including indirect income or commercial interest. AppWork treats use outside strictly private or educational purposes as commercial. Contact AppWork if uncertain. No blanket GPL relicensing.

## Scope and checks

Two static filename methods, not constructors, file opening, stream reading, package coverage or app replay. The JNI-free library uses UTF-16 units. Parsing narrows after each addition, not just at the end. At exponent 218 the Java power becomes infinite and multiplying by zero produces NaN, narrowed to zero. Building admits the nominal maximum, so 676 at width two produces `{a`, not an exception. Bound widths before use: Java heap exhaustion and Rust allocation failure are environment dependent. The 11 recorded VM array-limit errors at maximum integer width are retained, not attempted multi-gigabyte allocations.

Linux x86-64, OpenJDK 21.0.13, rust-anything 6.1.0. Recorded the unchanged original before Rust, with default generation and 127 extra cases including rollovers, negative indices, null, Unicode and long suffixes. 504 candidates, 31 inapplicable, zero dropped. Strict diff: 473/473 (242 parse, 231 build; 90 exceptions), no accepted differences. Separate fuzz: 138/138. Gate: 19/19; Java held-out check skipped by the tool. Four native tests run separately, including all two-letter indices. Six safety-annotated generated JNI sites for symbol export, object construction and string access, not formally proved. No handwritten unsafe code.

Use a fresh scratch root with only the above source at its repository-relative path and the port. Recording command for provenance, not required to replay:

```sh
p=rust/ports/unixsplit
JAVA_TOOL_OPTIONS=-Xmx256m rust-anything record "$p" --messages --inputs "$p/inputs.jsonl"
(cd "$p" && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace)
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 16122067
rust-anything gate "$p"
rust-anything bench "$p"
```

The generated JSON bridge preserves lone surrogates via its `$utf16` marker. Separate scratch comparison, not gated: build with width 1 at indices −10337, −9000, −8289, −1, 0, 1 and 26, then compare `charAt(0)` and parse the result against the original. All seven matched including isolated high and low surrogates.

## Benchmark

Nanoseconds per call, machine load 7.68 on 16 cores. JNI-inclusive geometric mean **9.1× slower**; crossing dominates both methods.

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| parseSegment | 191 | 73 | 4898 |
| buildSegment | 1541 | 110 | 4932 |
