import java.lang.reflect.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import jd.plugins.*;
import org.appwork.uio.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class XfsCases {
    static int port;
    static Path dir;
    static List<String[]> routes = new ArrayList<>();
    static final Deque<String> answers = new ArrayDeque<>();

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

    static final String[] DOMAINS = { "uploadrar.com", "uploadrar.net", "getpczone.com", "katfile.com", "katfile.co", "katfile.biz", "katfile.space", "katfile.ws", "katfile.vip",
        "katfile.online", "katfile.cloud", "lulustream.com", "luluvdo.com", "luluvid.com", "lulu.st", "tnmr.org", "lulu0.ovh", "luluvdoo.com", "cdn1.site", "lulust.com", "luluvido.com", "lplaygo.com",
        "luplaylu.com" };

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

    static Map<String, String> form(String s) {
        Map<String, String> m = new LinkedHashMap<>();
        if (s == null || s.isEmpty()) {
            return m;
        }
        for (String p : s.split("&")) {
            String[] kv = p.split("=", 2);
            m.put(URLDecoder.decode(kv[0], StandardCharsets.UTF_8), kv.length > 1 ? URLDecoder.decode(kv[1], StandardCharsets.UTF_8) : "");
        }
        return m;
    }

    static void handle(HttpExchange ex) throws java.io.IOException {
        String method = ex.getRequestMethod();
        String path = ex.getRequestURI().getRawPath();
        Map<String, String> params = form(ex.getRequestURI().getRawQuery());
        if (method.equals("POST")) {
            params.putAll(form(new String(ex.getRequestBody().readAllBytes(), StandardCharsets.UTF_8)));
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
        System.out.println("REQUEST " + method + " " + path + " " + params.keySet());
        if (path.equals("/echo") || path.startsWith("/status/")) {
            byte[] b = params.getOrDefault("t", "<html><body>status</body></html>").getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().add("Content-Type", "text/html");
            ex.sendResponseHeaders(path.equals("/echo") ? 200 : Integer.parseInt(path.substring(8)), b.length);
            ex.getResponseBody().write(b);
            ex.close();
            return;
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
                b = new byte[Integer.parseInt(body.substring(6))];
                for (int k = 0; k < b.length; k++) {
                    b[k] = (byte) ((k * 31 + 7) % 251);
                }
            } else if (body.equals("-")) {
                b = new byte[0];
            } else {
                b = Files.readAllBytes(dir.resolve(body));
            }
            ex.getResponseHeaders().add("Content-Type", type);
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

    static String out(String s) {
        return s == null ? null : s.replace("http://127.0.0.1:" + port, "https://SITE").replace("https://127.0.0.1", "https://SITE");
    }

    static String err(Throwable e) {
        Throwable c = e instanceof InvocationTargetException ? e.getCause() : e;
        StringBuilder sb = new StringBuilder(c.getClass().getSimpleName());
        if (c instanceof PluginException) {
            PluginException p = (PluginException) c;
            sb.append(" status=").append(p.getLinkStatus()).append(" wait=").append(p.getValue());
        }
        if (c instanceof DecrypterRetryException) {
            sb.append(" reason=").append(((DecrypterRetryException) c).getReason());
        }
        return sb.append(" msg=").append(c.getMessage()).toString();
    }

    static Method method(Class<?> k, String name, Class<?>... types) throws Exception {
        for (Class<?> c = k; c != null; c = c.getSuperclass()) {
            try {
                Method m = c.getDeclaredMethod(name, types);
                m.setAccessible(true);
                return m;
            } catch (NoSuchMethodException ignore) {
            }
        }
        throw new NoSuchMethodException(name);
    }

    public static void main(String[] args) throws Exception {
        try {
            run();
        } finally {
            System.exit(0);
        }
    }

    static final Map<String, PluginForHost> HOSTS = new LinkedHashMap<>();

    static void run() throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        dir = Paths.get(System.getProperty("xfs.fixtures", "rust/fixtures/xfs")).toAbsolutePath();
        for (String line : Files.readAllLines(dir.resolve("routes.txt"))) {
            if (!line.isBlank() && !line.startsWith("#")) {
                routes.add(line.trim().split("\\s+"));
            }
        }
        UIOManager.setUserIO((UserIOHandlerInterface) java.lang.reflect.Proxy.newProxyInstance(XfsCases.class.getClassLoader(), new Class<?>[] { UserIOHandlerInterface.class }, (p, m, a) -> {
            if (m.getName().equals("show")) {
                Class<?> k = (Class<?>) a[0];
                String answer = answers.poll();
                return java.lang.reflect.Proxy.newProxyInstance(k.getClassLoader(), new Class<?>[] { k }, (p2, m2, a2) -> {
                    switch (m2.getName()) {
                    case "getCloseReason":
                        return answer == null ? CloseReason.CANCEL : CloseReason.OK;
                    case "getText":
                        return answer;
                    default:
                        return m2.getReturnType() == boolean.class ? Boolean.FALSE : null;
                    }
                });
            }
            return m.getReturnType() == boolean.class ? Boolean.FALSE : null;
        }));
        HttpServer s = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
        s.createContext("/", XfsCases::handle);
        s.start();
        port = s.getAddress().getPort();
        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        for (String h : new String[] { "uploadrar.com", "katfile.com", "lulustream.com" }) {
            HOSTS.put(h, HostPluginController.getInstance().get(h).newInstance(loader));
        }
        policy();
        patterns();
        info();
        flows();
        errors();
        crawl(loader);
    }

    static DownloadLink link(PluginForHost host, String url) {
        return new DownloadLink(host, null, host.getHost(), url, true);
    }

    static void policy() throws Exception {
        String[][] cases = { { "uploadrar.com", "uploadrar.net", "https://www.uploadrar.net/urfile000001/a%20b.rar.html" }, { "katfile.com", "katfile.biz", "https://katfile.biz/kffile000001" },
            { "lulustream.com", "lulu.st", "https://lulu.st/lufile000001" } };
        for (String[] c : cases) {
            PluginForHost host = HOSTS.get(c[0]);
            DownloadLink d = link(host, c[2]);
            Method chunks = method(host.getClass(), "getMaxChunks", Account.class);
            Method content = method(host.getClass(), "getContentURL", DownloadLink.class);
            Method fallback = method(host.getClass(), "getFallbackFilename", DownloadLink.class, Browser.class);
            System.out.println("RESULT policy " + c[0] + " domains=" + String.join(",", host.siteSupportedNames()) + " rewrite=" + host.rewriteHost(c[1]) + " resume=" + host.isResumeable(d, null)
                + " chunks=" + chunks.invoke(host, (Account) null) + " maxFree=" + host.getMaxSimultanFreeDownloadNum() + " content=" + content.invoke(host, d) + " fallback="
                + fallback.invoke(host, d, null) + " linkID=" + host.getLinkID(d));
        }
    }

    static void patterns() throws Exception {
        String[] urls = { "https://uploadrar.com/urfile000001", "http://www.uploadrar.com/urfile000001/synthetic-archive.rar.html", "https://uploadrar.net/urfile000001",
            "https://cloud.getpczone.com/urfile000001", "https://uploadrar.com/d/ab12c", "https://uploadrar.com/d/urfile000001", "https://uploadrar.com/e/urfile000001",
            "https://uploadrar.com/embed-urfile000001.html", "https://uploadrar.com/file/urfile000001", "https://uploadrar.com/URFILE000001", "https://uploadrar.com/urfile00000",
            "https://uploadrar.com/urfile0000012", "https://uploadrar.com/urfile000001?x=1", "https://uploadrar.com/urfile000001/a/b.rar", "https://uploadrar.com/users/someone",
            "https://dl1.uploadrar.com/urfile000001", "https://uploadrar.com.evil.test/urfile000001", "https://uploadrar.com:8443/urfile000001", "https://katfile.com/kffile000001",
            "https://katfile.biz/kffile000001/name.7z.html", "https://www.katfile.ws/kffile000001", "https://katfile.co/e/kffile000001", "https://katfile.com/users/synthuser",
            "https://katfile.com/users/synthuser/77/Sub_Pack", "https://katfile.biz/users/synthuser", "https://katfile.cloud/users/synthuser", "https://katfile.com/folder/123/Name",
            "https://katfile.com/folder/abc123/", "https://katfile.com/f/0123456789abcdef0123456789abcdef", "https://katfile.com/users/synth.user", "https://katfile.com/users/synthuser?x=1",
            "https://lulustream.com/lufile000001", "https://luluvdo.com/e/lufile000001", "https://lulustream.com/embed/lufile000001", "https://lulustream.com/embed-lufile000001",
            "https://lulustream.com/embed-lufile000001.html", "https://lulustream.com/d/lufile000001", "https://lulu.st/lufile000001", "https://lulustream.com/lufile000001/clip.html",
            "https://lulustream.com/lufile000001/a/b", "https://lulustream.com/d/AbC12" };
        for (String u : urls) {
            String hostMatch = "none";
            String id = null;
            for (PluginForHost host : HOSTS.values()) {
                if (host.getSupportedLinks().matcher(u).matches()) {
                    hostMatch = host.getHost();
                    id = host.getLinkID(link(host, u));
                }
            }
            String crawler = "none";
            for (String h : new String[] { "katfile.com", "katfile.cloud", "katfile.biz" }) {
                org.jdownloader.plugins.controller.crawler.LazyCrawlerPlugin c = CrawlerPluginController.getInstance().get(h);
                if (c != null && c.getPattern().matcher(u).matches()) {
                    crawler = c.getDisplayName();
                }
            }
            System.out.println("RESULT pattern " + u + " host=" + hostMatch + " crawler=" + crawler + " linkID=" + id);
        }
    }

    static void info() throws Exception {
        String[][] cases = { { "uploadrar.com", "urfile000001" }, { "uploadrar.com", "urgone000002" }, { "uploadrar.com", "urprem000006" }, { "uploadrar.com", "urmain000007" },
            { "uploadrar.com", "d/ab12c" }, { "katfile.com", "kffile000001" }, { "katfile.com", "kfgone000002" }, { "katfile.com", "kfprem000003" }, { "katfile.com", "kfchal000005" },
            { "lulustream.com", "lufile000001" }, { "lulustream.com", "lugone000002" }, { "lulustream.com", "lunova000003" } };
        for (String[] c : cases) {
            PluginForHost host = HOSTS.get(c[0]);
            DownloadLink d = link(host, "https://" + c[0] + "/" + c[1]);
            host.setBrowser(new Local());
            try {
                DownloadLink.AvailableStatus st = host.requestFileInformation(d);
                System.out.println("RESULT info " + c[0] + "/" + c[1] + " status=" + st + " name=" + d.getName() + " size=" + d.getView().getBytesTotal() + " linkID=" + host.getLinkID(d));
            } catch (Throwable e) {
                System.out.println("RESULT info " + c[0] + "/" + c[1] + " error=" + err(e));
            }
        }
    }

    static String fields(Form f) {
        if (f == null) {
            return "none";
        }
        List<String> kv = new ArrayList<>();
        for (InputField i : f.getInputFields()) {
            String v = i.getValue();
            if ("device_id".equals(i.getKey()) && v != null && v.matches("[0-9a-f\\-]{36}")) {
                v = "UUID";
            }
            kv.add(i.getKey() + "=" + v);
        }
        return String.join("&", kv) + "|action=" + out(f.getAction());
    }

    static void flows() throws Exception {
        String[][] cases = { { "uploadrar.com", "urfile000001" }, { "uploadrar.com", "urwait000003" }, { "uploadrar.com", "urpass000004" }, { "uploadrar.com", "urcapt000005" },
            { "katfile.com", "kffile000001" }, { "katfile.com", "kflimt000004" }, { "lulustream.com", "lufile000001" }, { "lulustream.com", "lunova000003" } };
        for (String[] c : cases) {
            PluginForHost host = HOSTS.get(c[0]);
            Class<?> k = host.getClass();
            Browser br = new Local();
            br.setFollowRedirects(true);
            host.setBrowser(br);
            DownloadLink d = link(host, "https://" + c[0] + "/" + c[1]);
            StringBuilder sb = new StringBuilder("RESULT flow " + c[0] + "/" + c[1]);
            try {
                method(k, "requestFileInformationWebsite", DownloadLink.class, Account.class).invoke(host, d, null);
                sb.append(" name=").append(d.getName());
                Method correct = method(k, "getCorrectBR", Browser.class);
                Method dll = method(k, "getDllink", DownloadLink.class, Account.class, Browser.class, String.class);
                Method f1 = method(k, "findFormDownload1Free", Browser.class);
                Method f2 = method(k, "findFormDownload2Free", Browser.class);
                Method wait = method(k, "regexWaittime", String.class);
                Method submit = method(k, "submitForm", Browser.class, Form.class);
                Method check = method(k, "checkErrors", Browser.class, String.class, DownloadLink.class, Account.class);
                Method pw = method(k, "isPasswordProtectedHTML", Browser.class, Form.class);
                Method rc = method(k, "containsRecaptchaV2Class", Form.class);
                if (c[0].equals("lulustream.com")) {
                    Method off = method(k, "getDllinkViaOfficialVideoDownload", Browser.class, DownloadLink.class, Account.class, boolean.class);
                    sb.append(" dl0=").append(out((String) dll.invoke(host, d, null, br, correct.invoke(host, br))));
                    sb.append(" variantSize=").append(off.invoke(host, br.cloneBrowser(), d, null, true));
                    try {
                        sb.append(" official=").append(out((String) off.invoke(host, br.cloneBrowser(), d, null, false)));
                    } catch (Throwable e) {
                        sb.append(" official=").append(err(e));
                    }
                    System.out.println(sb);
                    continue;
                }
                sb.append(" dl0=").append(out((String) dll.invoke(host, d, null, br, correct.invoke(host, br))));
                Form a = (Form) f1.invoke(host, br);
                sb.append(" form1=").append(fields(a)).append(" wait1=").append(wait.invoke(host, br.getRequest().getHtmlCode()));
                if (a != null) {
                    submit.invoke(host, br, a);
                    check.invoke(host, br, correct.invoke(host, br), d, null);
                }
                Form b = (Form) f2.invoke(host, br);
                sb.append(" form2=").append(fields(b));
                if (b != null) {
                    boolean locked = (Boolean) pw.invoke(host, br, b);
                    boolean captcha = (Boolean) rc.invoke(host, b);
                    sb.append(" password=").append(locked).append(" recaptcha=").append(captcha).append(" wait2=").append(wait.invoke(host, br.getRequest().getHtmlCode()));
                    if (!locked && !captcha) {
                        submit.invoke(host, br, b);
                        check.invoke(host, br, correct.invoke(host, br), d, null);
                    }
                }
                sb.append(" dl=").append(out((String) dll.invoke(host, d, null, br, correct.invoke(host, br))));
            } catch (Throwable e) {
                sb.append(" error=").append(err(e));
            }
            System.out.println(sb);
        }
    }

    static List<String> TEXTS;

    static void errors() throws Exception {
        TEXTS = Files.readAllLines(dir.resolve("error_texts.txt"));
        for (int i = 0; i < TEXTS.size(); i++) {
            StringBuilder sb = new StringBuilder("RESULT errors " + i);
            for (PluginForHost host : HOSTS.values()) {
                Class<?> k = host.getClass();
                DownloadLink d = link(host, "https://" + host.getHost() + "/zzzzzzzzzzzz");
                Browser br = new Local();
                host.setBrowser(br);
                br.getPage("https://" + host.getHost() + "/echo?t=" + jd.nutils.encoding.Encoding.urlEncode(TEXTS.get(i)));
                String r;
                try {
                    method(k, "checkErrors", Browser.class, String.class, DownloadLink.class, Account.class).invoke(host, br, br.getRequest().getHtmlCode(), d, null);
                    r = "none";
                } catch (Throwable t) {
                    r = err(t);
                }
                String last;
                try {
                    method(k, "checkErrorsLastResort", Browser.class, DownloadLink.class, Account.class).invoke(host, br, d, null);
                    last = "none";
                } catch (Throwable t) {
                    last = err(t);
                }
                sb.append(" ").append(host.getHost()).append("={check=").append(r).append("; last=").append(last).append("; offline=")
                    .append(method(k, "isOffline", DownloadLink.class, Browser.class).invoke(host, d, br)).append("; wait=")
                    .append(method(k, "regexWaittime", String.class).invoke(host, br.getRequest().getHtmlCode())).append("; password=")
                    .append(method(k, "isPasswordProtectedHTML", Browser.class, Form.class).invoke(host, br, null)).append("}");
            }
            System.out.println(sb);
        }
        PluginForHost host = HOSTS.get("uploadrar.com");
        for (String code : new String[] { "403", "404", "416", "500", "503" }) {
            Browser br = new Local();
            br.setAllowedResponseCodes(new int[] { 403, 404, 416, 500, 503 });
            br.getPage("https://uploadrar.com/status/" + code);
            String r;
            try {
                method(host.getClass(), "checkResponseCodeErrors", URLConnectionAdapter.class).invoke(host, br.getHttpConnection());
                r = "none";
            } catch (Throwable t) {
                r = err(t);
            }
            System.out.println("RESULT code " + code + " " + r);
        }
        for (String body : new String[] { "No file", "error_nofile", "Not Found", "No such file", "Wrong IP", "Expired", "File Not Found", "<h1>404 Not Found</h1>", "fine" }) {
            String r;
            try {
                method(host.getClass(), "checkServerErrors", Browser.class, String.class, DownloadLink.class, Account.class).invoke(host, null, body, null, null);
                r = "none";
            } catch (Throwable t) {
                r = err(t);
            }
            System.out.println("RESULT server " + body.replace(' ', '_') + " " + r);
        }
    }

    @SuppressWarnings("unchecked")
    static void crawl(PluginClassLoader.PluginClassLoaderChild loader) throws Exception {
        String[] cases = { "https://katfile.com/users/synthuser", "https://katfile.com/users/synthuser/77/Sub_Pack", "https://katfile.com/users/ghostuser", "https://katfile.com/users/lockeduser",
            "https://katfile.com/users/emptyuser", "https://katfile.com/users/brokenuser", "https://katfile.com/users/brokenuser/90/Gone_Sub" };
        for (String u : cases) {
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("katfile.com").newInstance(loader);
            Local cb = new Local();
            cb.setFollowRedirects(true);
            crawler.setBrowser(cb);
            Class<?> k = crawler.getClass();
            CryptedLink param = new CryptedLink(u, u);
            try {
                cb.getPage(u);
                if (cb.getHttpConnection().getResponseCode() == 404) {
                    throw new PluginException(LinkStatus.ERROR_FILE_NOT_FOUND);
                }
                if (cb.containsHTML("No such user exist|No such folder")) {
                    throw new PluginException(LinkStatus.ERROR_FILE_NOT_FOUND);
                }
                if (cb.containsHTML(">\\s*Guest access not possible")) {
                    throw new AccountRequiredException("Folder not accessible without account");
                }
                String pkg = (String) method(k, "getPackagename", CryptedLink.class, Browser.class).invoke(crawler, param, cb);
                FilePackage fp = FilePackage.getInstance();
                fp.setName(pkg != null ? jd.nutils.encoding.Encoding.htmlDecode(pkg).trim() : cb._getURL().getPath());
                Set<String> dupes = new HashSet<>();
                dupes.add(u);
                List<DownloadLink> ret = new ArrayList<>();
                Method parse = method(k, "parsePage", Set.class, FilePackage.class, CryptedLink.class);
                Method next = method(k, "accessNextPage", Browser.class, int.class);
                int page = 1;
                while (true) {
                    List<DownloadLink> found = (List<DownloadLink>) parse.invoke(crawler, dupes, fp, param);
                    if (found.isEmpty()) {
                        break;
                    }
                    ret.addAll(found);
                    page++;
                    if (!(Boolean) next.invoke(crawler, cb, page)) {
                        break;
                    }
                }
                if (ret.isEmpty()) {
                    throw new DecrypterRetryException(DecrypterRetryException.RetryReason.EMPTY_FOLDER, cb._getURL().getPath());
                }
                int n = 0;
                for (DownloadLink l : ret) {
                    String p = l.getFilePackage() == null || l.getFilePackage() == FilePackage.getDefaultFilePackage() ? "-" : l.getFilePackage().getName();
                    System.out.println("RESULT crawl " + u + " #" + (n++) + " -> " + out(l.getPluginPatternMatcher()) + " name=" + (l.isNameSet() ? l.getName() : null) + " size="
                        + l.getView().getBytesTotal() + " pkg=" + p + " available=" + l.isAvailable());
                }
                System.out.println("RESULT crawl " + u + " total=" + ret.size());
            } catch (Throwable e) {
                System.out.println("RESULT crawl " + u + " error=" + err(e));
            }
        }
    }
}
