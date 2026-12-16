import java.net.URL;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Cookie;
import jd.http.Cookies;
import rustanything.RustAnythingJson;

public final class SetcookieCases {
    private static java.io.PrintStream output;
    private static final String[] HOSTS = {"a.invalid", "www.a.invalid", "Sub.A.invalid", "x.y.z.invalid", "dummy-1.invalid"};
    private static final String[] PATHS = {"", "/", "/p", "/p/", "/p/q", "/p/q/r.html", "/P%20x/y", "//d"};
    private static final String[][] FIXED = {
        {"https", "a.invalid", "/", "k=v"},
        {"http", "a.invalid", "", "k=v"},
        {"http", "a.invalid", "/p/q", "k=v; Path=/x"},
        {"http", "a.invalid", "/p/q/r", "k=v"},
        {"http", "a.invalid", "/p/q/", "k=v; path=relative"},
        {"http", "a.invalid", "/p/q", "k=v; Path="},
        {"http", "a.invalid", "/p/q", "k=v; Path"},
        {"http", "a.invalid", "/p/q", "k=v; Path=\"/quoted\""},
        {"http", "a.invalid", "/p/q", "k=v; Path=' /s ' "},
        {"http", "a.invalid", "/p/q", "k=v; Path=/one; Path=two; PATH=/three"},
        {"http", "www.a.invalid", "/", "k=v; Domain=a.invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain=.a.invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain=..A.INVALID"},
        {"http", "www.a.invalid", "/", "k=v; Domain=b.invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain=invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain="},
        {"http", "www.a.invalid", "/", "k=v; Domain"},
        {"http", "www.a.invalid", "/", "k=v; Domain=."},
        {"http", "www.a.invalid", "/", "k=v; Domain=a..invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain=www.a.invalid."},
        {"http", "www.a.invalid", "/", "k=v; Domain=\"a.invalid\""},
        {"http", "www.a.invalid", "/", "k=v; Domain=1.2.3.4"},
        {"http", "www.a.invalid", "/", "k=v; Domain=a:1.invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain=xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx.a.invalid"},
        {"http", "www.a.invalid", "/", "k=v; Domain=www.a.invalid; Domain=; Domain=a.invalid"},
        {"http", "a.invalid", "/", "k=v; Secure"},
        {"https", "a.invalid", "/", "k=v; Secure"},
        {"https", "a.invalid", "/", "k=v; secure=no"},
        {"https", "a.invalid", "/", "k=v; SameSite=strict"},
        {"https", "a.invalid", "/", "k=v; SameSite=NONE; Secure"},
        {"https", "a.invalid", "/", "k=v; SameSite=bogus"},
        {"https", "a.invalid", "/", "k=v; SameSite"},
        {"https", "a.invalid", "/", "k=v; HttpOnly; Partitioned; Unknown=1; x"},
        {"https", "a.invalid", "/", "k=v; =orphan; ; ;"},
        {"https", "a.invalid", "/", ""},
        {"https", "a.invalid", "/", ";;;"},
        {"https", "a.invalid", "/", "=v"},
        {"https", "a.invalid", "/", " = v ; Secure"},
        {"https", "a.invalid", "/", "flag"},
        {"https", "a.invalid", "/", "k="},
        {"https", "a.invalid", "/", "k==v=w"},
        {"https", "a.invalid", "/", "  k  =  v w  ;Path=/"},
        {"https", "a.invalid", "/", "k=\"quoted\""},
        {"https", "a.invalid", "/", "K=V\tx;\tpath\t=\t/t\t"},
        {"https", "a.invalid", "/", "k=v\nPath=/n"},
        {"https", "a.invalid", "/", "k=a,b; Path=/c,d"},
        {"https", "a.invalid", "/", "Path=/; Domain=a.invalid"},
    };
    private static final String[] NAMES = {"k", "SID", "dummy", "a b", "x-y", "", " ", "=", "k\t"};
    private static final String[] VALUES = {"", "v", "dummy", "a=b", " spaced ", "\"q\"", "x,y", "\t"};
    private static final String[] DOMAINS = {"a.invalid", ".a.invalid", "A.Invalid", "www.a.invalid", "z.invalid", "invalid", "", ".", "..a.invalid", "a..invalid", "'a.invalid'", "x.y.z.invalid", "y.z.invalid", "sub.a.invalid", "1.2.3.4", "invalid."};
    private static final String[] ATTR_PATHS = {"/", "/p", "/p/q", "x", "", "\"/q\"", " /s ", "'/'"};
    private static final String[] FLAGS = {"Secure", "secure", "HttpOnly", "Partitioned", "SameSite=Lax", "samesite=Strict", "SameSite=None", "SameSite=x", "Foo=bar", "foo", "=x", " ", ""};

    private static void record(String scheme, String host, String path, String header) throws Exception {
        URL url = new URL(scheme + "://" + host + path);
        List<Cookie> cookies = Cookies.parseCookies(header, url, null, true).getCookies();
        Object result = null;
        if (!cookies.isEmpty()) {
            Cookie c = cookies.get(0);
            result = Arrays.asList(c.getKey(), c.getValue(), c.getDomain(), c.getPath(), c.isHostOnly(), c.isSecure(), c.getSetSameSite());
        }
        output.println(RustAnythingJson.write(Arrays.asList(scheme, host, path, header, cookies.size(), result)));
    }

    private static String pick(Random rng, String[] values) {
        return values[rng.nextInt(values.length)];
    }

    private static String attribute(Random rng) {
        switch (rng.nextInt(4)) {
            case 0: return (rng.nextBoolean() ? "Domain" : "domain") + (rng.nextInt(5) == 0 ? "" : "=" + pick(rng, DOMAINS));
            case 1: return (rng.nextBoolean() ? "Path" : "PATH") + (rng.nextInt(5) == 0 ? "" : "=" + pick(rng, ATTR_PATHS));
            default: return pick(rng, FLAGS);
        }
    }

    public static void main(String[] args) throws Exception {
        output = System.out;
        System.setOut(System.err);
        if (args.length == 0) for (String[] c : FIXED) record(c[0], c[1], c[2], c[3]);
        var rng = new Random(args.length == 0 ? 51216 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var header = new StringBuilder();
            if (rng.nextInt(8) != 0) header.append(pick(rng, NAMES)).append(rng.nextInt(6) == 0 ? "" : "=" + pick(rng, VALUES));
            int count = rng.nextInt(5);
            for (int j = 0; j < count; j++) header.append(rng.nextBoolean() ? "; " : ";").append(attribute(rng));
            record(rng.nextBoolean() ? "https" : "http", pick(rng, HOSTS), pick(rng, PATHS), header.toString());
        }
    }
}
