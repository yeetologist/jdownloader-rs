import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.atomic.*;
import com.sun.net.httpserver.*;
import jd.controlling.linkcrawler.CrawledLink;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class GofileCrawlCases {
    static int port;

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            String url = request.getURL().toString();
            if (url.startsWith("https://api.gofile.io/")) {
                request.setURL(new URL(url.replace("https://api.gofile.io/", "http://127.0.0.1:" + port + "/")));
            }
            return super.openRequestConnection(request, follow);
        }

        @Override
        public Browser createNewBrowserInstance() {
            return new Local();
        }
    }

    static String file(String id, String name) {
        return "\"" + id + "\":{\"type\":\"file\",\"id\":\"" + id + "\",\"name\":\"" + name + "\",\"size\":3,\"md5\":\"900150983cd24fb0d6963f7d28e17f72\",\"link\":\"https://store1.gofile.io/download/web/" + id + "/" + name + "\"}";
    }

    static String sub(String code, String name) {
        return "\"" + code + "\":{\"type\":\"folder\",\"code\":\"" + code + "\",\"name\":\"" + name + "\"}";
    }

    static String folder(String code, String name, String description, String... children) {
        return "{\"status\":\"ok\",\"data\":{\"type\":\"folder\",\"canAccess\":true,\"code\":\"" + code + "\",\"name\":\"" + name + "\"" + (description == null ? "" : ",\"description\":\"" + description + "\"") + ",\"children\":{" + String.join(",", children) + "}}}";
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        Map<String, String> api = new HashMap<>();
        api.put("Loose", folder("Loose", "Loose", "only file", file("l1", "solo.bin")));
        api.put("Root", folder("Root", "Album", "root notes", file("r1", "a.bin"), sub("SubA", "Disc 1"), sub("SubB", "Disc 2")));
        api.put("SubA", folder("SubA", "Disc 1", null, file("a1", "track.bin")));
        api.put("SubB", folder("SubB", "Disc 2", null, file("b1", "track.bin"), sub("Root", "Album")));
        api.put("Single", folder("Single", "Single", null, sub("Inner", "Inner")));
        api.put("Inner", folder("Inner", "Inner", null, file("i1", "x.bin")));
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/contents/", ex -> {
            String code = ex.getRequestURI().getPath().substring("/contents/".length());
            byte[] b = api.getOrDefault(code, "{\"status\":\"error-notFound\",\"data\":{}}").getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().add("Content-Type", "application/json");
            ex.sendResponseHeaders(200, b.length);
            ex.getResponseBody().write(b);
            ex.close();
        });
        s.start();
        port = s.getAddress().getPort();
        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("gofile.io").newInstance(loader);
        java.lang.reflect.Field token = host.getClass().getDeclaredField("GUEST_TOKEN");
        token.setAccessible(true);
        ((AtomicReference<String>) token.get(null)).set("synthetictoken");
        java.lang.reflect.Field stamp = host.getClass().getDeclaredField("GUEST_TOKEN_TIMESTAMP");
        stamp.setAccessible(true);
        ((AtomicLong) stamp.get(null)).set(org.appwork.utils.Time.systemIndependentCurrentJVMTimeMillis());
        for (String[] start : new String[][] { { "Loose", null }, { "Root", null }, { "SubA", "Album" }, { "Single", null }, { "Inner", "Single" } }) {
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("gofile.io").newInstance(loader);
            crawler.setBrowser(new Local());
            String url = "https://gofile.io/d/" + start[0];
            CrawledLink current = new CrawledLink(url);
            if (start[1] != null) {
                DownloadLink parent = new DownloadLink(null, null, "gofile.io", url, true);
                parent.setRelativeDownloadFolderPath(start[1]);
                current.setDownloadLink(parent);
            }
            crawler.setCurrentLink(current);
            List<String> out = new ArrayList<>();
            try {
                java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class, Account.class);
                for (DownloadLink l : (List<DownloadLink>) m.invoke(crawler, new CryptedLink(url, url), null, null)) {
                    String pkg = l.getFilePackage() == null || l.getFilePackage() == FilePackage.getDefaultFilePackage() ? "-" : l.getFilePackage().getName() + "|" + l.getFilePackage().getComment();
                    out.add(l.getPluginPatternMatcher().replace("https://gofile.io", "") + " name=" + l.getName() + " path=" + l.getRelativeDownloadFolderPath() + " package=" + pkg + " comment=" + l.getComment());
                }
            } catch (Throwable e) {
                Throwable c = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                out.add("error=" + c.getClass().getSimpleName() + ":" + c.getMessage());
            }
            Collections.sort(out);
            for (String line : out) {
                System.out.println("RESULT " + start[0] + " parent=" + start[1] + " " + line);
            }
        }
        System.exit(0);
    }
}
