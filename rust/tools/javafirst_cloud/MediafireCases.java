import java.io.*;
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

public class MediafireCases {
    static int port;

    static Browser loopbackBrowser() {
        return new Browser() {
            @Override
            public Browser cloneBrowser() {
                Browser b = loopbackBrowser();
                b.setFollowRedirects(this.isFollowingRedirects());
                b.setAllowedResponseCodes(this.getAllowedResponseCodes());
                return b;
            }

            @Override
            public URLConnectionAdapter openRequestConnection(Request request, boolean followRedirects) throws IOException {
                String orig = request.getUrl();
                if (orig != null && (orig.startsWith("https://www.mediafire.com/")
                        || orig.startsWith("https://mediafire.com/")
                        || orig.startsWith("https://mfi.re/"))) {
                    URL u = new URL(orig);
                    String local = "http://127.0.0.1:" + port + u.getFile();
                    request.setURL(new URL(local));
                }
                return super.openRequestConnection(request, followRedirects);
            }
        };
    }

    static void reply(HttpExchange ex, int status, String contentType, String body) throws IOException {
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
        String shaA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/", ex -> {
            String path = ex.getRequestURI().getPath();
            String query = ex.getRequestURI().getQuery();
            if (query == null) query = "";
            if (path.equals("/api/1.5/file/get_info.php")) {
                if (query.contains("quick_key=synthfile000001")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"file_info\":{\"quickkey\":\"synthfile000001\",\"filename\":\"alpha.bin\",\"size\":\"2048\",\"hash\":\"" + shaA + "\",\"privacy\":\"public\",\"password_protected\":\"no\"}}}");
                } else if (query.contains("quick_key=synthpriv000001")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"file_info\":{\"quickkey\":\"synthpriv000001\",\"filename\":\"priv.bin\",\"size\":\"1024\",\"privacy\":\"private\",\"password_protected\":\"no\"}}}");
                } else if (query.contains("quick_key=synthdel0000001")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"file_info\":{\"quickkey\":\"synthdel0000001\",\"filename\":\"del.bin\",\"size\":\"512\",\"privacy\":\"public\",\"delete_date\":\"2025-01-01 00:00:00\"}}}");
                } else {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Error\",\"error\":110,\"message\":\"Unknown or invalid QuickKey\"}}");
                }
            } else if (path.equals("/api/1.5/folder/get_info.php")) {
                if (query.contains("folder_key=rootmf1234567")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"folder_info\":{\"name\":\"MFRoot\",\"file_count\":\"2\",\"folder_count\":\"1\"}}}");
                } else if (query.contains("folder_key=emptymf123456")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"folder_info\":{\"name\":\"EmptyMF\",\"file_count\":\"0\",\"folder_count\":\"0\"}}}");
                } else {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Error\",\"error\":114,\"message\":\"Invalid folder\"}}");
                }
            } else if (path.equals("/api/1.5/folder/get_content.php")) {
                if (query.contains("content_type=folders")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"folder_content\":{\"more_chunks\":\"no\",\"folders\":[{\"folderkey\":\"submf12345678\",\"name\":\"SubMF\"}]}}}");
                } else if (query.contains("chunk=2")) {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"folder_content\":{\"more_chunks\":\"no\",\"files\":[{\"quickkey\":\"synthfile000002\",\"filename\":\"beta.bin\",\"size\":\"512\",\"privacy\":\"public\",\"password_protected\":\"yes\"}]}}}");
                } else {
                    reply(ex, 200, "application/json",
                        "{\"response\":{\"result\":\"Success\",\"folder_content\":{\"more_chunks\":\"yes\",\"files\":[{\"quickkey\":\"synthfile000001\",\"filename\":\"alpha.bin\",\"size\":\"2048\",\"hash\":\"" + shaA + "\",\"privacy\":\"public\",\"password_protected\":\"no\"}]}}}");
                }
            } else {
                reply(ex, 404, "text/html", "<html>404</html>");
            }
        });
        s.start();
        port = s.getAddress().getPort();

        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("mediafire.com").newInstance(loader);

        java.lang.reflect.Method getMaxChunks = host.getClass().getMethod("getMaxChunks", Account.class);
        DownloadLink f1 = new DownloadLink(host, null, "mediafire.com", "https://www.mediafire.com/file/synthfile000001/alpha.bin", true);
        DownloadLink f2 = new DownloadLink(host, null, "mediafire.com", "https://mfi.re/file/synthfile000001/other.bin", true);
        System.out.println("RESULT policy domains=" + String.join(",", host.siteSupportedNames())
            + " f1LinkID=" + host.getLinkID(f1)
            + " f2LinkID=" + host.getLinkID(f2)
            + " resume=" + host.isResumeable(f1, null)
            + " chunks=" + getMaxChunks.invoke(host, new Object[] { null })
            + " maxFree=" + host.getMaxSimultanFreeDownloadNum());

        for (String fid : new String[] { "synthfile000001", "synthpriv000001", "synthdel0000001", "synthmiss000001" }) {
            DownloadLink dl = new DownloadLink(host, null, "mediafire.com", "https://www.mediafire.com/file/" + fid, true);
            host.setBrowser(loopbackBrowser());
            try {
                DownloadLink.AvailableStatus st = host.requestFileInformation(dl);
                System.out.println("RESULT info " + fid + " status=" + st
                    + " name=" + dl.getFinalFileName()
                    + " size=" + dl.getVerifiedFileSize()
                    + " sha256=" + dl.getSha256Hash()
                    + " priv=" + dl.hasProperty("privatefile"));
            } catch (Throwable e) {
                System.out.println("RESULT info " + fid + " error=" + e.getClass().getSimpleName() + ":" + e.getMessage());
            }
        }

        for (String rawUrl : new String[] {
            "https://www.mediafire.com/folder/rootmf1234567/MFRoot",
            "https://www.mediafire.com/folder/emptymf123456",
            "https://www.mediafire.com/folder/missmf1234567",
            "https://www.mediafire.com/folder/synthfile000001,submf12345678/shared"
        }) {
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("mediafire.com").newInstance(loader);
            crawler.setBrowser(loopbackBrowser());
            java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class);
            try {
                List<DownloadLink> links = (List<DownloadLink>) m.invoke(crawler, new CryptedLink(rawUrl, rawUrl), null);
                for (DownloadLink l : links) {
                    System.out.println("RESULT crawl " + rawUrl + " -> " + l.getPluginPatternMatcher()
                        + " name=" + l.getFinalFileName()
                        + " size=" + l.getView().getBytesTotal()
                        + " path=" + l.getRelativeDownloadFolderPath()
                        + " pw=" + l.isPasswordProtected());
                }
            } catch (Throwable e) {
                Throwable c = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                System.out.println("RESULT crawl " + rawUrl + " error=" + c.getClass().getSimpleName() + ":" + c.getMessage());
            }
        }
    }
}
