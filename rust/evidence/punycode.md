# Punycode — Linux x86-64, OpenJDK 21, rust-anything 6.1.0

The only Java reference is [Punycode.java](../../svn_utils/src/org/appwork/utils/net/Punycode.java) (SHA-256 `117033478f24c66f9bdb09ab596179e051f7aae24f010ee3c7b783287995ed86`). Copy this file unchanged at that relative path in a fresh scratch directory. Do not include its neighboring classes: the harness compiles the whole manifest root. Run gate in scratch only.

## Scope and license

AppWork Utilities, copyright (c) 2009–2024 AppWork GmbH, [project license and contact](../../svn_utils/License%20AppWork%20Utilities.txt). Its stated scope is files carrying the license header or an applicable `.license` or `.info` reference. This file has neither a header nor such a sidecar. Confirm rights with AppWork before distribution; absence of a notice is not permission or a GPL grant. The stated noncommercial terms are AGPL v3; commercial use requires a paid AppWork license, including indirect commercial interest. The terms treat uses outside strictly private or educational use, and doubtful cases, as commercial. No relicensing here.

The [native crate](../ports/punycode/native) has no JNI dependency. It uses `unicode-normalization` for NFC, `unicode-general-category` for the context of Greek capital sigma, and `idna::punycode::encode_str` for raw RFC 3492 encoding. Full UTS #46 processing would map or reject inputs that the reference preserves. This is not DNS validation. Java collapses empty labels except for a leading separator, so `.example` becomes `..example`. Null conversion passes through; a null ASCII check throws with a JDK-specific message.

Coverage is for valid Unicode strings, not lone UTF-16 surrogates. Unicode data versions and unusual Java word boundaries around sigma are not exhaustively verified. Java uses signed int arithmetic; for oversized non-DNS labels, signed wraparound is not reproduced by the checked unsigned encoder. Native overflow returns `Overflow`, mapped to `ArithmeticException` at the boundary, not a verified Java exception. No application integration, replay or switch. Five unsafe blocks and one unsafe export attribute are isolated in generated JNI, not in the native crate or handwritten adapter.

## Verification

Recovered the original-first strict recording, byte-for-byte unchanged (cases SHA-256 `e7a9c5755476854f8fd9f33eddc58603ce3496c5f146c31017e36bf005df4b93`). The first recording preceded implementation; the expanded recording includes default generation and 88 additional input rows (including both null paths, multilingual labels, normalization, mixed separators, supplementary characters and sigma contexts). Reproduce in scratch with the port copied to the corresponding relative path:

```sh
p=rust/ports/punycode
rust-anything record "$p" --messages --inputs "$p/inputs.jsonl"
(cd "$p" && cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace)
rust-anything build "$p"
rust-anything diff "$p"
rust-anything fuzz "$p" --seed 966054603
rust-anything gate "$p"
rust-anything bench "$p"
rust-anything fuzz "$p" --generator "python3 $p/fuzz_inputs.py" --cases 1050 --seed 16122046
```

Six tests run separately in the native crate. A custom comparison called the unchanged Java `toASCII` and native `to_ascii` directly on the Cartesian product of `prefixes`, `middles` and `suffixes` from [the generator](../ports/punycode/fuzz_inputs.py), concatenated in that order with `.EXAMPLE` appended (no shuffle). It exposed 23 mismatches in the recovered code. A soft hyphen acts as a word connector rather than an ignored format character, and a combining mark immediately after a connector can interrupt the word. After correcting these cases, all 1,050 outputs matched byte for byte (UTF-8, one LF per output; SHA-256 `eee881b4add65ea5319fe8fd23eb43a90703c38b23ea76e7eaeea3be9da4295a`). This checks selected final-sigma contexts, not equivalence to all JDK word-break rules.

Build, strict diff and gate passed **510/510** (`toASCII` 262; `isAscii` 248, including a null exception); all 88 supplied rows present, zero dropped, no accepted differences. Java gate counts no held-out cases and no native tests. Separate built-in fuzz matched **275/275** (966054603). Domain fuzz matched **2,100/2,100** fresh calls (16122046): shuffled sigma contexts with three additional labels and randomized separators, testing both exports.

## Benchmark

Nanoseconds per call from `rust-anything bench`, noisy shared host (load 45.78 on 16 cores):

| Method | Java | Port alone | Crossing | Including JNI | Slowdown |
| --- | ---: | ---: | ---: | ---: | ---: |
| `toASCII` | 11,755 | 452 | 19,576 | 20,029 | 1.7× |
| `isAscii` | 221 | 1 | 24,695 | 24,696 | 111.7× |

The geometric mean was **13.8× slower** including the JSON/JNI crossing. The bridge dominates both calls. Do not ship the bridge for speed or infer end-to-end performance from port-alone estimates.
