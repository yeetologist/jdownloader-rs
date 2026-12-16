import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.util.Arrays;
import java.util.Random;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.http.requests.GetRequest;
import jd.http.requests.HeadRequest;
import jd.http.requests.PostRequest;
import rustanything.RustAnythingJson;

public final class RedirectCases {
    private static final String BASE = "https://base.invalid/dir/page?x=1";
    private static final String[] METHODS = {"GET", "POST", "HEAD"};
    private static final int[] CODES = {-1, 0, 100, 200, 201, 202, 204, 300, 301, 302, 303, 304, 305, 306, 307, 308, 309, 399, 400, 404, 500};
    private static final String[] LOCATIONS = {
        null, "", "http://example.invalid", "http://example.invalid/", "https://example.invalid/a/b.html",
        "https://example.invalid:8443/x/y?q=1#f", "http://user:pw@example.invalid/p/q?x", "HTTPS://Example.Invalid/dir/page",
        "http://example.invalid:80/a//b/./c/../d", "https://example.invalid/a b/c", "http://example.invalid/?only",
        "https://example.invalid/a/b?x=1&", "http://EXAMPLE.invalid/%20x/y#top", "https://example.invalid/../../x",
        "http://example.invalid/a/./b/../c?q#r", "https://example.invalid/\u6c49\u5b57", "http://example.invalid/[a]{b}",
        "https://example.invalid/x?y=a b", "http://other.invalid:9/a/../../b/", "https://other.invalid/a/.", "http://example.invalid/a/.."
    };

    private static Request request(String method) throws Exception {
        switch (method) {
        case "GET":
            return new GetRequest(BASE);
        case "POST":
            return new PostRequest(BASE);
        default:
            return new HeadRequest(BASE);
        }
    }

    private static String name(Request r) {
        if (r instanceof HeadRequest) return "HEAD";
        if (r instanceof PostRequest) return "POST";
        if (r instanceof GetRequest) return "GET";
        return r.getClass().getSimpleName();
    }

    private static void record(int code, String method, String location) {
        String result = null;
        String url = null;
        String error = null;
        try {
            Request req = request(method);
            URLConnectionAdapter con = (URLConnectionAdapter) Proxy.newProxyInstance(RedirectCases.class.getClassLoader(), new Class<?>[] {URLConnectionAdapter.class}, (p, m, a) -> {
                switch (m.getName()) {
                case "getResponseCode":
                    return code;
                case "getHeaderField":
                    return a != null && a.length == 1 && "location".equalsIgnoreCase(String.valueOf(a[0])) ? location : null;
                case "hashCode":
                    return System.identityHashCode(p);
                case "equals":
                    return p == a[0];
                case "toString":
                    return "synthetic";
                default:
                    Class<?> t = m.getReturnType();
                    if (t == boolean.class) return false;
                    if (t == int.class) return 0;
                    if (t == long.class) return 0L;
                    if (t.isPrimitive()) return null;
                    return null;
                }
            });
            Field f = Request.class.getDeclaredField("httpConnection");
            f.setAccessible(true);
            f.set(req, con);
            Request next = new Browser().createRedirectFollowingRequest(req);
            if (next != null) {
                result = name(next);
                url = next.getURL().toString();
            }
        } catch (Throwable e) {
            error = e.getClass().getSimpleName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(code, method, location, result, url, error)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (int code : CODES) for (String method : METHODS) for (String location : LOCATIONS) record(code, method, location);
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        String[] schemes = {"http://", "https://", "HTTP://", "Https://"};
        String[] hosts = {"example.invalid", "Example.INVALID", "sub.example.invalid:8080", "u@example.invalid", "u:p@x.invalid:1"};
        String[] segs = {"", "a", "b c", "\u6c49\u5b57", "..", ".", "x.php", "[1]", "\ud83d\ude00", "%41"};
        String[] tails = {"", "?q=1", "?a b", "#f", "?x#y", "&", "?", "?u=../v"};
        for (int i = 0; i < 256; i++) {
            int code = rng.nextInt(4) == 0 ? rng.nextInt(600) : CODES[rng.nextInt(CODES.length)];
            String method = METHODS[rng.nextInt(METHODS.length)];
            String location = null;
            if (rng.nextInt(8) > 0) {
                StringBuilder b = new StringBuilder(schemes[rng.nextInt(schemes.length)]).append(hosts[rng.nextInt(hosts.length)]);
                int n = rng.nextInt(5);
                for (int j = 0; j < n; j++) b.append('/').append(segs[rng.nextInt(segs.length)]);
                b.append(tails[rng.nextInt(tails.length)]);
                location = b.toString();
            } else if (rng.nextBoolean()) {
                location = "";
            }
            record(code, method, location);
        }
    }
}
