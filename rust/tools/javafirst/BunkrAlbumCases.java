import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.controlling.linkcrawler.CrawledLink;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;

public class BunkrAlbumCases {
    static int port;
    static final List<String> seen = Collections.synchronizedList(new ArrayList<>());

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            String url = request.getURL().toString();
            if (url.matches("https://bunkr\\.(cr|si)/.*")) {
                request.setURL(new URL(url.replaceFirst("^https://[^/]+/", "http://127.0.0.1:" + port + "/")));
            }
            return super.openRequestConnection(request, follow);
        }

        @Override
        public Browser createNewBrowserInstance() {
            return new Local();
        }
    }

    static String grid(String... slugs) {
        StringBuilder sb = new StringBuilder();
        for (String slug : slugs) {
            sb.append("<div class=\"grid-images_box rounded-lg x\"><a href=\"https://bunkr.cr/f/" + slug + "\">x</a><p class=\"theName\">" + slug + "</p></div>\n </div>");
        }
        return sb.toString();
    }

    static String advanced(String... slugs) {
        StringBuilder sb = new StringBuilder("<title>Synthetic | Bunkr</title><script>window.albumFiles = [");
        for (int i = 0; i < slugs.length; i++) {
            sb.append(i == 0 ? "" : ",").append("{slug: \"" + slugs[i] + "\", original: \"" + slugs[i] + ".bin\", name: \"srv-" + slugs[i] + ".bin\", size: 3}");
        }
        return sb.append("];</script>").toString();
    }

    public static void main(String[] args) throws Exception {
        Thread.setDefaultUncaughtExceptionHandler((t, e) -> {
            System.out.println("RESULT uncaught=" + e);
            System.exit(1);
        });
        org.appwork.utils.Application.setApplication(".jd_home");
        Map<String, String> pages = new HashMap<>();
        pages.put("/a/Paged", "<title>Paged | Bunkr</title><span>3 files</span>" + grid("one", "two") + "<a href=\"?page=2\"> » </a>");
        pages.put("/a/Paged?advanced=1", advanced("one", "two", "three"));
        pages.put("/a/Paged?page=2", grid("two", "three"));
        pages.put("/a/Empty", "<title>Empty | Bunkr</title>There are no files in the album");
        pages.put("/a/Empty?advanced=1", "<title>Empty | Bunkr</title><script>window.albumFiles = [];</script>There are no files in the album");
        pages.put("/a/NoJson", "<title>NoJson | Bunkr</title>" + grid("solo"));
        pages.put("/a/NoJson?advanced=1", "<title>NoJson | Bunkr</title>" + grid("solo"));
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/", ex -> {
            String key = ex.getRequestURI().toString();
            seen.add(key);
            String body = pages.get(key);
            byte[] b = (body == null ? "missing" : body).getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().add("Content-Type", "text/html");
            ex.sendResponseHeaders(body == null ? 404 : 200, b.length);
            ex.getResponseBody().write(b);
            ex.close();
        });
        s.start();
        port = s.getAddress().getPort();
        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        for (String album : new String[] { "Paged", "Empty", "NoJson" }) {
            seen.clear();
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("bunkr.si").newInstance(loader);
            crawler.setBrowser(new Local());
            String url = "https://bunkr.cr/a/" + album;
            crawler.setCurrentLink(new CrawledLink(url));
            List<String> out = new ArrayList<>();
            try {
                java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class);
                for (DownloadLink l : (List<DownloadLink>) m.invoke(crawler, new CryptedLink(url, url), null)) {
                    out.add(l.getPluginPatternMatcher().replaceFirst("^https?://[^/]+", "") + "=" + l.getName());
                }
            } catch (Throwable e) {
                Throwable c = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                out.add("error=" + c.getClass().getSimpleName() + (c instanceof PluginException ? ":" + ((PluginException) c).getLinkStatus() : ""));
            }
            System.out.println("RESULT " + album + " links=" + out + " requests=" + seen);
        }
        System.exit(0);
    }
}
