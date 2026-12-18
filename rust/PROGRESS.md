# Java bridge progress

**3 of 636 analyzer packages complete** (7202 source files in inventory). Additional packages with partial or unaudited ports: 6.

12 of 12 ports have passing gate audits. 6564 cases recorded; 6564 matched in passing audits.

| Analyzer package | Complete files | Exports / bridgeable | Parse errors | Status |
| --- | ---: | ---: | ---: | --- |
| `svn_browser/src/jd/utils/` | 1/1 | 3/3 | 0 | complete |
| `svn_trunk/src/jd/nutils/` | 0/13 | 11/21 | 0 | partial |
| `svn_trunk/src/org/jdownloader/api/toolbar/specialurls/` | 1/1 | 1/1 | 0 | complete |
| `svn_utils/src/org/appwork/io/unixsplit/` | 1/3 | 2/2 | 0 | partial |
| `svn_utils/src/org/appwork/utils/` | 0/89 | 15/77 | 0 | partial |
| `svn_utils/src/org/appwork/utils/encoding/` | 1/7 | 5/12 | 0 | partial |
| `svn_utils/src/org/appwork/utils/net/` | 1/41 | 2/4 | 0 | partial |
| `svn_utils/src/org/appwork/utils/os/windows/webview2/` | 0/13 | 1/1 | 0 | partial |
| `svn_utils/src/org/appwork/utils/validators/` | 1/1 | 1/1 | 0 | complete |

| Port | Source | Exports | Recorded | Gate audit | Coverage gaps |
| --- | --- | ---: | ---: | --- | --- |
| [bitflags](ports/bitflags/rust-anything.json) | `BinaryLogic.java` | 2 | 365 | passed | containsAll: is variadic; containsNone: is variadic; containsSome: is variadic |
| [bitpacking](ports/bitpacking/rust-anything.json) | `LongUtils.java` | 11 | 1186 | passed | unpackChars: uses `char`, a UTF-16 code unit; getChar: uses `char`, a UTF-16 code unit; setChar: uses `char`, a UTF-16 code unit; Overloads retained in Java: pack, packChars, packShorts |
| [colors](ports/colors/rust-anything.json) | `Colors.java` | 11 | 1195 | passed | getColor: uses the class `Color`; Overloads retained in Java: getBrightnessColorDifference, getColorDifference, getHueColorDifference, getHueColorDifference360, getSaturationColorDifference, mixColors, rgb2hsb |
| [edit-distance](ports/edit-distance/rust-anything.json) | `EditDistance.java` | 3 | 740 | passed | — |
| [exactmath](ports/exactmath/rust-anything.json) | `MathUtils.java` | 2 | 248 | passed | Overloads retained in Java: addExact, subtractExact |
| [htmlescape](ports/htmlescape/rust-anything.json) | `HTMLEncoding.java` | 2 | 476 | passed | Overloads retained in Java: escapeText, unescape |
| [htmltranscoder](ports/htmltranscoder/rust-anything.json) | `HTMLTranscoder.java` | 3 | 661 | passed | — |
| [mailvalidator](ports/mailvalidator/rust-anything.json) | `Validator.java` | 1 | 221 | passed | — |
| [punycode](ports/punycode/rust-anything.json) | `Punycode.java` | 2 | 510 | passed | — |
| [toolbar](ports/toolbar/rust-anything.json) | `YouTubeSpecialUrlHandling.java` | 1 | 219 | passed | — |
| [unixsplit](ports/unixsplit/rust-anything.json) | `UnixSplitInputStream.java` | 2 | 473 | passed | — |
| [webviewhosts](ports/webviewhosts/rust-anything.json) | `WebView2UrlFilter.java` | 1 | 270 | passed | isLocalAddress: uses the class `InetAddress`; isLocalNetworkHost: calls `WebView2UrlFilter.isLocalAddress`, which uses the class `InetAddress` |

## Reproducing the report

From the repository root, using only Python's standard library:

```sh
python3 rust/tools/progress.py
python3 rust/tools/progress.py --json
python3 -B -m unittest discover -s rust/tools -p test_progress.py
python3 rust/tools/progress.py --check
```

After updating the inventory, manifests, cases or archived audits, run `python3 rust/tools/progress.py --write` to refresh everything above this section, then `--check` to verify it. No gate runs or writes to source trees are involved. Archive the last gate row from isolated [port verification](tools/verify-ports.sh) as `evidence/<port>-audit.jsonl`. A missing audit means **not counted**, not necessarily that a gate failed.

### What counts

- Each [inventory](units.jsonl) ID is one analyzer package, including its source tree and trailing slash. The denominator includes packages without ports. Resolve each `ports/*/rust-anything.json` root and unit relative to its port, then join the exact source directory, not the Java package name or a parent directory. Duplicate source claims and unknown packages are errors.
- **Recorded** counts rows in `cases.jsonl`, including ports without audits. **Matched** counts those cases once per port only when the last `gate` row in its archive names the manifest crate and unit, explicitly passes all checks, and reports matched = total = nonzero recorded count. Recording, readiness, prose, custom comparisons, fuzz runs and native tests never substitute for a gate. This is historical evidence, not a source or case hash check; rerun verification when inputs change.
- A complete file needs that audit, recorded coverage of every distinct exported name, exception message checks and no retained methods (`js_only`), ambiguous names or unassessed classes. A passing audit can therefore contribute matched cases without a complete file. A complete package needs all inventory files complete, the same export count as the analyzer's bridgeable count, and no parse errors. Otherwise a package with manifests counts once as partial.
- These counts describe the analyzed bridge surface, **not application completion**. The report does not infer coverage of unlisted behavior, custom-only work in the [port map](PORT_MAP.md), desktop workflows or integration from these artifacts.

### Verifying overloads: MathUtils

The [exactmath manifest](ports/exactmath/rust-anything.json) exports `multiplyExact(long,long)` and `castExactToInt(long)`. Its two retained names represent **four** [Java signatures](../svn_utils/src/org/appwork/utils/MathUtils.java), not two verified methods. The 248 recorded bridge cases cover only the exports. Even a passing archive for them cannot complete this file or its 89-file analyzer package.

For a custom comparison, run the unchanged Java original in scratch first. Give each signature its own typed caller and case key (declaring class, method and parameter types). Do not select a width by the magnitude of a JSON number. Replay the same ordered operands against the [native implementations](ports/exactmath/native/src/lib.rs):

| Java call with statically typed arguments | Rust function |
| --- | --- |
| `addExact(int,int)` | `add_i32` |
| `addExact(long,long)` | `add_i64` |
| `subtractExact(int,int)` | `subtract_i32` |
| `subtractExact(long,long)` | `subtract_i64` |

For example, `MathUtils.addExact(Integer.MAX_VALUE, 1)` throws `java.lang.ArithmeticException` with message `integer overflow`, while `MathUtils.addExact((long) Integer.MAX_VALUE, 1L)` returns `2147483648`. Compare exact decimal results or the exception class **and** message; include signed extrema, neighbors, zero and reversed operands. The [existing comparison](evidence/exactmath.md) used 11 × 11 ordered pairs per signature (484 calls). Keep this separate from gate totals. Promotion requires a bridge that dispatches the distinct signatures, fresh original recordings and passing gate evidence, not just renaming or omitting retained entries.
