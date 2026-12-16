# URLEncode — blocked before recording (2026-12-16)

The only source needed to compile is [URLEncode.java](../../svn_utils/src/org/appwork/utils/encoding/URLEncode.java). The scratch copy and mirror both had SHA-256 `afec1c1a090864e804d67cec51cd40ecac402f284dcaf0b6735da87edc60489d`.

From scratch with only that file at its original relative path:

```sh
src=svn_utils/src/org/appwork/utils/encoding
javac -d classes "$src/URLEncode.java"
javap -classpath classes org.appwork.utils.encoding.URLEncode
rust-anything bridge "$src" URLEncode.java --name urlencode -o rust/ports/urlencode
```

`javac` succeeded. `javap` showed two `encodeRFC2396`, five `decodeURIComponent` and three `encodeURIComponent` signatures. Even the single-argument methods have both `String` and `CharSequence` variants. rust-anything 6.1.0 exited 2:

```text
error: every export of `URLEncode.java` must stay in Java: encodeRFC2396 (overloaded: one name, several signatures), decodeURIComponent (overloaded: one name, several signatures), encodeURIComponent (overloaded: one name, several signatures)
```

No crate or manifest was generated. Strict recording therefore could not start. No Rust implementation, diff, fuzz, gate or benchmark result is claimed. Retry when the Java bridge can distinguish overload signatures without dropping exports; the encoder and decoder callback variants will also need coverage.

## Source terms

AppWork Utilities, copyright (c) 2009–2015 AppWork GmbH, author daniel. The linked source header offers GNU AGPL v3 for non-commercial use and requires a paid AppWork license for commercial use, including direct or indirect income or commercial interest. It treats uses outside strictly private or strictly educational use as commercial. Contact AppWork if uncertain. No blanket GPL relicensing.
