import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class FilesterCases {
    static int port;

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            String url = request.getURL().toString();
            for (String host : new String[] { "filester.me", "filester.si", "filester.sh", "filester.gg" }) {
                String prefix = "https://" + host + "/";
                if (url.startsWith(prefix)) {
                    request.setURL(new URL("http://127.0.0.1:" + port + "/" + url.substring(prefix.length())));
                    break;
                }
            }
            return super.openRequestConnection(request, follow);
        }

        @Override
        public Browser createNewBrowserInstance() {
            Local b = new Local();
            b.setFollowRedirects(true);
            return b;
        }
    }

    static void reply(HttpExchange ex, int status, String contentType, String body) throws java.io.IOException {
        byte[] b = body.getBytes(StandardCharsets.UTF_8);
        ex.getResponseHeaders().add("Content-Type", contentType);
        ex.sendResponseHeaders(status, b.length);
        ex.getResponseBody().write(b);
        ex.close();
    }

    public static void main(String[] args) throws Exception {
        try {
            run();
        } finally {
            System.exit(0);
        }
    }

    static void run() throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        String sha = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/", ex -> {
            String path = ex.getRequestURI().getPath();
            String query = ex.getRequestURI().getQuery();
            if (path.equals("/d/Abc1234")) {
                reply(ex, 200, "text/html",
                    "<html><script>window.fileName = \"demo.bin\";</script>"
                    + "<span>Size</span><span>2.50 KB</span>"
                    + "<span>SHA-256</span><span>" + sha + "</span></html>");
            } else if (path.equals("/d/Missing1")) {
                reply(ex, 404, "text/html", "Not found");
            } else if (path.equals("/f/0123456789abcdef") && query == null) {
                reply(ex, 200, "text/html",
                    "<html><h1 class=\"folder-title\">My Folder &amp; Files</h1>"
                    + "<div data-name=\"one.bin\" data-size=\"100\" onclick=\"downloadFile('FileOne1')\"></div>"
                    + "<a href=\"/f/fedcba9876543210\">Sub</a>"
                    + "<a href=\"?page=2\">Next</a></html>");
            } else if (path.equals("/f/0123456789abcdef") && "page=2".equals(query)) {
                reply(ex, 200, "text/html",
                    "<html><h1 class=\"folder-title\">My Folder &amp; Files</h1>"
                    + "<div data-name=\"two.bin\" data-size=\"200\" onclick=\"downloadFile('FileTwo2')\"></div>"
                    + "</html>");
            } else if (path.equals("/f/1111111111111111")) {
                reply(ex, 200, "text/html",
                    "<html><h1 class=\"folder-title\">EmptyDir</h1><div class=\"empty-state\">No files</div></html>");
            } else if (path.equals("/f/2222222222222222")) {
                reply(ex, 404, "text/html", "Not found");
            } else {
                reply(ex, 404, "text/html", "Not found");
            }
        });
        s.start();
        port = s.getAddress().getPort();

        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("filester.me").newInstance(loader);
        java.lang.reflect.Method getMaxChunks = host.getClass().getMethod("getMaxChunks", DownloadLink.class, Account.class);

        DownloadLink dLink = new DownloadLink(host, null, "filester.me", "https://filester.me/d/Abc1234", true);
        System.out.println("RESULT policy domains=" + String.join(",", host.siteSupportedNames())
            + " linkID=" + host.getLinkID(dLink)
            + " resume=" + host.isResumeable(dLink, null)
            + " chunks=" + getMaxChunks.invoke(host, dLink, null)
            + " maxFree=" + host.getMaxSimultanFreeDownloadNum());

        for (String fid : new String[] { "Abc1234", "Missing1" }) {
            DownloadLink dl = new DownloadLink(host, null, "filester.me", "https://filester.me/d/" + fid, true);
            host.setBrowser(new Local());
            try {
                DownloadLink.AvailableStatus st = host.requestFileInformation(dl);
                System.out.println("RESULT info " + fid + " status=" + st + " name=" + dl.getFinalFileName()
                    + " size=" + dl.getView().getBytesTotal() + " sha256=" + dl.getSha256Hash());
            } catch (Throwable e) {
                System.out.println("RESULT info " + fid + " error=" + e.getClass().getSimpleName() + ":" + e.getMessage());
            }
        }

        for (String rawUrl : new String[] {
            "https://filester.me/f/0123456789abcdef",
            "https://filester.me/f/1111111111111111",
            "https://filester.me/f/2222222222222222"
        }) {
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("filester.me").newInstance(loader);
            crawler.setBrowser(new Local());
            try {
                java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class);
                List<DownloadLink> links = (List<DownloadLink>) m.invoke(crawler, new CryptedLink(rawUrl, rawUrl), null);
                for (DownloadLink l : links) {
                    String pkg = l.getFilePackage() == null || l.getFilePackage() == FilePackage.getDefaultFilePackage() ? "-" : l.getFilePackage().getName() + "|" + l.getFilePackage().getPackageKey();
                    String urlOut = l.getPluginPatternMatcher().replace("http://127.0.0.1:" + port, "https://filester.me").replace("https://127.0.0.1", "https://filester.me");
                    System.out.println("RESULT crawl " + rawUrl + " -> " + urlOut
                        + " name=" + l.getFinalFileName()
                        + " size=" + l.getVerifiedFileSize()
                        + " path=" + l.getRelativeDownloadFolderPath()
                        + " pkg=" + pkg);
                }
            } catch (Throwable e) {
                Throwable c = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                System.out.println("RESULT crawl " + rawUrl + " error=" + c.getClass().getSimpleName() + ":" + c.getMessage());
            }
        }
    }
}
