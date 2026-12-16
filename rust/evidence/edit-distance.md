# EditDistance — Linux x86-64, JDK 21, 2026-12-16

The first analyzer recommendation is a standalone utility used by `jd.parser.html.Form`. Its Java strings count UTF-16 code units. Nullable `Option<String>` signatures followed by `rust-anything refresh` use the JSON dispatcher. Null is not interchangeable with empty for percentage differences. Rust operates on valid Unicode; isolated surrogate behavior is not established.

Exact diff and gate: 740/740 including three exceptions, messages compared, no dropped cases or accepted differences. Gate skips built-in held-out testing for Java. Separate `rust-anything fuzz rust/ports/edit-distance --seed 498526507` matched 559/559 fresh cases. Six generated unsafe JNI sites with safety annotations; no formal proof. No unsafe in the standalone crate.

`rust-anything bench` (ns/call; one local run):

| Method | Java | Rust alone | With JNI |
| --- | ---: | ---: | ---: |
| damerauLevenshteinDistance | 312 | 177 | 4576 |
| getLevenshteinDifference | 226 | 217 | 3529 |
| getLevenshteinDistance | 230 | 202 | 3077 |

14.5× slower overall across JNI. Do not switch callers to JNI for speed. Move the calling loop into Rust before assessing end-to-end performance.

A synthetic form-key comparison profile spent 1090 of 1100 sampled ms in getLevenshteinDistance. This is not a whole-app hotspot claim. Reproduce from repository root:

```sh
classes=$(mktemp -d)
javac -d "$classes" svn_browser/src/jd/utils/EditDistance.java rust/tools/DistanceWorkload.java
rust-anything profile svn_browser/src/jd/utils --lang java -- java -cp "$classes" DistanceWorkload
rm -r "$classes"
```
