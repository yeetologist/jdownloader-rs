# Colors — Linux x86-64, OpenJDK 21.0.13, rust-anything 6.1.0

Only [svn_trunk/src/jd/nutils/Colors.java](../../svn_trunk/src/jd/nutils/Colors.java) was copied unchanged to the same path in isolated scratch (SHA-256 `85b06edf0f51b011bb587459402ab4f980a23ae30452d6fd9104006f0b858da8`). Copyright (C) 2009 JD-Team, support@jdownloader.org, GNU GPL v3 or later, without warranty per that header. This notice applies to this source and its port, not AppWork sources or the entire repository.

[Native crate](../ports/colors/native) uses no JNI. It preserves Java channel extraction and wrapping, integer truncation, mixed precision Lab arithmetic and undefined CMY components for black. The generated bridge is verification infrastructure only. No app integration, replay or enablement.

## Scope and checks

The original was recorded before Rust with normal generation and `rust-anything record rust/ports/colors --messages --inputs rust/ports/colors/inputs.jsonl`. The recovered recording is unchanged. Of 1,441 generated inputs, 246 were inapplicable to Java parameter types, zero dropped. The 317 supplied rows include 301 distinct inputs; 300 appear in the recording, including primaries, gray, signed pixels, Lab thresholds, extreme channels and array lengths. The generator did not record `rgbToHex(null)`; a direct OpenJDK call threw `NullPointerException: Cannot load from int array because "<parameter1>" is null`. That path is not gated.

Exact diff **1,195/1,195**, including **75** short-array exceptions with messages. Six native tests run separately from the bridge. Generated `src/lib.rs` contains 15 annotated unsafe sites (JNI exports, exception construction and string handling); no formal proof. Neither native code nor `port.rs` uses unsafe.

Gate passed for all **11** generated exports. Java gate has no automatic held-out run. Separate built-in fuzz matched **638/638** (16122053); the synthetic generator matched **2,816/2,816** (16122055) using signed pixels, nearby colors and both valid and out-of-range channel triples. No waived checks or accepted differences.

## Separate original comparison

The generator automatically retains `getColor` (AWT Color) and seven overloaded names in Java. These are **not gated**. A scratch run regenerated the pre-port Java output byte for byte, then matched **1,090/1,090** synthetic rows against native functions. The Java driver calls both signatures of `mixColors`, `rgb2hsb`, `getColorDifference`, `getHueColorDifference`, `getHueColorDifference360`, `getSaturationColorDifference` and `getBrightnessColorDifference`, plus `getColor`. It compares packed colors, floating-point bits with canonical NaNs, and exception text with spaces encoded as underscores. Coverage: 64 palette pairs, two error/overflow rows and 1,024 random rows (Java seed 16122026). The native API takes packed pixels and fixed triples, not nullable objects or arbitrary length arrays; this checks values, not AWT object identity or all invalid calls.

From scratch root after copying the port and the sole reference:

```sh
p=rust/ports/colors
cargo test --locked --manifest-path "$p/native/Cargo.toml"
javac -d classes svn_trunk/src/jd/nutils/Colors.java "$p/native/tests/Reference.java"
java -Djava.awt.headless=true -cp classes Reference > original
cargo run --locked --manifest-path "$p/native/Cargo.toml" --example compare < original
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 16122053 --cases 500
rust-anything fuzz "$p" --generator "python3 $p/fuzz_inputs.py" --seed 16122055 --cases 256
rust-anything gate "$p"
rust-anything bench "$p"
```

## Benchmark

One busy-host run (load 46.51 on 16 cores), ns/call. **6.1× slower overall with JNI** (geometric mean), no faster bridged method. These noisy timings do not predict performance of native callers.

| Method | Java | Rust alone | Rust including JNI |
| --- | ---: | ---: | ---: |
| rgb2cmyk | 74 | 13 | 25088 |
| rgb2lab | 393 | 83 | 829 |
| rgb2hsv | 104 | 28 | 695 |
| rgbToHex | 5097 | 30 | 19627 |
| hexToRgb | 40 | 9 | 654 |
| getRGB | 36 | 8 | 930 |
| getRGBDistance | 17 | 3 | 44 |
| getRGBColorDifference2 | 41 | 3 | 106 |
| getRGBColorDifference3 | 31 | 3 | 45 |
| getRGBColorDifference1 | 32 | 2 | 63 |
| getCMYKColorDifference1 | 40 | 14 | 121 |
