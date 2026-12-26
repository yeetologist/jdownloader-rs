package jdhost;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.net.InetSocketAddress;
import java.util.concurrent.Executors;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import jd.PluginWrapper;
import jd.controlling.linkchecker.LinkCheckerThread;
import jd.controlling.linkcrawler.LinkCrawlerThread;
import java.util.concurrent.atomic.AtomicReference;
import java.lang.reflect.Proxy;
import org.appwork.uio.CloseReason;
import org.appwork.uio.UIOManager;
import org.appwork.uio.UserIOHandlerInterface;
import jd.plugins.CryptedLink;
import jd.plugins.DecrypterRetryException;
import jd.plugins.DownloadLink;
import jd.plugins.LinkStatus;
import jd.plugins.PluginException;
import jd.plugins.PluginForDecrypt;
import jd.plugins.PluginForHost;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.crawler.LazyCrawlerPlugin;
import org.jdownloader.plugins.controller.host.HostPluginController;
import org.jdownloader.plugins.controller.host.LazyHostPlugin;

public final class XfsHost {
    private static final String[] DOMAINS = {
        "uploadrar.com", "uploadrar.net", "cloud.getpczone.com",
        "katfile.com", "katfile.co", "katfile.biz", "katfile.space",
        "katfile.ws", "katfile.vip", "katfile.online", "katfile.cloud",
        "lulustream.com", "luluvdo.com", "luluvid.com", "lulu.st",
        "tnmr.org", "lulu0.ovh", "luluvdoo.com", "cdn1.site",
        "lulust.com", "luluvido.com", "lplaygo.com", "luplaylu.com"
    };

    private static final Pattern DEVICE_ID_UUID_V4 = Pattern.compile(
        "(^|&)device_id=([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-4[0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12})(?=&|$)"
    );

    private final Path fixtureDir;
    private final Path outDir;
    private final List<String[]> routes = new ArrayList<>();
    private final Map<String, String> shaToFile;
    private final Map<String, Integer> shaToMediaLen = new LinkedHashMap<>();
    private PluginClassLoader.PluginClassLoaderChild loader;

    public XfsHost(Path fixtureDir, Path outDir) throws IOException {
        this.fixtureDir = fixtureDir;
        this.outDir = outDir;
        for (String line : Files.readAllLines(fixtureDir.resolve("routes.txt"))) {
            if (!line.isBlank() && !line.startsWith("#")) {
                String[] parts = line.trim().split("\\s+");
                routes.add(parts);
                int arrow = -1;
                for (int i = 0; i < parts.length; i++) {
                    if (parts[i].equals("->")) {
                        arrow = i;
                        break;
                    }
                }
                if (arrow > 0 && arrow + 3 < parts.length && parts[arrow + 3].startsWith("media:")) {
                    int len = Integer.parseInt(parts[arrow + 3].substring(6));
                    shaToMediaLen.put(HttpTape.sha256Hex(HttpTape.syntheticMedia(len)), len);
                }
            }
        }
        this.shaToFile = HttpTape.indexFixtureFiles(fixtureDir);
    }

    private static boolean isAllowedHost(String host) {
        String h = host.toLowerCase(Locale.ROOT);
        for (String d : DOMAINS) {
            if (h.equals(d) || h.endsWith("." + d)) {
                return true;
            }
        }
        return false;
    }

    private static Map<String, String> parseForm(String raw) {
        Map<String, String> m = new LinkedHashMap<>();
        if (raw == null || raw.isEmpty()) {
            return m;
        }
        for (String p : raw.split("&")) {
            String[] kv = p.split("=", 2);
            m.put(
                URLDecoder.decode(kv[0], StandardCharsets.UTF_8),
                kv.length > 1 ? URLDecoder.decode(kv[1], StandardCharsets.UTF_8) : ""
            );
        }
        return m;
    }

