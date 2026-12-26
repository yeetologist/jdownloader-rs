import java.lang.reflect.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.regex.Pattern;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class TurbobitCases {
    static int port;
    static String nextBody = null;
    static int nextCode = 200;

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            URL u = request.getURL();
            String h = u.getHost().toLowerCase(Locale.ROOT);
            if (h.equals("turbobit.net") || h.endsWith(".turbobit.net") || h.equals("turbo.to") || h.equals("turb.cc")) {
                String file = u.getFile();
                request.setURL(new URL("http://127.0.0.1:" + port + (file.isEmpty() ? "/" : file)));
            }
            return super.openRequestConnection(request, follow);
        }

        @Override
        public Browser createNewBrowserInstance() {
            Local b = new Local();
            b.setAllowedResponseCodes(400);
            b.setFollowRedirects(true);
            return b;
        }
    }

    static Method findMethod(Class<?> cls, String name, Class<?>... params) throws NoSuchMethodException {
        for (Class<?> c = cls; c != null; c = c.getSuperclass()) {
            try {
                Method m = c.getDeclaredMethod(name, params);
                m.setAccessible(true);
                return m;
            } catch (NoSuchMethodException ignored) {
            }
        }
        throw new NoSuchMethodException(name);
    }

    static void reply(HttpExchange ex, int code, String body) throws java.io.IOException {
        byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
        ex.getResponseHeaders().set("Content-Type", "application/json; charset=utf-8");
        ex.sendResponseHeaders(code, bytes.length);
        ex.getResponseBody().write(bytes);
        ex.close();
    }

    static void handle(HttpExchange ex) throws java.io.IOException {
        String path = ex.getRequestURI().getRawPath();
        String query = ex.getRequestURI().getRawQuery();
        String body = new String(ex.getRequestBody().readAllBytes(), StandardCharsets.UTF_8);
        if (nextBody != null) {
            int c = nextCode;
            String b = nextBody;
            nextBody = null;
            nextCode = 200;
            reply(ex, c, b);
            return;
        }
        if (path.equals("/api/download/info")) {
            if (body.contains("AbCdEf123456")) {
                reply(ex, 200, "{\"file\":{\"id\":\"AbCdEf123456\",\"name\":\"demo.bin\",\"size\":4096},\"premiumOnlyDownload\":false,\"freeDownloadSize\":1048576}");
                return;
            }
            if (body.contains("GoneFile0000")) {
                reply(ex, 400, "{\"error_name\":\"file_is_not_available_for_download\",\"data\":[]}");
                return;
            }
        }
        if (path.equals("/downloadfolder/gridFile")) {
            if (query != null && query.contains("rootId=12345")) {
                reply(ex, 200, "{\"total\":1,\"records\":2,\"userdata\":{\"path\":[{\"name\":\"DemoFolder\"}]},\"rows\":["
                    + "{\"id\":\"AbCdEf123456\",\"cell\":[\"1\",\"f\",\"<a target='_blank' href='/AbCdEf123456.html'>demo.bin</a>\",\"4 KB\"]},"
                    + "{\"id\":\"67890\",\"cell\":[\"2\",\"d\",\"SubDir\",\"\"]}"
                    + "]}");
                return;
            }
            if (query != null && query.contains("rootId=99999")) {
                reply(ex, 200, "{\"total\":1,\"records\":0,\"userdata\":{\"path\":[{\"name\":\"EmptyDir\"}]},\"rows\":[]}");
                return;
            }
            reply(ex, 404, "{}");
            return;
        }
        reply(ex, 404, "{}");
    }

    public static void main(String[] args) throws Exception {
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        port = s.getAddress().getPort();
        s.createContext("/", TurbobitCases::handle);
        s.start();
        try {
            PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
            PluginForHost tb = HostPluginController.getInstance().get("turbobit.net").newInstance(loader);
            PluginForHost hf = HostPluginController.getInstance().get("hitfile.net").newInstance(loader);

            System.out.println("RESULT policy turbobit.wait=" + findMethod(tb.getClass(), "minimum_pre_download_waittime_seconds").invoke(tb)
                + " html_end=" + findMethod(tb.getClass(), "downloadurls_need_html_ending").invoke(tb)
                + " sim=" + tb.getMaxSimultanFreeDownloadNum()
                + " domains=" + jd.plugins.hoster.TurboBitNet.domains.length);
            System.out.println("RESULT family_compare hitfile.wait=" + findMethod(hf.getClass(), "minimum_pre_download_waittime_seconds").invoke(hf)
                + " hitfile.html_end=" + findMethod(hf.getClass(), "downloadurls_need_html_ending").invoke(hf)
                + " hitfile.domains=" + jd.plugins.hoster.HitFileNet.domains.length);

            Pattern hp = HostPluginController.getInstance().get("turbobit.net").getPattern();
            Pattern cp = CrawlerPluginController.getInstance().get("turbobit.net").getPattern();
            String[] urls = {
                "https://turbobit.net/AbCdEf123456.html",
                "https://turbobit.net/abcdef123456.html",
                "https://www.turbo.to/AbCdEf123456/demo.zip.html",
                "https://turb.cc/download/free/abcdef123456",
                "https://turbobit.net/download/redirect/Tok123/abcdef123456",
                "https://turbobit.net/download/folder/12345",
                "https://turbobit.net.evil.test/AbCdEf123456.html"
            };
            for (String u : urls) {
                DownloadLink d = new DownloadLink(tb, null, "turbobit.net", u, true);
                System.out.println("RESULT match " + u + " host=" + hp.matcher(u).matches()
                    + " crawl=" + cp.matcher(u).matches() + " id=" + tb.getLinkID(d));
            }

            Method v2Info = findMethod(tb.getClass(), "requestFileInformation_WebsiteV2", DownloadLink.class, Account.class);
            tb.setBrowser(new Local());
            DownloadLink infoLink = new DownloadLink(tb, null, "turbobit.net", "https://turbobit.net/AbCdEf123456.html", true);
            v2Info.invoke(tb, infoLink, null);
            System.out.println("RESULT info AbCdEf123456 name=" + infoLink.getName() + " size=" + infoLink.getVerifiedFileSize());

            Method md5Method = findMethod(tb.getClass(), "getAndSetMd5Hash", DownloadLink.class, String.class);
            DownloadLink md5Link = new DownloadLink(tb, null, "turbobit.net", "https://turbobit.net/AbCdEf123456.html", true);
            boolean hasMd5 = (Boolean) md5Method.invoke(tb, md5Link, "https://dl.turbobit.net/f?md5=0123456789abcdef0123456789abcdef&x=1");
            System.out.println("RESULT md5 found=" + hasMd5 + " hash=" + (md5Link.getHashInfo() != null ? md5Link.getHashInfo().getHash() : "none"));

            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("turbobit.net").newInstance(loader);
            crawler.setBrowser(new Local());
            ArrayList<DownloadLink> crawled = crawler.decryptIt(new CryptedLink("https://turbobit.net/download/folder/12345"), null);
            System.out.println("RESULT folder 12345 count=" + crawled.size());
            for (DownloadLink item : crawled) {
                System.out.println("RESULT folder_item url=" + item.getPluginPatternMatcher() + " name=" + item.getName()
                    + " size=" + item.getKnownDownloadSize() + " path=" + item.getRelativeDownloadFolderPath());
            }
            ArrayList<DownloadLink> empty = crawler.decryptIt(new CryptedLink("https://turbobit.net/download/folder/99999"), null);
            System.out.println("RESULT folder_empty count=" + empty.size() + " avail=" + (empty.isEmpty() || empty.get(0) == null ? "offline_dummy" : empty.get(0).getAvailableStatus()));

            Method v2Err = findMethod(tb.getClass(), "checkErrorsWebsiteV2", Browser.class, DownloadLink.class, Account.class);
            String[][] errCases = {
                { "not_found", "400", "{\"error_name\":\"file_is_not_available_for_download\",\"data\":[]}" },
                { "captcha", "400", "{\"error_name\":\"invalid_captcha\",\"data\":[]}" },
                { "size_limit", "400", "{\"message\":\"File size is greater than allowed\"}" }
            };
            for (String[] ec : errCases) {
                Local br = new Local();
                br.setAllowedResponseCodes(400);
                nextCode = Integer.parseInt(ec[1]);
                nextBody = ec[2];
                br.postPageRaw("https://app.turbobit.net/api/download/info", "{}");
                try {
                    v2Err.invoke(tb, br, infoLink, null);
                    System.out.println("RESULT err " + ec[0] + " ok");
                } catch (InvocationTargetException ite) {
                    Throwable t = ite.getCause();
                    String detail = t instanceof PluginException ? ("status=" + ((PluginException) t).getLinkStatus()) : t.getClass().getSimpleName();
                    System.out.println("RESULT err " + ec[0] + " " + t.getClass().getSimpleName() + " " + detail);
                }
            }
        } finally {
            s.stop(0);
        }
    }
}
