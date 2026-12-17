import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class DirectCases {
    static void reply(HttpExchange ex, String type, String disposition, String body, List<String> seen) throws java.io.IOException {
        seen.add(ex.getRequestMethod() + " " + ex.getRequestURI().getPath());
        byte[] b = body.getBytes(StandardCharsets.UTF_8);
        ex.getResponseHeaders().add("Content-Type", type);
        if (disposition != null) ex.getResponseHeaders().add("Content-Disposition", disposition);
        boolean head = ex.getRequestMethod().equals("HEAD");
        ex.sendResponseHeaders(200, head ? -1 : b.length);
        if (!head) ex.getResponseBody().write(b);
        ex.close();
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        List<String> seen = Collections.synchronizedList(new ArrayList<>());
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        String base = "http://127.0.0.1:";
        s.createContext("/plain.zip", ex -> reply(ex, "text/html", null, "<html>offline</html>", seen));
        s.createContext("/attachment.html", ex -> reply(ex, "text/html", "attachment; filename=\"page.html\"", "<html>page</html>", seen));
        s.createContext("/error.json", ex -> reply(ex, "application/json", null, "{\"error\":\"gone\"}", seen));
        s.createContext("/binary.zip", ex -> reply(ex, "application/zip", null, "PK", seen));
        s.createContext("/real.zip", ex -> reply(ex, "application/zip", null, "PK", seen));
        s.createContext("/leaf.bin", ex -> reply(ex, "application/octet-stream", "attachment; filename=\"header.bin\"", "PK", seen));
        s.createContext("/", ex -> reply(ex, "application/octet-stream", "attachment; filename*=UTF-8''r%C3%A9sum%C3%A9.pdf", "PK", seen));
        s.start();
        int port = s.getAddress().getPort();
        String root = base + port;
        s.createContext("/refresh.zip", ex -> reply(ex, "text/html", null, "<html><meta http-equiv=\"refresh\" content=\"0; url=" + root + "/real.zip\"></html>", seen));
        s.createContext("/embedded.zip", ex -> reply(ex, "text/html", null, "<html><a href=\"" + root + "/real.zip\">download</a></html>", seen));
        for (String path : new String[] { "/plain.zip", "/attachment.html", "/error.json", "/binary.zip", "/refresh.zip", "/embedded.zip", "/leaf.bin", "/" }) {
            seen.clear();
            PluginForHost plugin = HostPluginController.getInstance().get("DirectHTTP").newInstance(PluginClassLoader.getInstance().getChild());
            plugin.setBrowser(new Browser());
            DownloadLink link = new DownloadLink(plugin, path.substring(1), "DirectHTTP", root + path, true);
            String outcome;
            try {
                outcome = "available=" + plugin.requestFileInformation(link);
            } catch (PluginException e) {
                outcome = "status=" + e.getLinkStatus();
            }
            String target = link.getPluginPatternMatcher().replace(root, "");
            System.out.println("RESULT " + path + " " + outcome + " name=" + link.getName() + " target=" + target + " requests=" + seen);
        }
        System.exit(0);
    }
}