    private void handle(HttpExchange ex) throws IOException {
        String method = ex.getRequestMethod();
        String path = ex.getRequestURI().getRawPath();
        Map<String, String> params = parseForm(ex.getRequestURI().getRawQuery());
        if (method.equals("POST")) {
            params.putAll(parseForm(new String(ex.getRequestBody().readAllBytes(), StandardCharsets.UTF_8)));
        }
        Map<String, String> cookies = new HashMap<>();
        for (String c : ex.getRequestHeaders().getOrDefault("Cookie", List.of())) {
            for (String part : c.split(";")) {
                String[] kv = part.trim().split("=", 2);
                if (kv.length == 2) {
                    cookies.put(kv[0], kv[1]);
                }
            }
        }
        outer: for (String[] r : routes) {
            if (!r[0].equals(method) || !r[1].equals(path)) {
                continue;
            }
            int i = 2;
            for (; !r[i].equals("->"); i++) {
                String[] kv = r[i].substring(r[i].indexOf(':') + 1).split("=", 2);
                Map<String, String> src = r[i].startsWith("q:") ? params : cookies;
                if (!kv[1].equals(src.get(kv[0]))) {
                    continue outer;
                }
            }
            int status = Integer.parseInt(r[i + 1]);
            String type = r[i + 2];
            String body = r[i + 3];
            for (int j = i + 4; j < r.length; j++) {
                if (r[j].startsWith("set-cookie:")) {
                    ex.getResponseHeaders().add("Set-Cookie", r[j].substring(11) + "; path=/");
                }
            }
            byte[] b;
            if (body.startsWith("redirect:")) {
                ex.getResponseHeaders().add("Location", body.substring(9));
                b = new byte[0];
            } else if (body.startsWith("media:")) {
                b = HttpTape.syntheticMedia(Integer.parseInt(body.substring(6)));
            } else if (body.equals("-")) {
                b = new byte[0];
            } else {
                b = Files.readAllBytes(fixtureDir.resolve(body));
            }
            ex.getResponseHeaders().add("Content-Type", type);
            ex.getResponseHeaders().add("Connection", "close");
            ex.sendResponseHeaders(status, b.length == 0 ? -1 : b.length);
            if (b.length > 0) {
                ex.getResponseBody().write(b);
            }
            ex.close();
            return;
        }
        ex.sendResponseHeaders(404, -1);
        ex.close();
    }

    private PluginForHost newHost(String host) throws Exception {
        LazyHostPlugin lazy = HostPluginController.getInstance().get(host);
        PluginWrapper wrapper = new PluginWrapper(lazy) {};
        String clsName;
        switch (host) {
        case "uploadrar.com":
            clsName = "jd.plugins.hoster.TapeUploadrarCom";
            break;
        case "katfile.com":
            clsName = "jd.plugins.hoster.TapeKatfileCom";
            break;
        case "lulustream.com":
            clsName = "jd.plugins.hoster.TapeLulustreamCom";
            break;
        default:
            throw new IllegalArgumentException("unsupported host: " + host);
        }
        Class<?> cls = loader.loadClass(clsName);
        Constructor<?> ctor = cls.getConstructor(PluginWrapper.class);
        PluginForHost p = (PluginForHost) ctor.newInstance(wrapper);
        p.setLazyP(lazy);
        p.setBrowser(p.createNewBrowserInstance());
        return p;
    }

    private PluginForDecrypt newCrawler(String expectedHost, String url) throws Exception {
        LazyCrawlerPlugin lazy = null;
        for (LazyCrawlerPlugin c : CrawlerPluginController.getInstance().list()) {
            if (c.getClassName().endsWith("GenericXFileShareProFolder")
                && c.getPattern() != null
                && c.getPattern().matcher(url).matches()) {
                lazy = c;
                break;
            }
        }
        if (lazy == null) {
            throw new IllegalStateException("GenericXFileShareProFolder not matched for " + url);
        }
        PluginWrapper wrapper = new PluginWrapper(lazy) {};
        Class<?> cls = loader.loadClass("jd.plugins.decrypter.TapeGenericXfsFolder");
        Constructor<?> ctor = cls.getConstructor(PluginWrapper.class);
        PluginForDecrypt p = (PluginForDecrypt) ctor.newInstance(wrapper);
        p.setLazyC(lazy);
        if (!expectedHost.equalsIgnoreCase(p.getHost())) {
            throw new IllegalStateException(
                "crawler host mismatch for " + url + ": expected " + expectedHost + ", got " + p.getHost()
            );
        }
        p.setBrowser(p.createNewBrowserInstance());
        return p;
    }

