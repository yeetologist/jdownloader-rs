import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class PixeldrainCases {
    static int port;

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
        String shaA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        String shaB = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/api/", ex -> {
            String path = ex.getRequestURI().getPath();
            String query = ex.getRequestURI().getQuery();
            if (path.equals("/api/misc/ping")) {
                reply(ex, 200, "text/plain", "pong");
            } else if (path.equals("/api/list/List1")) {
                reply(ex, 200, "application/json",
                    "{\"id\":\"List1\",\"title\":\"Sample Album\",\"files\":["
                    + "{\"id\":\"File0001\",\"name\":\"alpha.bin\",\"size\":1024,\"hash_sha256\":\"" + shaA + "\",\"description\":\"first\"},"
                    + "{\"id\":\"File0002\",\"name\":\"beta.bin\",\"size\":2048,\"hash_sha256\":\"" + shaB + "\"}"
                    + "]}");
            } else if (path.equals("/api/list/ListNoTitle")) {
                reply(ex, 200, "application/json",
                    "{\"id\":\"ListNoTitle\",\"title\":\"\",\"files\":["
                    + "{\"id\":\"File0003\",\"name\":\"gamma.bin\",\"size\":512,\"hash_sha256\":\"" + shaA + "\"}"
                    + "]}");
            } else if (path.equals("/api/list/EmptyList")) {
                reply(ex, 200, "application/json", "{\"id\":\"EmptyList\",\"title\":\"Empty\",\"files\":[]}");
            } else if (path.equals("/api/list/MissingList")) {
                reply(ex, 404, "application/json", "{\"success\":false,\"value\":\"not_found\",\"message\":\"The entity you requested could not be found\"}");
            } else if (path.equals("/api/filesystem/Dir12345") && "stat".equals(query)) {
                reply(ex, 200, "application/json",
                    "{\"path\":[{\"type\":\"dir\",\"path\":\"/Dir12345\",\"name\":\"RootName\"}],"
                    + "\"children\":["
                    + "{\"type\":\"file\",\"path\":\"/Dir12345/one.bin\",\"name\":\"one.bin\",\"file_size\":300,\"sha256_sum\":\"" + shaA + "\"},"
                    + "{\"type\":\"dir\",\"path\":\"/Dir12345/sub\",\"name\":\"sub\"}"
                    + "]}");
            } else if (path.equals("/api/filesystem/Dir12345/solo.bin") && "stat".equals(query)) {
                reply(ex, 200, "application/json",
                    "{\"path\":["
                    + "{\"type\":\"dir\",\"path\":\"/Dir12345\",\"name\":\"RootName\"},"
                    + "{\"type\":\"file\",\"path\":\"/Dir12345/solo.bin\",\"name\":\"solo.bin\",\"file_size\":400,\"sha256_sum\":\"" + shaB + "\"}"
                    + "],\"children\":[]}");
            } else if (path.equals("/api/file/File0001/info")) {
                reply(ex, 200, "application/json",
                    "{\"id\":\"File0001\",\"name\":\"alpha.bin\",\"size\":1024,\"hash_sha256\":\"" + shaA + "\",\"availability\":\"\",\"download_speed_limit\":0}");
            } else if (path.equals("/api/file/FileCap1/info")) {
                reply(ex, 200, "application/json",
                    "{\"id\":\"FileCap1\",\"name\":\"cap.bin\",\"size\":128,\"hash_sha256\":\"" + shaA + "\",\"availability\":\"file_rate_limited_captcha_required\",\"download_speed_limit\":500000}");
            } else if (path.equals("/api/file/FileAbuse/info")) {
                reply(ex, 200, "application/json",
                    "{\"id\":\"FileAbuse\",\"name\":\"bad.bin\",\"size\":128,\"hash_sha256\":\"" + shaA + "\",\"abuse_type\":\"dmca\"}");
            } else if (path.equals("/api/file/FileMiss/info")) {
                reply(ex, 404, "application/json",
                    "{\"success\":false,\"value\":\"not_found\",\"message\":\"The entity you requested could not be found\"}");
            } else {
                reply(ex, 404, "application/json", "{\"success\":false,\"value\":\"not_found\"}");
            }
        });
        s.start();
        port = s.getAddress().getPort();

        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("pixeldrain.com").newInstance(loader);

        java.lang.reflect.Field apiBaseField = host.getClass().getDeclaredField("API_BASE");
        apiBaseField.setAccessible(true);
        ((java.util.concurrent.atomic.AtomicReference<Object>) apiBaseField.get(null)).set("http://127.0.0.1:" + port + "/api");

        java.lang.reflect.Method getMaxChunks = host.getClass().getMethod("getMaxChunks", DownloadLink.class, Account.class);
        java.lang.reflect.Method isLimited = host.getClass().getMethod("isTransferLimitReached", Browser.class, DownloadLink.class, Account.class);

        DownloadLink uLink = new DownloadLink(host, null, "pixeldrain.com", "https://pixeldrain.com/u/File0001", true);
        DownloadLink fsLink = new DownloadLink(host, null, "pixeldrain.com", "https://pixeldrain.com/api/filesystem/Dir12345/one.bin", true);
        System.out.println("RESULT policy domains=" + String.join(",", host.siteSupportedNames())
            + " uLinkID=" + host.getLinkID(uLink)
            + " fsLinkID=" + host.getLinkID(fsLink)
            + " uResume=" + host.isResumeable(uLink, null)
            + " uChunks=" + getMaxChunks.invoke(host, uLink, null)
            + " fsChunks=" + getMaxChunks.invoke(host, fsLink, null)
            + " maxFree=" + host.getMaxSimultanFreeDownloadNum());

        for (String fid : new String[] { "File0001", "FileCap1", "FileAbuse", "FileMiss" }) {
            DownloadLink dl = new DownloadLink(host, null, "pixeldrain.com", "https://pixeldrain.com/u/" + fid, true);
            host.setBrowser(host.createNewBrowserInstance());
            try {
                DownloadLink.AvailableStatus st = host.requestFileInformation(dl);
                System.out.println("RESULT info " + fid + " status=" + st + " name=" + dl.getFinalFileName()
                    + " size=" + dl.getVerifiedFileSize() + " sha256=" + dl.getSha256Hash()
                    + " captcha=" + host.hasCaptcha(dl, null)
                    + " limited=" + isLimited.invoke(host, host.getBrowser(), dl, null));
            } catch (Throwable e) {
                System.out.println("RESULT info " + fid + " error=" + e.getClass().getSimpleName() + ":" + e.getMessage());
            }
        }

        for (String rawUrl : new String[] {
            "https://pixeldrain.com/l/List1",
            "https://pixeldrain.com/l/List1#item=1",
            "https://pixeldrain.com/l/ListNoTitle",
            "https://pixeldrain.com/l/EmptyList",
            "https://pixeldrain.com/l/MissingList",
            "https://pixeldrain.com/d/Dir12345",
            "https://pixeldrain.com/d/Dir12345/solo.bin"
        }) {
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("pixeldrain.com").newInstance(loader);
            java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class);
            try {
                List<DownloadLink> links = (List<DownloadLink>) m.invoke(crawler, new CryptedLink(rawUrl, rawUrl), null);
                for (DownloadLink l : links) {
                    String pkg = l.getFilePackage() == null || l.getFilePackage() == FilePackage.getDefaultFilePackage() ? "-" : l.getFilePackage().getName();
                    String urlOut = l.getPluginPatternMatcher().replace("http://127.0.0.1:" + port, "https://pixeldrain.com");
                    System.out.println("RESULT crawl " + rawUrl + " -> " + urlOut
                        + " name=" + l.getFinalFileName()
                        + " size=" + l.getView().getBytesTotal()
                        + " sha256=" + l.getSha256Hash()
                        + " path=" + l.getRelativeDownloadFolderPath()
                        + " pkg=" + pkg
                        + " content=" + l.getContentUrl());
                }
            } catch (Throwable e) {
                Throwable c = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                System.out.println("RESULT crawl " + rawUrl + " error=" + c.getClass().getSimpleName() + ":" + c.getMessage());
            }
        }
    }
}
