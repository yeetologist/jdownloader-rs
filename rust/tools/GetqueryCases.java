import java.util.Arrays;
import java.util.Random;
import org.appwork.utils.net.URLHelper;
import rustanything.RustAnythingJson;

public final class GetqueryCases {
    private static final String[] ACTIONS = {
        "http://example.invalid", "http://example.invalid/", "https://example.invalid/a/b.html",
        "http://example.invalid/a/b/?", "https://example.invalid:8443/x/y?q=1#f", "http://user:pw@example.invalid/p/q?x",
        "HTTPS://Example.Invalid/dir/page", "http://example.invalid:80/a//b/./c/../d", "https://example.invalid/a b/c",
        "http://example.invalid/?only", "https://example.invalid/a/b?x=1&", "http://EXAMPLE.invalid/%20x/y#top",
        "http:/one.invalid/x", "http://example.invalid/汉字?q=😀", " http://example.invalid/s ", "http://example.invalid?",
        "http://example.invalid/p?a&", "http://example.invalid/p#", "", "rel/x", "http://", "http://[::1]/x",
        "http://example.invalid:-5/", "http://a@b@example.invalid/"
    };
    private static final String[] PROPERTIES = {
        "", " ", "\t\n", "a=1", "a=1&b=2", "a=b c", " a=1 ", "a=null", "=", "&", "&&", "a=1&", "q=汉字&e=😀",
        "x=#y", "x=?y", "a=%20", "\u00a0", "a=\u00a0", "k=v\t", "\u000b"
    };

    private static void record(String action, String properties) {
        Object result;
        String error = null;
        try {
            if (properties != null && !properties.matches("[\\s]*")) {
                result = URLHelper.parseLocation(URLHelper.createURL(action), "&" + properties);
            } else {
                result = action;
            }
        } catch (Throwable e) {
            result = null;
            error = e.getClass().getSimpleName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(action, properties, result, error)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String action : ACTIONS) for (String properties : PROPERTIES) record(action, properties);
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        String[] schemes = {"http://", "https://", "HTTP://", "Https://", "http:/"};
        String[] hosts = {"example.invalid", "Example.INVALID", "sub.example.invalid:8080", "u@example.invalid"};
        String[] segs = {"", "a", "b c", "汉字", "..", ".", "x.php", "[1]", "😀", "%41"};
        String[] tails = {"", "?q=1", "?a b", "#f", "?x#y", "&", "?", "?a&", "?#"};
        String[] keys = {"a", "b c", "汉", "", "x%20", "😀", "k"};
        String[] values = {"", "1", "null", "v w", "#", "?", "&", "=", "字", "\t"};
        String[] pads = {"", " ", "\t", "\n", "\u00a0"};
        for (int i = 0; i < 256; i++) {
            StringBuilder b = new StringBuilder(schemes[rng.nextInt(schemes.length)]).append(hosts[rng.nextInt(hosts.length)]);
            int n = rng.nextInt(4);
            for (int j = 0; j < n; j++) b.append('/').append(segs[rng.nextInt(segs.length)]);
            b.append(tails[rng.nextInt(tails.length)]);
            StringBuilder p = new StringBuilder(pads[rng.nextInt(pads.length)]);
            int m = rng.nextInt(4);
            for (int j = 0; j < m; j++) {
                if (j > 0) p.append('&');
                p.append(keys[rng.nextInt(keys.length)]).append('=').append(values[rng.nextInt(values.length)]);
            }
            p.append(pads[rng.nextInt(pads.length)]);
            record(b.toString(), p.toString());
        }
    }
}
