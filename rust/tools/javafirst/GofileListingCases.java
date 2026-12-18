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
import org.jdownloader.controlling.linkcrawler.GenericVariants;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class GofileListingCases {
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

    static String name(int i) {
        if (i == 20) {
            return "clip-20.mkv";
        }
        if (i == 21) {
            return "notes-21.zip";
        }
        return String.format("clip-%02d.mp4", i);
    }

    static long size(int i) {
        return 6000000000L + i * 123456789L;
    }

    static String listing() {
        List<String> children = new ArrayList<>();
        for (int i = 1; i <= 21; i++) {
            String id = String.format("f%02d", i);
            children.add("\"" + id + "\":{\"type\":\"file\",\"id\":\"" + id + "\",\"name\":\"" + name(i) + "\",\"size\":" + size(i) + ",\"md5\":\"" + String.format("%032x", i * 0x1111) + "\",\"link\":\"https://store1.gofile.io/download/web/" + id + "/" + name(i) + "\"}");
        }
        return "{\"status\":\"ok\",\"data\":{\"type\":\"folder\",\"canAccess\":true,\"code\":\"Synth21\",\"name\":\"Synthetic Pack 21\",\"children\":{" + String.join(",", children) + "}}}";
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        byte[] body = listing().getBytes(StandardCharsets.UTF_8);
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/contents/", ex -> {
            ex.getResponseHeaders().add("Content-Type", "application/json");
            ex.sendResponseHeaders(200, body.length);
            ex.getResponseBody().write(body);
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
        PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("gofile.io").newInstance(loader);
        crawler.setBrowser(new Local());
        String url = "https://gofile.io/d/Synth21";
        crawler.setCurrentLink(new CrawledLink(url));
        List<String> out = new ArrayList<>();
        long total = 0;
        int online = 0;
        java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class, Account.class);
        List<DownloadLink> links = (List<DownloadLink>) m.invoke(crawler, new CryptedLink(url, url), null, null);
        for (DownloadLink l : links) {
            List<GenericVariants> generic = host.getGenericVariants(l);
            List<String> variants = new ArrayList<>();
            if (generic != null && !generic.isEmpty()) {
                variants.add(GenericVariants.ORIGINAL.name());
                for (GenericVariants v : generic) {
                    variants.add(v.name());
                }
            }
            String pkg = l.getFilePackage() == null || l.getFilePackage() == FilePackage.getDefaultFilePackage() ? "-" : l.getFilePackage().getName();
            total += l.getVerifiedFileSize();
            if (l.getAvailableStatus() == DownloadLink.AvailableStatus.TRUE) {
                online++;
            }
            out.add("name=" + l.getName() + " size=" + l.getVerifiedFileSize() + " md5=" + l.getMD5Hash() + " available=" + l.getAvailableStatus() + " path=" + l.getRelativeDownloadFolderPath() + " package=" + pkg + " variants=" + (variants.isEmpty() ? "-" : String.join(",", variants)) + " active=" + (variants.isEmpty() ? "-" : variants.get(0)));
        }
        Collections.sort(out);
        for (String line : out) {
            System.out.println("RESULT Synth21 " + line);
        }
        System.out.println("RESULT Synth21 total count=" + links.size() + " bytes=" + total + " online=" + online + "/" + links.size());
        System.exit(0);
    }
}
