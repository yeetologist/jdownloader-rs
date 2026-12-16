# URLEncode overloads — custom Java probe only

Reproduced the [bridge failure](urlencode.md) with rust-anything 6.1.0 in fresh scratch. `javap` shows ten public static methods; the bridge rejects all three names as overloaded before creating a manifest. No signature selector is available. `--keep` would omit behavior and `--force` is a readiness override, not an overload resolver. A facade with unique names could test the facade but could not gate the original. **No port, recording, parity, gate or benchmark is claimed.**

Only [URLEncode.java](../../svn_utils/src/org/appwork/utils/encoding/URLEncode.java) is required (SHA-256 `afec1c1a090864e804d67cec51cd40ecac402f284dcaf0b6735da87edc60489d`). AppWork Utilities, copyright (c) 2009–2015 AppWork GmbH, author daniel. The header offers AGPL v3 for non-commercial use; commercial use requires a paid AppWork license, including direct or indirect income or commercial interest. Uses outside strictly private or strictly educational use are treated as commercial. Contact AppWork if uncertain. No blanket GPL grant.

## Dispatch and observed behavior

OpenJDK 21.0.13.0.2, UTF-8, Linux x86-64. Direct calls with statically typed `String` and `CharSequence` (`StringBuilder`) exercise both descriptors rather than letting Java select `String` twice. Both callback signatures are exercised explicitly. All ten overloads ran. For future differential testing, key cases by JVM name **and descriptor** (`javap -s`), retaining nulls, ordered callback arguments, results and exceptions including cause and message. Use separate null, returning, throwing and stateful callback fixtures; a stateless callback alone cannot verify order or short-circuiting. Java references with custom mutable `CharSequence` behavior are outside this probe.

* RFC2396 replaces each UTF-16 unit above 255 with `+`, including two for the emoji. Component encoding uses `%20` for spaces and leaves `~` alone. `*` reaches the callback even though the default encoder returns it unchanged.
* Decoding keeps raw `+`, batches adjacent complete escapes and passes incomplete escapes through. Testing both flags matters: neither flag rejects `%ZZ` here, and neither suppresses a missing charset on a complete escape. `%A` alone never looks up the charset. Invalid UTF-8 yields U+FFFD for `%E9`.
* The encoder wraps the checked callback exception; the decoder propagates it. Null RFC input throws while the two component methods return null.

## Reproduce

Copy only the exact original to its repository-relative path in scratch. Save the following there as `UrlProbe.java`, outside the manifest root.

```java
import java.io.UnsupportedEncodingException;
import org.appwork.utils.encoding.URLEncode;

public class UrlProbe {
    interface Call { String run() throws Exception; }
    static void show(String id, Call call) {
        try {
            String out = call.run();
            System.out.println(id + ": " + (out == null ? "<null>" : out));
        } catch (Exception e) {
            System.out.println(id + ": " + e);
        }
    }
    public static void main(String[] args) {
        String raw = "a b+~*éΩ😀";
        String escaped = "+%41%C3%A9%4%ZZ%F0%9F%98%80%";
        CharSequence r = new StringBuilder(raw), d = new StringBuilder(escaped);
        show("rfc-s", () -> URLEncode.encodeRFC2396(raw));
        show("rfc-c", () -> URLEncode.encodeRFC2396(r));
        show("rfc-null", () -> URLEncode.encodeRFC2396((String) null));
        show("enc-s", () -> URLEncode.encodeURIComponent(raw));
        show("enc-c", () -> URLEncode.encodeURIComponent(r));
        show("enc-null", () -> URLEncode.encodeURIComponent((CharSequence) null));
        show("enc-cb", () -> URLEncode.encodeURIComponent(r, x -> "[" + x + "]"));
        show("dec-s", () -> URLEncode.decodeURIComponent(escaped));
        show("dec-c", () -> URLEncode.decodeURIComponent(d));
        show("dec-null", () -> URLEncode.decodeURIComponent((String) null));
        show("dec-cb", () -> URLEncode.decodeURIComponent(d, x -> "[" + x + "]"));
        for (boolean ignore : new boolean[]{false, true}) {
            show("utf-s-" + ignore, () -> URLEncode.decodeURIComponent(escaped, "UTF-8", ignore));
            show("utf-c-" + ignore, () -> URLEncode.decodeURIComponent(d, "UTF-8", ignore));
            show("bad-" + ignore, () -> URLEncode.decodeURIComponent("%41", "x-missing", ignore));
        }
        show("latin", () -> URLEncode.decodeURIComponent("%E9", "ISO-8859-1", false));
        show("utf", () -> URLEncode.decodeURIComponent("%E9", "UTF-8", false));
        show("partial", () -> URLEncode.decodeURIComponent("%A", "x-missing", false));
        show("enc-fail", () -> URLEncode.encodeURIComponent(r, x -> {
            throw new UnsupportedEncodingException(x);
        }));
        show("dec-fail", () -> URLEncode.decodeURIComponent(d, x -> {
            throw new UnsupportedEncodingException(x);
        }));
    }
}
```

```sh
src=svn_utils/src/org/appwork/utils/encoding
javac -d classes "$src/URLEncode.java" UrlProbe.java
javap -s -classpath classes org.appwork.utils.encoding.URLEncode
java -cp classes UrlProbe
```

Observed output (`<null>` denotes Java null):

```text
rfc-s: a+b%2B%7E*%C3%A9+++
rfc-c: a+b%2B%7E*%C3%A9+++
rfc-null: java.lang.NullPointerException: Cannot invoke "java.lang.CharSequence.length()" because "<parameter1>" is null
enc-s: a%20b%2B~*%C3%A9%CE%A9%F0%9F%98%80
enc-c: a%20b%2B~*%C3%A9%CE%A9%F0%9F%98%80
enc-null: <null>
enc-cb: a%20b[+]~[*éΩ😀]
dec-s: +Aé%4%ZZ😀%
dec-c: +Aé%4%ZZ😀%
dec-null: <null>
dec-cb: +[%41%C3%A9]%4%ZZ[%F0%9F%98%80]%
utf-s-false: +Aé%4%ZZ😀%
utf-c-false: +Aé%4%ZZ😀%
bad-false: java.io.UnsupportedEncodingException: x-missing
utf-s-true: +Aé%4%ZZ😀%
utf-c-true: +Aé%4%ZZ😀%
bad-true: java.io.UnsupportedEncodingException: x-missing
latin: é
utf: �
partial: %A
enc-fail: java.lang.RuntimeException: java.io.UnsupportedEncodingException: +
dec-fail: java.io.UnsupportedEncodingException: %41%C3%A9
```
