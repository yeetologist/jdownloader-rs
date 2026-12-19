import java.lang.reflect.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.*;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class VideoCases {
    static int port;
    static Path dir;
    static final byte[] MEDIA_BYTES = new byte[4096];

    static {
        Arrays.fill(MEDIA_BYTES, (byte) 'V');
    }

    static final String[] DOMAINS = { "kvs-demo.com", "streamcash.to", "dood.re", "doodstream.com" };

    static boolean ours(String h) {
        if (h.equals("127.0.0.1")) {
            return true;
        }
        for (String d : DOMAINS) {
            if (h.equals(d) || h.endsWith("." + d)) {
                return true;
            }
        }
        return false;
    }

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            URL u = request.getURL();
            String h = u.getHost().toLowerCase(Locale.ROOT);
            if (ours(h)) {
                String file = u.getFile();
                request.setURL(new URL("http://127.0.0.1:" + port + (file.isEmpty() ? "/" : file)));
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

    static void reply(HttpExchange ex, int status, String type, byte[] body) throws java.io.IOException {
        ex.getResponseHeaders().add("Content-Type", type);
        if ("HEAD".equals(ex.getRequestMethod())) {
            ex.getResponseHeaders().add("Content-Length", String.valueOf(body.length));
            ex.sendResponseHeaders(status, -1);
        } else {
            ex.sendResponseHeaders(status, body.length);
            ex.getResponseBody().write(body);
        }
        ex.close();
    }

    static byte[] fixture(String name) throws java.io.IOException {
        return Files.readAllBytes(dir.resolve(name));
    }

    static void handle(HttpExchange ex) throws java.io.IOException {
        String path = ex.getRequestURI().getRawPath();
        if (path.startsWith("/get_file/") || path.startsWith("/media/")) {
            reply(ex, 200, "video/mp4", MEDIA_BYTES);
            return;
        }
        switch (path) {
            case "/videos/422/crypted-demo/":
            case "/video/422/crypted-demo/":
                reply(ex, 200, "text/html; charset=utf-8", fixture("kvs_crypted.html"));
                return;
            case "/videos/501/plain-demo/":
            case "/video/501/plain-demo/":
                reply(ex, 200, "text/html; charset=utf-8", fixture("kvs_plain.html"));
                return;
            case "/videos/502/trailer-demo/":
                reply(ex, 200, "text/html; charset=utf-8", fixture("kvs_trailer.html"));
                return;
            case "/embed/501/":
            case "/embed/501":
                reply(ex, 200, "text/html; charset=utf-8", fixture("kvs_embed.html"));
                return;
            case "/videos/503/private-clip/":
                reply(ex, 200, "text/html; charset=utf-8", fixture("kvs_private.html"));
                return;
            case "/videos/504/gone-clip/":
                reply(ex, 200, "text/html; charset=utf-8", fixture("kvs_gone.html"));
                return;
            case "/watch/AbCd123456":
                reply(ex, 200, "text/html; charset=utf-8", fixture("sc_watch.html"));
                return;
            case "/watch/Mp4Title12":
                reply(ex, 200, "text/html; charset=utf-8", fixture("sc_mp4title.html"));
                return;
            case "/watch/Proc123456":
                reply(ex, 200, "text/html; charset=utf-8", fixture("sc_processing.html"));
                return;
            case "/watch/NoSrc12345":
                reply(ex, 200, "text/html; charset=utf-8", fixture("sc_nosrc.html"));
                return;
            case "/e/abc123def456":
                reply(ex, 200, "text/html; charset=utf-8", fixture("dood_embed.html"));
                return;
            case "/d/abc123def456":
                reply(ex, 200, "text/html; charset=utf-8", fixture("dood_download.html"));
                return;
            case "/e/offiframe123":
                reply(ex, 200, "text/html; charset=utf-8", fixture("dood_offline_iframe.html"));
                return;
            case "/e/offtitle1234":
                reply(ex, 200, "text/html; charset=utf-8", fixture("dood_offline_title.html"));
                return;
            case "/e/guard1234567":
                reply(ex, 200, "text/html; charset=utf-8", fixture("dood_turnstile.html"));
                return;
            case "/pass_md5/abc123/xyz789":
                reply(ex, 200, "text/plain", fixture("dood_pass.txt"));
                return;
            default:
                reply(ex, 404, "text/html; charset=utf-8", "<html><body>404</body></html>".getBytes(StandardCharsets.UTF_8));
        }
    }

    static PluginForHost hostPlugin(String name) throws Exception {
        var lazy = HostPluginController.getInstance().get(name);
        if (lazy == null) {
            throw new IllegalStateException("missing host plugin " + name);
        }
        PluginForHost p = lazy.newInstance(null, false);
        p.setBrowser(new Local());
        p.getBrowser().setFollowRedirects(true);
        return p;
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
        throw new NoSuchMethodException(cls.getName() + "." + name);
    }

    static Field findField(Class<?> cls, String name) throws NoSuchFieldException {
        for (Class<?> c = cls; c != null; c = c.getSuperclass()) {
            try {
                Field f = c.getDeclaredField(name);
                f.setAccessible(true);
                return f;
            } catch (NoSuchFieldException ignored) {
            }
        }
        throw new NoSuchFieldException(cls.getName() + "." + name);
    }

    static void result(String line) {
        System.out.println("RESULT " + line);
    }

    static String errTag(Throwable t) {
        if (t instanceof InvocationTargetException ite && ite.getCause() != null) {
            t = ite.getCause();
        }
        if (t instanceof AccountRequiredException) {
            return "ERR:ACCOUNT";
        }
        if (t instanceof PluginException pe) {
            return "ERR:" + pe.getLinkStatus() + ":" + pe.getValue();
        }
        return "ERR:" + t.getClass().getSimpleName();
    }

    public static void main(String[] args) throws Exception {
        dir = Path.of(System.getProperty("video.fixtures"));
        HttpServer srv = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        srv.createContext("/", VideoCases::handle);
        srv.start();
        port = srv.getAddress().getPort();
        try {
            HostPluginController.getInstance().init();
            checkPolicies();
            checkPatterns();
            checkKvs();
            checkStreamcash();
            checkDood();
        } finally {
            srv.stop(0);
        }
    }

    static void checkPolicies() throws Exception {
        PluginForHost kvs = hostPlugin("kvs-demo.com");
        DownloadLink kl = new DownloadLink(kvs, "x", "kvs-demo.com", "https://kvs-demo.com/video/422/crypted-demo/", true);
        Object kChunks = findMethod(kvs.getClass(), "getMaxChunks", Account.class).invoke(kvs, (Object) null);
        result("policy kvs-demo.com resume=" + kvs.isResumeable(kl, null)
            + " chunks=" + kChunks
            + " max=" + kvs.getMaxSimultanFreeDownloadNum()
            + " id=" + kvs.getLinkID(kl));

        PluginForHost sc = hostPlugin("streamcash.to");
        DownloadLink sl = new DownloadLink(sc, "x", "streamcash.to", "https://streamcash.to/watch/AbCd123456", true);
        Object sChunks = findMethod(sc.getClass(), "getMaxChunks", DownloadLink.class, Account.class).invoke(sc, sl, null);
        result("policy streamcash.to resume=" + sc.isResumeable(sl, null)
            + " chunks=" + sChunks
            + " max=" + sc.getMaxSimultanFreeDownloadNum()
            + " id=" + sc.getLinkID(sl));

        PluginForHost dd = hostPlugin("dood.re");
        DownloadLink dl = new DownloadLink(dd, "x", "dood.re", "https://dood.re/e/abc123def456", true);
        Object dChunks = findMethod(dd.getClass(), "getMaxChunks", Account.class).invoke(dd, (Object) null);
        Object dMax = findMethod(dd.getClass(), "getMaxSimultaneousFreeAnonymousDownloads").invoke(dd);
        result("policy dood.re resume=" + dd.isResumeable(dl, null)
            + " chunks=" + dChunks
            + " max=" + dMax
            + " id=" + dd.getLinkID(dl));
    }

    static void checkPatterns() throws Exception {
        String[][] cases = {
            { "kvs-demo.com", "https://kvs-demo.com/video/422/crypted-demo/" },
            { "kvs-demo.com", "https://www.kvs-demo.com/videos/422/crypted-demo/" },
            { "kvs-demo.com", "https://kvs-demo.com/en/video/422/crypted-demo/" },
            { "kvs-demo.com", "https://kvs-demo.com/embed/422/" },
            { "kvs-demo.com", "https://kvs-demo.com/videos/only-slug/" },
            { "kvs-demo.com", "https://kvs-demo.com/categories/music/" },
            { "kvs-demo.com", "https://other.example.test/video/422/crypted-demo/" },
            { "streamcash.to", "https://streamcash.to/watch/AbCd123456" },
            { "streamcash.to", "https://www.streamcash.to/embed/AbCd123456" },
            { "streamcash.to", "https://streamcash.to/watch/short" },
            { "streamcash.to", "https://streamcash.to/video/AbCd123456" },
            { "streamcash.to", "https://other.example.test/watch/AbCd123456" },
            { "dood.re", "https://dood.re/e/abc123def456" },
            { "dood.re", "https://www.dood.re/d/abc123def456" },
            { "dood.re", "https://dood.re/e/" },
            { "dood.re", "https://dood.re/v/abc123def456" },
            { "dood.re", "https://other.example.test/e/abc123def456" },
        };
        for (int i = 0; i < cases.length; i++) {
            String host = cases[i][0];
            String url = cases[i][1];
            PluginForHost p = hostPlugin(host);
            boolean ok = p.canHandle(url);
            String id = "-";
            if (ok) {
                DownloadLink l = new DownloadLink(p, "x", host, url, true);
                id = String.valueOf(p.getLinkID(l));
            }
            result("pattern " + i + " " + host + " match=" + ok + " id=" + id);
        }
    }

    static void checkKvs() throws Exception {
        String[][] cases = {
            { "crypted_singular", "https://www.kvs-demo.com/video/422/crypted-demo/" },
            { "crypted_plural", "https://kvs-demo.com/videos/422/crypted-demo/" },
            { "plain", "https://kvs-demo.com/video/501/plain-demo/" },
            { "trailer", "https://kvs-demo.com/videos/502/trailer-demo/" },
            { "embed", "https://kvs-demo.com/embed/501/" },
            { "private", "https://kvs-demo.com/videos/503/private-clip/" },
            { "gone_dmca", "https://kvs-demo.com/videos/504/gone-clip/" },
            { "gone_404", "https://kvs-demo.com/videos/999/missing-clip/" },
        };
        for (String[] c : cases) {
            PluginForHost p = hostPlugin("kvs-demo.com");
            DownloadLink l = new DownloadLink(p, "x", "kvs-demo.com", c[1], true);
            try {
                p.setDownloadLink(l);
                Method req = findMethod(p.getClass(), "requestFileInformation", DownloadLink.class, Account.class, boolean.class);
                DownloadLink.AvailableStatus st = (DownloadLink.AvailableStatus) req.invoke(p, l, null, true);
                String dl = (String) findField(p.getClass(), "dllink").get(p);
                String dlPath = "-";
                if (dl != null) {
                    dlPath = new URL(dl).getPath();
                }
                result("kvs " + c[0] + " status=" + st + " name=" + l.getFinalFileName()
                    + " size=" + l.getView().getBytesTotal() + " dl=" + dlPath);
            } catch (Throwable t) {
                result("kvs " + c[0] + " " + errTag(t));
            }
        }
    }

    static void checkStreamcash() throws Exception {
        String[][] cases = {
            { "watch", "https://streamcash.to/watch/AbCd123456" },
            { "embed", "https://streamcash.to/embed/AbCd123456" },
            { "mp4title", "https://streamcash.to/watch/Mp4Title12" },
            { "processing", "https://streamcash.to/watch/Proc123456" },
            { "nosrc", "https://streamcash.to/watch/NoSrc12345" },
            { "missing", "https://streamcash.to/watch/Gone123456" },
        };
        for (String[] c : cases) {
            PluginForHost p = hostPlugin("streamcash.to");
            DownloadLink l = new DownloadLink(p, "x", "streamcash.to", c[1], true);
            try {
                DownloadLink.AvailableStatus st = p.requestFileInformation(l);
                String hls = p.getBrowser().getRegex("src: '(https://[^\"']+/index\\.m3u8)'").getMatch(0);
                result("streamcash " + c[0] + " status=" + st + " name=" + l.getName()
                    + " hls=" + (hls == null ? "-" : new URL(hls).getPath()));
            } catch (Throwable t) {
                result("streamcash " + c[0] + " " + errTag(t));
            }
        }
        for (String[] c : new String[][] {
            { "processing_dl", "https://streamcash.to/watch/Proc123456" },
            { "nosrc_dl", "https://streamcash.to/watch/NoSrc12345" },
        }) {
            PluginForHost p = hostPlugin("streamcash.to");
            DownloadLink l = new DownloadLink(p, "x", "streamcash.to", c[1], true);
            try {
                p.handleFree(l);
                result("streamcash " + c[0] + " OK");
            } catch (Throwable t) {
                result("streamcash " + c[0] + " " + errTag(t));
            }
        }
    }

    static void checkDood() throws Exception {
        String[][] cases = {
            { "embed", "https://dood.re/e/abc123def456" },
            { "download", "https://dood.re/d/abc123def456" },
            { "offline_iframe", "https://dood.re/e/offiframe123" },
            { "offline_title", "https://dood.re/e/offtitle1234" },
            { "turnstile", "https://dood.re/e/guard1234567" },
        };
        for (String[] c : cases) {
            PluginForHost p = hostPlugin("dood.re");
            DownloadLink l = new DownloadLink(p, "x", "dood.re", c[1], true);
            try {
                Method m = findMethod(p.getClass(), "requestFileInformationWebsite", DownloadLink.class, Account.class);
                DownloadLink.AvailableStatus st = (DownloadLink.AvailableStatus) m.invoke(p, l, null);
                result("dood " + c[0] + " status=" + st + " name=" + l.getFinalFileName()
                    + " size=" + l.getView().getBytesTotal());
            } catch (Throwable t) {
                result("dood " + c[0] + " " + errTag(t));
            }
        }
        PluginForHost pt = hostPlugin("dood.re");
        DownloadLink lt = new DownloadLink(pt, "x", "dood.re", "https://dood.re/e/guard1234567", true);
        try {
            findMethod(pt.getClass(), "doFree", DownloadLink.class, Account.class).invoke(pt, lt, null);
            result("dood turnstile_dl OK");
        } catch (Throwable t) {
            result("dood turnstile_dl " + errTag(t));
        }
    }
}