    private static String envName(Object plugin) throws Exception {
        Method m = plugin.getClass().getMethod("envName");
        return (String) m.invoke(plugin);
    }

    private static void canonicalizeDynamicIds(HttpTape tape) {
        Map<String, String> seen = new LinkedHashMap<>();
        for (int i = 0; i < tape.steps.size(); i++) {
            HttpTape.Step s = tape.steps.get(i);
            if (s.requestBody == null || s.requestBody.length == 0) {
                continue;
            }
            String body = new String(s.requestBody, StandardCharsets.UTF_8);
            Matcher m = DEVICE_ID_UUID_V4.matcher(body);
            if (!m.find()) {
                continue;
            }
            StringBuilder out = new StringBuilder();
            int pos = 0;
            m.reset();
            while (m.find()) {
                out.append(body, pos, m.start());
                String rawUuid = m.group(2).toLowerCase(Locale.ROOT);
                String placeholder = seen.computeIfAbsent(
                    rawUuid,
                    k -> String.format("00000000-0000-4000-8000-%012d", seen.size() + 1)
                );
                out.append(m.group(1)).append("device_id=").append(placeholder);
                pos = m.end();
            }
            out.append(body.substring(pos));
            byte[] updated = out.toString().getBytes(StandardCharsets.UTF_8);
            tape.steps.set(
                i,
                new HttpTape.Step(
                    s.method,
                    s.url,
                    s.requestHeaders,
                    updated,
                    s.status,
                    s.responseHeaders,
                    s.responseBody
                )
            );
        }
    }

    private static Map<String, Object> errorOutcome(Throwable t) throws Throwable {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("kind", "error");
        if (t instanceof TapeHooks.Signal) {
            TapeHooks.Signal sig = (TapeHooks.Signal) t;
            out.put("category", sig.kind);
            out.put("retry_ms", null);
            out.put("java_exception", sig.getClass().getSimpleName());
            out.put("java_status", null);
            out.put("java_value", null);
            out.put("message", sig.detail);
            return out;
        }
        String category;
        Long retryMs = null;
        Integer status = null;
        Long value = null;
        if (t instanceof PluginException) {
            PluginException pe = (PluginException) t;
            status = pe.getLinkStatus();
            value = pe.getValue();
            if (status == LinkStatus.ERROR_FILE_NOT_FOUND) {
                category = "offline";
            } else if (status == LinkStatus.ERROR_CAPTCHA) {
                category = "captcha";
            } else if (status == LinkStatus.ERROR_PREMIUM) {
                category = "premium";
            } else if (status == LinkStatus.ERROR_IP_BLOCKED || status == LinkStatus.ERROR_HOSTER_TEMPORARILY_UNAVAILABLE || status == LinkStatus.ERROR_TEMPORARILY_UNAVAILABLE) {
                category = "rate_limited";
                if (value > 0) {
                    retryMs = value;
                }
            } else if (status == LinkStatus.ERROR_FATAL) {
                category = "unsupported";
            } else if (status == LinkStatus.ERROR_PLUGIN_DEFECT) {
                category = "plugin_defect";
            } else {
                throw t;
            }
        } else if (t instanceof DecrypterRetryException) {
            DecrypterRetryException re = (DecrypterRetryException) t;
            category = "retry:" + re.getReason();
        } else {
            throw t;
        }
        out.put("category", category);
        out.put("retry_ms", retryMs);
        out.put("java_exception", t.getClass().getSimpleName());
        out.put("java_status", status);
        out.put("java_value", value);
        out.put("message", t.getMessage());
        return out;
    }

