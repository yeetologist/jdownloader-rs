import java.io.IOException;
import java.net.URL;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Browser;
import jd.http.requests.GetRequest;
import jd.http.requests.PostRequest;
import jd.parser.html.Form;
import org.appwork.utils.KeyValueStringEntry;
import rustanything.RustAnythingJson;

public final class ContextCases {
    private static final class Captured extends RuntimeException {
        final String url;

        Captured(String url) {
            this.url = url;
        }
    }

    private static final class Capture extends Browser {
        @Override
        public PostRequest createPostRequest(String url, List<KeyValueStringEntry> post, String encoding) throws IOException {
            throw new Captured(url);
        }
    }

    private static final String[] CURRENT = {
        null, "http://example.invalid", "http://example.invalid/a/b.html", "https://example.invalid:8443/x/y?q=1#f",
        "http://user:pw@example.invalid/p/q?x", "HTTPS://Example.Invalid/dir/page", "http://example.invalid:80/a//b/./c/../d",
        "https://example.invalid/a b/c", "ftp://example.invalid/x", "not a url"
    };
    private static final String[] ACTIONS = {
        null, "", " ", "#frag", "?a=1", "&z=2", "/abs", "//other.invalid/p", ":8080/p", "rel/x.php?y=1#z", "../../top",
        "a b.php", "http://example.invalid/x", "https://other.invalid/y", "HTTP://other.invalid/Z", "http://", "javascript:void(0)"
    };
    private static final String[] PAGES = {
        null, "", "<html><base href=\"http://example.invalid/base/\"></html>", "<base href='https://other.invalid/o/'>",
        "<base href=/root/>", "<BASE target=x>", "< base   href = \"http://example.invalid/one/\" ><base href=\"http://example.invalid/two/\">"
    };

    private static void record(String current, String action, String page) {
        Object result = null;
        String error = null;
        try {
            Browser browser = new Capture();
            if (current != null) {
                GetRequest request = new GetRequest(new URL(current));
                if (page != null) request.setHtmlCode(page);
                browser.setRequest(request);
            }
            Form form = new Form();
            form.setMethod(Form.MethodType.POST);
            form.setAction(action);
            browser.createFormRequest(form);
            error = "NotCaptured";
        } catch (Captured e) {
            result = e.url;
        } catch (Throwable e) {
            error = e.getClass().getSimpleName() + (e instanceof NullPointerException ? ":" + e.getMessage() : "");
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(current, action, page, result, error)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String current : CURRENT) for (String action : ACTIONS) for (String page : PAGES) record(current, action, page);
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        String[] schemes = {"http://", "https://", "HTTP://", "Https://"};
        String[] hosts = {"example.invalid", "Example.INVALID", "sub.example.invalid:8080", "u@example.invalid", "other.invalid"};
        String[] segs = {"", "a", "b c", "汉字", "..", ".", "x.php", "[1]", "%41"};
        String[] tails = {"", "?q=1", "?a b", "#f", "?x#y", "&", "?"};
        String[] starts = {"", "/", "//", "?", "&", "#", "./", "../", ":81/", " ", "http://", "https://"};
        for (int i = 0; i < 256; i++) {
            String current = null;
            if (rng.nextInt(5) > 0) {
                StringBuilder b = new StringBuilder(schemes[rng.nextInt(schemes.length)]).append(hosts[rng.nextInt(hosts.length)]);
                int n = rng.nextInt(4);
                for (int j = 0; j < n; j++) b.append('/').append(segs[rng.nextInt(segs.length)]);
                b.append(tails[rng.nextInt(tails.length)]);
                current = b.toString();
            }
            String action = null;
            if (rng.nextInt(6) > 0) {
                StringBuilder a = new StringBuilder(starts[rng.nextInt(starts.length)]);
                if (a.toString().endsWith("://")) a.append(hosts[rng.nextInt(hosts.length)]).append('/');
                int n = rng.nextInt(4);
                for (int j = 0; j < n; j++) {
                    if (j > 0) a.append('/');
                    a.append(segs[rng.nextInt(segs.length)]);
                }
                a.append(tails[rng.nextInt(tails.length)]);
                action = a.toString();
            }
            String page = null;
            if (rng.nextInt(3) > 0) {
                page = "<base href=\"" + schemes[rng.nextInt(schemes.length)] + hosts[rng.nextInt(hosts.length)] + "/b" + rng.nextInt(9) + "/\">";
            }
            record(current, action, page);
        }
    }
}
