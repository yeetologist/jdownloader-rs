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
import jd.plugins.decrypter.Keep2ShareCcDecrypter;
import jd.plugins.hoster.K2SApi;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class K2sCases {
    static int port;
    static String nextErrorBody = null;
    static int nextErrorCode = 200;

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            URL u = request.getURL();
            String h = u.getHost().toLowerCase(Locale.ROOT);
            if (h.equals("k2s.cc") || h.endsWith(".k2s.cc") || h.equals("keep2share.cc") || h.equals("k2share.cc") || h.equals("keep2s.cc") || h.equals("keep2.cc")) {
                String file = u.getFile();
                request.setURL(new URL("http://127.0.0.1:" + port + (file.isEmpty() ? "/" : file)));
            }
            return super.openRequestConnection(request, follow);
        }

        @Override
        public Browser createNewBrowserInstance() {
            Local b = new Local();
            b.addAllowedResponseCodes(new int[] { 400, 401, 403, 406, 429, 503, 520, 522 });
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
        String body = new String(ex.getRequestBody().readAllBytes(), StandardCharsets.UTF_8);
        if (nextErrorBody != null) {
            int c = nextErrorCode;
            String b = nextErrorBody;
            nextErrorBody = null;
            nextErrorCode = 200;
            reply(ex, c, b);
            return;
        }
        if (path.equals("/api/v2/getfilestatus")) {
            if (body.contains("aaa1111111111")) {
                reply(ex, 200, "{\"status\":\"success\",\"code\":200,\"name\":\"sample.bin\",\"is_available\":true,\"size\":12345,\"md5\":\"0123456789abcdef0123456789abcdef\",\"access\":\"public\"}");
                return;
            }
            if (body.contains("bbb2222222222")) {
                reply(ex, 200, "{\"status\":\"success\",\"code\":200,\"name\":\"prem.bin\",\"is_available\":true,\"size\":99999,\"access\":\"premium\"}");
                return;
            }
            if (body.contains("ccc3333333333")) {
                reply(ex, 403, "{\"message\":\"You are not authorized for this action\",\"status\":\"error\",\"code\":403,\"errorCode\":10}");
                return;
            }
            if (body.contains("ddd4444444444")) {
                reply(ex, 200, "{\"status\":\"success\",\"code\":200,\"name\":\"gone.bin\",\"is_available\":false,\"size\":10}");
                return;
            }
            if (body.contains("Spec-Id_123456")) {
                reply(ex, 200, "{\"status\":\"success\",\"code\":200,\"id\":\"eee5555555555\",\"name\":\"alias.bin\",\"is_available\":true,\"size\":42,\"access\":\"public\"}");
                return;
            }
            if (body.contains("fff6666666666")) {
                reply(ex, 200, "{\"status\":\"success\",\"code\":200,\"name\":\"afolder\",\"is_available\":true,\"is_folder\":true,\"files\":[]}");
                return;
            }
            if (body.contains("bad400id00001")) {
                reply(ex, 400, "{\"status\":\"error\",\"code\":400,\"message\":\"Invalid id\"}");
                return;
            }
        }
        reply(ex, 404, "{\"status\":\"error\",\"code\":404}");
    }

    public static void main(String[] args) throws Exception {
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        port = s.getAddress().getPort();
        s.createContext("/", K2sCases::handle);
        s.start();
        try {
            PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
            PluginForHost k2s = HostPluginController.getInstance().get("k2s.cc").newInstance(loader);
            PluginForHost fb = HostPluginController.getInstance().get("fileboom.me").newInstance(loader);
            PluginForHost tz = HostPluginController.getInstance().get("tezfiles.com").newInstance(loader);

            DownloadLink sample = new DownloadLink(k2s, null, "k2s.cc", "https://keep2share.cc/f/AAA1111111111/demo.bin", true);
            System.out.println("RESULT policy k2s.api=" + findMethod(k2s.getClass(), "getInternalAPIDomain").invoke(k2s)
                + " rewrite.keep2=" + k2s.rewriteHost("keep2.cc")
                + " resume=" + k2s.isResumeable(sample, null)
                + " chunks=" + findMethod(k2s.getClass(), "getMaxChunks", Account.class).invoke(k2s, (Object) null)
                + " sim=" + k2s.getMaxSimultanFreeDownloadNum()
                + " https=" + findMethod(k2s.getClass(), "enforcesHTTPS").invoke(k2s));
            System.out.println("RESULT family_compare fileboom.api=" + findMethod(fb.getClass(), "getInternalAPIDomain").invoke(fb)
                + " fileboom.https=" + findMethod(fb.getClass(), "enforcesHTTPS").invoke(fb)
                + " tezfiles.api=" + findMethod(tz.getClass(), "getInternalAPIDomain").invoke(tz)
                + " tezfiles.https=" + findMethod(tz.getClass(), "enforcesHTTPS").invoke(tz));

            Pattern hp = HostPluginController.getInstance().get("k2s.cc").getPattern();
            Pattern cp = CrawlerPluginController.getInstance().get("k2s.cc").getPattern();
            String[] urls = {
                "https://k2s.cc/file/aaa1111111111",
                "https://keep2share.cc/f/AAA1111111111/name.bin",
                "https://www.k2share.cc/preview/info/Spec-Id_123456?site=ref.test",
                "https://keep2.cc/folder/fold111111111",
                "https://k2s.cc/folder/info/FOLD111111111",
                "https://k2s.cc/file/short12",
                "https://k2s.cc.evil.test/file/aaa1111111111"
            };
            for (String u : urls) {
                DownloadLink d = new DownloadLink(k2s, null, "k2s.cc", u, true);
                System.out.println("RESULT match " + u + " host=" + hp.matcher(u).matches()
                    + " crawl=" + cp.matcher(u).matches() + " id=" + k2s.getLinkID(d)
                    + " ref=" + K2SApi.getRefererFromURL(u));
            }
            System.out.println("RESULT fixid normal=" + Keep2ShareCcDecrypter.fixContentID("AAA1111111111")
                + " special=" + Keep2ShareCcDecrypter.fixContentID("Spec-Id_123456"));

            Method singleCheck = findMethod(k2s.getClass(), "requestFileInformationViaSingleLinkcheck_GetfilestatusAPICall", DownloadLink.class);
            String[] checkIds = { "aaa1111111111", "bbb2222222222", "ccc3333333333", "ddd4444444444", "Spec-Id_123456", "fff6666666666", "bad400id00001" };
            for (String id : checkIds) {
                Local br = new Local();
                br.addAllowedResponseCodes(new int[] { 400, 401, 403, 406, 429, 503, 520, 522 });
                k2s.setBrowser(br);
                DownloadLink d = new DownloadLink(k2s, null, "k2s.cc", "https://k2s.cc/file/" + id, true);
                try {
                    Object st = singleCheck.invoke(k2s, d);
                    System.out.println("RESULT single " + id + " ret=" + st + " avail=" + d.getAvailableStatus()
                        + " name=" + d.getName() + " size=" + d.getVerifiedFileSize()
                        + " md5=" + d.getMD5Hash() + " access=" + d.getStringProperty("access")
                        + " linkid=" + k2s.getLinkID(d));
                } catch (InvocationTargetException ite) {
                    Throwable t = ite.getCause();
                    String detail = t instanceof PluginException ? ("status=" + ((PluginException) t).getLinkStatus()) : t.getClass().getSimpleName();
                    System.out.println("RESULT single " + id + " err=" + t.getClass().getSimpleName() + " " + detail);
                }
            }

            Method handleErr = findMethod(k2s.getClass(), "handleErrorsAPI", Account.class, DownloadLink.class, Browser.class);
            String[][] errCases = {
                { "code1", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":1,\"message\":\"limit\"}" },
                { "code2", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":2,\"message\":\"traffic\"}" },
                { "code3", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":3,\"message\":\"too big\"}" },
                { "code7", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":7,\"message\":\"premium\"}" },
                { "code8", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":8,\"message\":\"private\"}" },
                { "code20", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":20,\"message\":\"not found\"}" },
                { "code31", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":31,\"message\":\"bad captcha\"}" },
                { "sub5", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":42,\"errors\":[{\"code\":5,\"timeRemaining\":\"120.000000\"}]}" },
                { "sub7", "406", "{\"status\":\"error\",\"code\":406,\"errorCode\":42,\"errors\":[{\"code\":7}]}" },
                { "http429", "429", "rate limited" }
            };
            for (String[] ec : errCases) {
                Local br = new Local();
                br.addAllowedResponseCodes(new int[] { 400, 401, 403, 406, 429, 503, 520, 522 });
                nextErrorCode = Integer.parseInt(ec[1]);
                nextErrorBody = ec[2];
                br.postPageRaw("https://k2s.cc/api/v2/geturl", "{}");
                try {
                    handleErr.invoke(k2s, null, sample, br);
                    System.out.println("RESULT err " + ec[0] + " ok");
                } catch (InvocationTargetException ite) {
                    Throwable t = ite.getCause();
                    String detail = t instanceof PluginException ? ("status=" + ((PluginException) t).getLinkStatus() + " value=" + ((PluginException) t).getValue()) : t.getClass().getSimpleName();
                    System.out.println("RESULT err " + ec[0] + " " + t.getClass().getSimpleName() + " " + detail);
                }
            }
        } finally {
            s.stop(0);
        }
    }
}