    private void runOnThread(Thread thread, AtomicReference<Throwable> err) throws Exception {
        thread.start();
        thread.join();
        Throwable t = err.get();
        if (t != null) {
            if (t instanceof Exception) throw (Exception) t;
            if (t instanceof Error) throw (Error) t;
            throw new RuntimeException(t);
        }
    }

    private void recordCheck(String caseName, String host, String url) throws Exception {
        PluginForHost p = newHost(host);
        DownloadLink link = new DownloadLink(p, null, p.getHost(), url, true);
        p.setDownloadLink(link);
        p.correctDownloadLink(link);
        AtomicReference<HttpTape> tapeRef = new AtomicReference<>();
        AtomicReference<Throwable> fatal = new AtomicReference<>();
        Thread th = new LinkCheckerThread() {
            @Override
            public void run() {
                PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
                try {
                    HttpTape tape = new HttpTape("check", host, url, envName(p), shaToFile, shaToMediaLen);
                    tapeRef.set(tape);
                    HttpTape.setCurrent(tape);
                    try {
                        DownloadLink.AvailableStatus st = p.requestFileInformation(link);
                        Map<String, Object> out = new LinkedHashMap<>();
                        out.put("kind", "checked");
                        out.put("available", st.name());
                        out.put("filename", link.getFinalFileName() != null ? link.getFinalFileName() : link.getName());
                        out.put("size", link.getView().getBytesTotal());
                        out.put("verified_size", link.getVerifiedFileSize());
                        out.put("link_id", p.getLinkID(link));
                        tape.outcome = out;
                    } catch (Throwable t) {
                        tape.outcome = errorOutcome(t);
                    } finally {
                        HttpTape.setCurrent(null);
                    }
                } catch (Throwable t) {
                    fatal.set(t);
                }
            }
        };
        runOnThread(th, fatal);
        HttpTape tape = tapeRef.get();
        canonicalizeDynamicIds(tape);
        tape.writeJson(outDir.resolve(caseName + ".json"));
    }

    private void recordResolve(String caseName, String host, String url) throws Exception {
        PluginForHost p = newHost(host);
        DownloadLink link = new DownloadLink(p, null, p.getHost(), url, true);
        p.setDownloadLink(link);
        p.correctDownloadLink(link);
        AtomicReference<HttpTape> tapeRef = new AtomicReference<>();
        Class<?> runnerCls = Class.forName("jd.controlling.downloadcontroller.TapeDownloadThread");
        Method runInEnv = runnerCls.getMethod("runInDownloadEnv", DownloadLink.class, PluginForHost.class, PluginClassLoader.PluginClassLoaderChild.class, Runnable.class);
        runInEnv.invoke(null, link, p, loader, (Runnable) () -> {
            try {
                HttpTape tape = new HttpTape("resolve", host, url, envName(p), shaToFile, shaToMediaLen);
                tapeRef.set(tape);
                HttpTape.setCurrent(tape);
                try {
                    p.handleFree(link);
                    if (tape.plan == null) {
                        throw new IllegalStateException("handleFree completed without calling startDownload");
                    }
                    Map<String, Object> out = new LinkedHashMap<>();
                    out.put("kind", "resolved");
                    out.put("url", tape.plan.url);
                    out.put("method", tape.plan.method);
                    out.put("filename", tape.plan.filename);
                    out.put("resume", tape.plan.resume);
                    out.put("chunks", tape.plan.chunks);
                    tape.outcome = out;
                } catch (Throwable t) {
                    tape.outcome = errorOutcome(t);
                } finally {
                    HttpTape.setCurrent(null);
                }
            } catch (Throwable t) {
                if (t instanceof RuntimeException) {
                    throw (RuntimeException) t;
                }
                if (t instanceof Error) {
                    throw (Error) t;
                }
                throw new RuntimeException(t);
            }
        });
        HttpTape tape = tapeRef.get();
        canonicalizeDynamicIds(tape);
        tape.writeJson(outDir.resolve(caseName + ".json"));
    }

