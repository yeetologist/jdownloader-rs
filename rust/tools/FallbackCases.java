import java.net.URL;
import java.util.Arrays;
import java.util.Random;
import jd.http.Browser;
import jd.http.requests.GetRequest;
import rustanything.RustAnythingJson;

public final class FallbackCases {
    private static final String[] CURRENTS = {
        null, "http://example.invalid", "http://example.invalid/", "https://example.invalid/a/b.html",
        "http://example.invalid/a/b/", "https://example.invalid:8443/x/y?q=1#f", "http://user:pw@example.invalid/p/q?x",
        "HTTPS://Example.Invalid/dir/page", "http://example.invalid:80/a//b/./c/../d", "https://example.invalid/a b/c",
        "http://example.invalid/?only", "https://example.invalid/a/b?x=1&", "http://EXAMPLE.invalid/%20x/y#top",
        "http://example.invalid:-5/", "http://[zz]/", "https://example.invalid:99999999999/", "http:/one.invalid/p"
    };
    private static final String[] LOCATIONS = {
        "", " ", "#", "#frag", "?", "?a=1", "?a=b c", "&", "&z=2", "/", "/abs", "/abs/../x", "//other.invalid/p",
        "//other.invalid", ":8080/p", "rel", "rel/x.php?y=1#z", "./a", "../up", "../../../top", "a b.php", " sp ",
        "http://example.invalid/x", "https://example.invalid/y", "http://Other.Invalid/a/./b/../c?q#r", "HTTP://other.invalid/Z",
        "https://other.invalid", "http:/one.invalid/x", "https://other.invalid/a b/c d?e f", "x/汉字 😀.php", "/[a]{b}\"c\"",
        "?q=汉字", "javascript:void(0)", "mailto:x@example.invalid", "http://", "https://example.invalid:9/a/../../b/",
        "a//b/./c", "/a/b/", "..", ".", "#x y", "\tq", "ftp://files.invalid/a/../b", "ftp:/files.invalid/x",
        "file:/etc/x", "http://example.invalid/a\nb", "https://[bad/x", "http://example.invalid:-3/x", "https://ex@m@ple.invalid/",
        "http://example.invalid/trail ", "https://example.invalid/../../x/./y", "http://a_b.invalid/x", "//", "///x"
    };

    private static void record(String current, String location) {
        Object result = null;
        String error = null;
        Browser br = new Browser();
        try {
            if (current != null) br.setRequest(new GetRequest(new URL(current)));
        } catch (Throwable e) {
            System.out.println(RustAnythingJson.write(Arrays.asList(current, location, null, "Current" + e.getClass().getSimpleName())));
            return;
        }
        try {
            result = br.getURL(location).toString();
        } catch (Throwable e) {
            error = e.getClass().getSimpleName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(current, location, result, error)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String current : CURRENTS) for (String location : LOCATIONS) record(current, location);
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        String[] schemes = {"http://", "https://", "HTTP://", "Https://"};
        String[] hosts = {"example.invalid", "Example.INVALID", "sub.example.invalid:8080", "u@example.invalid"};
        String[] segs = {"", "a", "b c", "汉字", "..", ".", "x.php", "[1]", "😀", "%41"};
        String[] tails = {"", "?q=1", "?a b", "#f", "?x#y", "&", "?"};
        String[] starts = {"", "/", "//", "?", "&", "#", "./", "../", ":81/", " ", "http://", "https://", "ftp://", "HTTP://"};
        for (int i = 0; i < 256; i++) {
            String current = null;
            if (rng.nextInt(6) > 0) {
                StringBuilder b = new StringBuilder(schemes[rng.nextInt(schemes.length)]).append(hosts[rng.nextInt(hosts.length)]);
                int n = rng.nextInt(4);
                for (int j = 0; j < n; j++) b.append('/').append(segs[rng.nextInt(segs.length)]);
                b.append(tails[rng.nextInt(tails.length)]);
                current = b.toString();
            }
            StringBuilder a = new StringBuilder(starts[rng.nextInt(starts.length)]);
            if (a.toString().endsWith("://")) a.append(hosts[rng.nextInt(hosts.length)]).append('/');
            int n = rng.nextInt(4);
            for (int j = 0; j < n; j++) {
                if (j > 0) a.append('/');
                a.append(segs[rng.nextInt(segs.length)]);
            }
            a.append(tails[rng.nextInt(tails.length)]);
            if (rng.nextInt(6) == 0) a.append(' ');
            record(current, a.toString());
        }
    }
}
