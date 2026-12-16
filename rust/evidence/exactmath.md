# MathUtils — Linux x86-64, OpenJDK 21, rust-anything 6.1.0

The only Java source needed in scratch is [svn_utils/src/org/appwork/utils/MathUtils.java](../../svn_utils/src/org/appwork/utils/MathUtils.java), unchanged at the same path. Do not gate against the full package. The [native crate](../ports/exactmath/native) has no JNI or other dependencies. It uses checked integer operations and a fallible narrowing conversion. No app integration or replay.

## Coverage

Recorded before implementing Rust, with `--messages --inputs rust/ports/exactmath/inputs.jsonl` and normal generation. All 77 supplied rows were recorded, including signed limits, values above binary64's exact integer range, near-square overflow and operand reversal. Exact diff and gate passed **248/248**, zero dropped or accepted differences. `multiplyExact` had 195 cases (37 exceptions); `castExactToInt` had 53 (13 exceptions). Eight annotated unsafe sites in generated JNI only, not formally proved.

Java gate has no held-out run. Built-in fuzz produced no new cases even at 2,000 per function (16122044). A separate signed-width generator matched **2,048/2,048** fresh inputs. From scratch root after build:

```sh
p=rust/ports/exactmath
rust-anything fuzz "$p" --generator "python3 $p/fuzz_inputs.py" --cases 1024 --seed 16122045
cargo test --locked --workspace --manifest-path "$p/Cargo.toml"
```

**Not gated:** rust-anything automatically retains overloaded `addExact` and `subtractExact` in Java. Four native tests run separately from the bridge gate's test count, including both widths against wider arithmetic. A custom scratch comparison also matched **484/484** original calls: for each of int and long, add then subtract every ordered pair from `[MIN, MIN+1, MIN/2, -2, -1, 0, 1, 2, MAX/2, MAX-1, MAX]`, comparing decimal results or fully qualified exception class and message. Java results were collected before writing Rust. This does not verify JNI for overloads.

## License

[Original notice](../ports/exactmath/native/LICENSE): AppWork Utilities, copyright 2009–2015 AppWork GmbH; MathUtils author thomas. Non-commercial use under GNU AGPL v3 per the header. AppWork requires a paid commercial license for commercial use, including direct or indirect income and uses outside strictly private or educational contexts. Contact e-mail@appwork.org if in doubt. No blanket GPL relicensing.

## Benchmark

One `rust-anything bench` run in ns/call. Busy host (load 34.54 on 16 cores); timings are noisy.

| Method | Java | Rust alone | Rust including JNI |
| --- | ---: | ---: | ---: |
| multiplyExact | 3118 | 23 | 5508 |
| castExactToInt | 1168 | 20 | 3121 |

JNI was 2.2× slower overall (geometric mean). Prefer direct native calls from Rust; this is not an end-to-end performance result.