    private void recordCrawl(String caseName, String host, String url) throws Exception {
        PluginForDecrypt c = newCrawler(host, url);
        CryptedLink param = new CryptedLink(url);
        AtomicReference<HttpTape> tapeRef = new AtomicReference<>();
        AtomicReference<Throwable> fatal = new AtomicReference<>();
        Thread th = new LinkCrawlerThread(() -> {
            PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
            try {
                HttpTape tape = new HttpTape("crawl", host, url, envName(c), shaToFile, shaToMediaLen);
                tapeRef.set(tape);
                HttpTape.setCurrent(tape);
                try {
                    ArrayList<DownloadLink> links = c.decryptIt(param, null);
                    List<Object> items = new ArrayList<>();
                    for (DownloadLink dl : links) {
                        Map<String, Object> item = new LinkedHashMap<>();
                        item.put("url", dl.getPluginPatternMatcher());
                        item.put("name", dl.getName());
                        item.put("size", dl.getView().getBytesTotal());
                        item.put("available", dl.isAvailable());
                        item.put("package", dl.getFilePackage() != null ? dl.getFilePackage().getName() : null);
                        items.add(item);
                    }
                    Map<String, Object> out = new LinkedHashMap<>();
                    out.put("kind", "crawled");
                    out.put("items", items);
                    tape.outcome = out;
                } catch (Throwable t) {
                    tape.outcome = errorOutcome(t);
                } finally {
                    HttpTape.setCurrent(null);
                }
            } catch (Throwable t) {
                fatal.set(t);
            }
        });
        runOnThread(th, fatal);
        HttpTape tape = tapeRef.get();
        canonicalizeDynamicIds(tape);
        tape.writeJson(outDir.resolve(caseName + ".json"));
    }

    public void recordAll() throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        UIOManager.setUserIO((UserIOHandlerInterface) Proxy.newProxyInstance(
            XfsHost.class.getClassLoader(),
            new Class<?>[] { UserIOHandlerInterface.class },
            (prx, m, a) -> {
                if (m.getName().equals("show")) {
                    Class<?> k = (Class<?>) a[0];
                    return Proxy.newProxyInstance(k.getClassLoader(), new Class<?>[] { k }, (p2, m2, a2) -> {
                        if (m2.getName().equals("getCloseReason")) return CloseReason.CANCEL;
                        return m2.getReturnType() == boolean.class ? Boolean.FALSE : null;
                    });
                }
                return m.getReturnType() == boolean.class ? Boolean.FALSE : null;
            }
        ));
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        server.createContext("/", this::handle);
        server.setExecutor(Executors.newCachedThreadPool());
        server.start();
        TapeHooks.port = server.getAddress().getPort();
        TapeHooks.allowedHost = XfsHost::isAllowedHost;
        TapeHooks.hostFactory = this::newHost;
        this.loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        try {
            recordCheck("uploadrar-check", "uploadrar.com", "https://uploadrar.com/urfile000001");
            recordResolve("uploadrar-resolve", "uploadrar.com", "https://uploadrar.com/urfile000001");
            recordResolve("uploadrar-password", "uploadrar.com", "https://uploadrar.com/urpass000004");
            recordResolve("uploadrar-captcha", "uploadrar.com", "https://uploadrar.com/urcapt000005");
            recordResolve("uploadrar-wait", "uploadrar.com", "https://uploadrar.com/urwait000003");
            recordCheck("katfile-check", "katfile.com", "https://katfile.com/kffile000001");
            recordResolve("katfile-resolve", "katfile.com", "https://katfile.com/kffile000001");
            recordCrawl("katfile-crawl-ajax", "katfile.com", "https://katfile.com/users/synthuser/77/Sub_Pack");
            recordCheck("lulustream-check", "lulustream.com", "https://lulustream.com/lufile000001");
            recordResolve("lulustream-resolve", "lulustream.com", "https://lulustream.com/lufile000001");
            recordResolve("lulustream-official-resolve", "lulustream.com", "https://lulustream.com/d/lufile000001");
            recordResolve("lulustream-unavailable", "lulustream.com", "https://lulustream.com/lunova000003");
        } finally {
            server.stop(0);
        }
    }
}
