import java.lang.reflect.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class RapidgatorCases {
    static final String FID_HEX = "0123456789abcdef0123456789abcdef";
    static final String FID_NUM = "987654321";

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
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/", ex -> {
            String path = ex.getRequestURI().getPath();
            if (path.equals("/file/" + FID_HEX)) {
                reply(ex, 200, "text/html; charset=utf-8",
                    "<html><head><title>Download file Fallback.bin</title></head><body>"
                    + "<strong>Downloading :</strong> <a href=\"\">Synth &amp; Demo.zip</a>"
                    + "File size: <strong>12.5 MB</strong>"
                    + "<div>MD5: 0123456789ABCDEF0123456789ABCDEF</div>"
                    + "</body></html>");
            } else if (path.equals("/case/404")) {
                reply(ex, 404, "text/html", "<h1>404 File not found</h1>");
            } else if (path.equals("/case/404body/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<h1>404 File not found</h1>");
            } else if (path.equals("/case/redirected")) {
                reply(ex, 200, "text/html", "<html>home</html>");
            } else if (path.equals("/case/premium/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<div>This file can be downloaded by premium only</div>");
            } else if (path.equals("/case/freesize/" + FID_HEX)) {
                reply(ex, 200, "text/html", "'You can download files up to 500 MB in free mode<");
            } else if (path.equals("/case/subscriber/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<div>The files of this publisher \"Creator\" can be downloaded only by subscribers.</div>");
            } else if (path.equals("/case/paid/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<a href=\"/wallet/BuyFile/id/1\">Buy for 9.99 USD</a>");
            } else if (path.equals("/case/delay/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<div>Delay between downloads must be not less than 45 min<");
            } else if (path.equals("/case/concurrent/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<div>You can`t download more than 1 file at a time in free mode.</div>");
            } else if (path.equals("/case/hourly/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<div>You have reached your hourly downloads limit.</div>");
            } else if (path.equals("/case/storage/" + FID_HEX)) {
                reply(ex, 200, "text/html", "<div id=\"exceeded_storage\">Your storage space is full.</div>");
            } else if (path.equals("/case/range/" + FID_HEX)) {
                reply(ex, 500, "application/json", "{\"error\":\"Unexpected range request\",\"success\":false}");
            } else if (path.equals("/case/denied/" + FID_HEX)) {
                reply(ex, 200, "application/json", "{\"error\":\"Denied by IP\",\"success\":false}");
            } else {
                reply(ex, 404, "text/plain", "missing");
            }
        });
        s.start();
        int port = s.getAddress().getPort();

        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("rapidgator.net").newInstance(loader);

        Method getMaxChunks = host.getClass().getDeclaredMethod("getMaxChunks", DownloadLink.class, Account.class);
        getMaxChunks.setAccessible(true);
        Method getURLFilename = host.getClass().getDeclaredMethod("getURLFilename", DownloadLink.class);
        getURLFilename.setAccessible(true);
        Method handleErrors = host.getClass().getDeclaredMethod(
            "handleErrorsWebsite", Browser.class, DownloadLink.class, Account.class, String.class, boolean.class);
        handleErrors.setAccessible(true);

        Class<?> sizeEnum = Class.forName("jd.plugins.hoster.RapidGatorNet$Size", true, host.getClass().getClassLoader());
        Object sizeFile = Enum.valueOf((Class<Enum>) sizeEnum, "FILE");
        Method parseSize = host.getClass().getDeclaredMethod("parseSize", sizeEnum, String.class);
        parseSize.setAccessible(true);

        DownloadLink hexLink = new DownloadLink(host, null, "rapidgator.net",
            "https://rapidgator.asia/file/" + FID_HEX + "/My%20Demo%20Archive.zip.html?referer=https://evil.test/x", true);
        DownloadLink numLink = new DownloadLink(host, null, "rapidgator.net",
            "https://rg.to/file/" + FID_NUM + "/clip.mp4.html", true);
        DownloadLink bareLink = new DownloadLink(host, null, "rapidgator.net",
            "http://www.rapidgator.net/file/" + FID_HEX, true);

        System.out.println("RESULT policy domains=" + String.join(",", host.siteSupportedNames())
            + " hexLinkID=" + host.getLinkID(hexLink)
            + " bareLinkID=" + host.getLinkID(bareLink)
            + " numLinkID=" + host.getLinkID(numLink)
            + " hexName=" + getURLFilename.invoke(host, hexLink)
            + " numName=" + getURLFilename.invoke(host, numLink)
            + " freeResume=" + host.isResumeable(hexLink, null)
            + " freeChunks=" + getMaxChunks.invoke(host, hexLink, null)
            + " hasCaptcha=" + host.hasCaptcha(hexLink, null)
            + " maxFree=" + host.getMaxSimultanFreeDownloadNum());

        for (String sz : new String[] { "1024 B", "2.5 KB", "10.50 MB", "12.5 MB", "1.5 GB", "2 TB" }) {
            System.out.println("RESULT size " + sz + " -> " + parseSize.invoke(host, sizeFile, sz));
        }

        String[][] cases = new String[][] {
            { "ok", "/file/" + FID_HEX },
            { "404", "/case/404" },
            { "404body", "/case/404body/" + FID_HEX },
            { "redirected", "/case/redirected" },
            { "premium", "/case/premium/" + FID_HEX },
            { "freesize", "/case/freesize/" + FID_HEX },
            { "subscriber", "/case/subscriber/" + FID_HEX },
            { "paid", "/case/paid/" + FID_HEX },
            { "delay", "/case/delay/" + FID_HEX },
            { "concurrent", "/case/concurrent/" + FID_HEX },
            { "hourly", "/case/hourly/" + FID_HEX },
            { "storage", "/case/storage/" + FID_HEX },
            { "range", "/case/range/" + FID_HEX },
            { "denied", "/case/denied/" + FID_HEX },
        };
        for (String[] c : cases) {
            Browser br = host.createNewBrowserInstance();
            br.setAllowedResponseCodes(404, 500);
            br.getPage("http://127.0.0.1:" + port + c[1]);
            try {
                handleErrors.invoke(host, br, hexLink, null, null, true);
                System.out.println("RESULT err " + c[0] + " -> OK");
            } catch (InvocationTargetException e) {
                Throwable cause = e.getCause();
                if (cause instanceof PluginException) {
                    PluginException pe = (PluginException) cause;
                    System.out.println("RESULT err " + c[0] + " -> " + cause.getClass().getSimpleName()
                        + ":" + pe.getLinkStatus() + ":" + pe.getValue());
                } else {
                    System.out.println("RESULT err " + c[0] + " -> " + cause.getClass().getSimpleName()
                        + ":" + cause.getMessage());
                }
            }
        }
    }
}
