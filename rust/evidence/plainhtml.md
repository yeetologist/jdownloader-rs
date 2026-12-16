# HTML2PlainConverter — blocked, not gated

The only reference was [svn_utils/src/org/appwork/utils/formatter/HTML2PlainConverter.java](../../svn_utils/src/org/appwork/utils/formatter/HTML2PlainConverter.java), SHA-256 `10ee80cbfd301f1585856524da36720e5b590d22c15e34fbad4f5b3b9caf9d07`. In an isolated scratch tree containing that unchanged source, Linux, OpenJDK 21.0.13 and rust-anything 6.1.0:

```sh
rust-anything bridge svn_utils/src/org/appwork/utils/formatter HTML2PlainConverter.java --name plainhtml -o plain-probe
```

```text
error: every export of `HTML2PlainConverter.java` must stay in Java: convert (prints (`.printStackTrace()`): the recording only compares return values, not output)
```

`convert` calls Swing's `ParserDelegator` and prints an `IOException` stack trace on failure. The bridge cannot check this stderr effect. No export was suppressed, no source edited and no rust-anything record, build, diff, fuzz, gate or JNI benchmark was possible.

## Custom comparison, not a substitute for the gate

A scratch-only prototype replayed the original in headless Java via UTF-8/Base64, comparing returned strings or runtime exception class and message, not stderr. Regenerating 47 domain cases plus 200 generated fragments (Python seed 16122043) reproduced the pre-implementation recording byte for byte; the prototype matched all 247. On **1,024 fresh fragments** (Python seed 16122054), **8 failed**. Fragments combined text, whitespace, entities, comments, images, breaks and balanced or unbalanced tags. For example, using JSON escapes:

| Input | Original | Prototype |
| --- | --- | --- |
| `"<small> &lt; <h2>\t"` | `"< \n"` | `"<\n"` |
| `"<em>1 < 2<br><img alt=\"x\"><!-- x --><div>Ω💡</div>world\n<!-- x --><!-- x -->"` | `"1 2\nΩ💡\nworld\n"` | `"1 2\nΩ💡\nworld\n \n"` |

Swing appends a newline per text callback. Whitespace at implied tag boundaries is observable. The prototype and its scratch harness are not shipped. No accepted differences, integration or app replay.

## Source terms

AppWork Utilities, Copyright (c) 2009–2015 AppWork GmbH, Schwabacher Straße 117, 90763 Fürth, Germany, e-mail@appwork.org. The linked source notice offers AGPL v3 for non-commercial use. Commercial use (including indirect income, commercial interest or use outside strictly private or educational contexts) requires a paid AppWork license. Consult AppWork if uncertain. No blanket GPL relicensing.
