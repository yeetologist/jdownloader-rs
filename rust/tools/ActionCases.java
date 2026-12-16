import java.net.URL;
import java.util.Arrays;
import java.util.Random;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class ActionCases {
    private static final String[] BASES = {
        null, "http://example.invalid", "http://example.invalid/", "https://example.invalid/a/b.html",
        "http://example.invalid/a/b/", "https://example.invalid:8443/x/y?q=1#f", "http://user:pw@example.invalid/p/q?x",
        "HTTPS://Example.Invalid/dir/page", "http://example.invalid:80/a//b/./c/../d", "https://example.invalid/a b/c",
        "http://example.invalid/?only", "https://example.invalid/a/b?x=1&", "http://EXAMPLE.invalid/%20x/y#top"
    };
    private static final String[] ACTIONS = {
        null, "", " ", "#", "#frag", "?", "?a=1", "?a=b c", "&", "&z=2", "/", "/abs", "/abs/../x", "//other.invalid/p",
        "//other.invalid", ":8080/p", "rel", "rel/x.php?y=1#z", "./a", "../up", "../../../top", "a b.php", " sp ",
        "http://example.invalid/x", "https://example.invalid/y", "http://Other.Invalid/a/./b/../c?q#r", "HTTP://other.invalid/Z",
        "https://other.invalid", "http:/one.invalid/x", "https://other.invalid/a b/c d?e f", "x/汉字 😀.php", "/[a]{b}\"c\"",
        "?q=汉字", "javascript:void(0)", "mailto:x@example.invalid", "http://", "https://example.invalid:9/a/../../b/",
        "a//b/./c", "/a/b/", "..", ".", "#x y", "\tq"
    };

    private static void record(String base, String action) {
        Object result;
        String error = null;
        try {
            Form form = new Form();
            form.setAction(action);
            result = form.getAction(base == null ? null : new URL(base));
        } catch (Throwable e) {
            result = null;
            error = e.getClass().getSimpleName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(base, action, result, error)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String base : BASES) for (String action : ACTIONS) record(base, action);
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        String[] schemes = {"http://", "https://", "HTTP://", "Https://"};
        String[] hosts = {"example.invalid", "Example.INVALID", "sub.example.invalid:8080", "u@example.invalid"};
        String[] segs = {"", "a", "b c", "汉字", "..", ".", "x.php", "[1]", "😀", "%41"};
        String[] tails = {"", "?q=1", "?a b", "#f", "?x#y", "&", "?"};
        String[] starts = {"", "/", "//", "?", "&", "#", "./", "../", ":81/", " ", "http://", "https://"};
        for (int i = 0; i < 256; i++) {
            String base = null;
            if (rng.nextInt(6) > 0) {
                StringBuilder b = new StringBuilder(schemes[rng.nextInt(schemes.length)]).append(hosts[rng.nextInt(hosts.length)]);
                int n = rng.nextInt(4);
                for (int j = 0; j < n; j++) b.append('/').append(segs[rng.nextInt(segs.length)]);
                b.append(tails[rng.nextInt(tails.length)]);
                base = b.toString();
            }
            String action = null;
            if (rng.nextInt(8) > 0) {
                StringBuilder a = new StringBuilder(starts[rng.nextInt(starts.length)]);
                if (a.toString().endsWith("://")) a.append(hosts[rng.nextInt(hosts.length)]).append('/');
                int n = rng.nextInt(4);
                for (int j = 0; j < n; j++) {
                    if (j > 0) a.append('/');
                    a.append(segs[rng.nextInt(segs.length)]);
                }
                a.append(tails[rng.nextInt(tails.length)]);
                if (rng.nextInt(6) == 0) a.append(' ');
                action = a.toString();
            }
            record(base, action);
        }
    }
}
