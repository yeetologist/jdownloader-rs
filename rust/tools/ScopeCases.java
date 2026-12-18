import java.net.URL;
import java.util.Arrays;
import java.util.Random;
import jd.http.Cookie;
import rustanything.RustAnythingJson;

public final class ScopeCases {
    private static final String[] DOMAINS = {
        "", "example.invalid", "EXAMPLE.invalid", ".example.invalid", "..example.invalid", "sub.example.invalid",
        "ample.invalid", "invalid", " example.invalid ", "'example.invalid'", "\"a.example.invalid\"", "192.0.2.1",
        "other.invalid", "xexample.invalid", "."
    };
    private static final String[] HOSTS = {
        "example.invalid", "EXAMPLE.INVALID", "sub.example.invalid", "a.b.example.invalid", "xexample.invalid",
        "ample.invalid", "other.invalid", "192.0.2.1", "192.0.2.10", "invalid", ""
    };
    private static final String[] COOKIE_PATHS = {
        "", "/", "/a", "/a/", "/a/b", "/A", "a", " /a ", "'/a'", "\"/a/\"", "/ab", "//", "/a/b/"
    };
    private static final String[] PATHS = {
        "", "/", "/a", "/a/", "/a/b", "/ab", "/A", "/a/b/c", "/b", "//", "/a?x=1", "/a/b/", "/a#f"
    };

    private static void record(String domain, boolean hostOnly, String cookiePath, boolean secure, String host, String path, boolean https) {
        Object result;
        try {
            var cookie = new Cookie.ServerCookie();
            cookie.setDomain(domain);
            cookie.setHostOnly(hostOnly);
            cookie.setPath(cookiePath);
            cookie.setSecure(secure);
            var url = new URL(https ? "https" : "http", host, -1, path);
            result = Arrays.asList(cookie.matches(url), cookie.isCookiePathMatch(url));
        } catch (Exception e) {
            result = e.getClass().getName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(domain, hostOnly, cookiePath, secure, host, path, https, result)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String domain : DOMAINS) for (String host : HOSTS) for (boolean hostOnly : new boolean[] {false, true}) record(domain, hostOnly, "/", false, host, "/", false);
            for (String cookiePath : COOKIE_PATHS) for (String path : PATHS) record("example.invalid", false, cookiePath, false, "example.invalid", path, false);
            for (boolean secure : new boolean[] {false, true}) for (boolean https : new boolean[] {false, true}) record("example.invalid", false, "/", secure, "example.invalid", "/", https);
        }
        var rng = new Random(args.length == 0 ? 16122026 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            record(DOMAINS[rng.nextInt(DOMAINS.length)], rng.nextBoolean(), COOKIE_PATHS[rng.nextInt(COOKIE_PATHS.length)], rng.nextBoolean(),
                HOSTS[rng.nextInt(HOSTS.length)], PATHS[rng.nextInt(PATHS.length)], rng.nextBoolean());
        }
    }
}
