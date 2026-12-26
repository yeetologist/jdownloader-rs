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

public class CyberfileCases {
    static int port;
    static Path dir;
    static List<String[]> routes = new ArrayList<>();
    static final Deque<String> answers = new ArrayDeque<>();

    static final class Local extends Browser {
        @Override
        public URLConnectionAdapter openRequestConnection(Request request, boolean follow) throws java.io.IOException {
            URL u = request.getURL();
            String h = u.getHost().toLowerCase(Locale.ROOT);
            if (h.equals("cyberfile.me") || h.equals("cyberfile.su") || h.endsWith(".cyberfile.me") || h.endsWith(".cyberfile.su")) {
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
        return s == null ? null : s.replace("http://127.0.0.1:" + port, "https://cyberfile.me");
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

    @SuppressWarnings("unchecked")
    static void run() throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        dir = Paths.get(System.getProperty("cyberfile.fixtures", "rust/fixtures/cyberfile")).toAbsolutePath();
        for (String line : Files.readAllLines(dir.resolve("routes.txt"))) {
            if (!line.isBlank() && !line.startsWith("#")) {
                routes.add(line.trim().split("\\s+"));
            }
        }
        UIOManager.setUserIO((UserIOHandlerInterface) java.lang.reflect.Proxy.newProxyInstance(CyberfileCases.class.getClassLoader(), new Class<?>[] { UserIOHandlerInterface.class }, (p, m, a) -> {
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
        s.createContext("/", CyberfileCases::handle);
        s.start();
        port = s.getAddress().getPort();
        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("cyberfile.me").newInstance(loader);
        policy(host);
        patterns(host);
        info(host);
        helpers(host);
        crawl(loader);
    }

    static void policy(PluginForHost host) throws Exception {
        Method chunks = method(host.getClass(), "getMaxChunks", Account.class);
        Method content = method(host.getClass(), "getContentURL", DownloadLink.class);
        DownloadLink d = new DownloadLink(host, null, "cyberfile.me", "https://cyberfile.su/AbCd/a%20b.bin", true);
        System.out.println("RESULT policy domains=" + String.join(",", host.siteSupportedNames()) + " rewrite.su=" + host.rewriteHost("cyberfile.su") + " resume=" + host.isResumeable(d, null)
            + " chunks=" + chunks.invoke(host, (Account) null) + " maxFree=" + host.getMaxSimultanFreeDownloadNum() + " content=" + content.invoke(host, d)
            + " fallback=" + host.getClass().getMethod("getFallbackFilename", DownloadLink.class).invoke(host, d));
    }

    static void patterns(PluginForHost host) throws Exception {
        java.util.regex.Pattern hp = host.getSupportedLinks();
        java.util.regex.Pattern cp = CrawlerPluginController.getInstance().get("cyberfile.me").getPattern();
        String[] urls = { "https://cyberfile.me/AbCd", "https://cyberfile.me/abcd", "https://www.cyberfile.su/AbCd/name%20x.bin", "http://WWW.CYBERFILE.ME/AbCd", "https://cyberfile.me/AbCd/",
            "https://cyberfile.me/folder/0123456789abcdef0123456789abcdef", "https://cyberfile.me/folder/0123456789ABCDEF0123456789ABCDEF", "https://cyberfile.me/folder/123",
            "https://cyberfile.me/folder/123/My_Folder?sharekey=Key-1", "https://cyberfile.me/shared/3abc-x_y", "https://cyberfile.su/shared/ABC", "https://cyberfile.me/account",
            "https://cyberfile.me/accountx", "https://cyberfile.me/Folder1", "https://cyberfile.me/upgrade", "https://cyberfile.me/faq", "https://cyberfile.me/register", "https://cyberfile.me/terms",
            "https://cyberfile.me/AbCd~i", "https://dl1.cyberfile.me/AbCd", "https://cyberfile.me.evil.test/AbCd", "https://cyberfile.me/a/b/c", "https://cyberfile.me/Ab-Cd" };
        for (String u : urls) {
            DownloadLink d = new DownloadLink(host, null, "cyberfile.me", u, true);
            System.out.println("RESULT pattern " + u + " host=" + hp.matcher(u).matches() + " crawler=" + cp.matcher(u).matches() + " linkID=" + host.getLinkID(d));
        }
    }

    static void info(PluginForHost host) throws Exception {
        for (String fid : new String[] { "Fil1", "Fil2", "Del1", "Gone", "Miss", "Wait", "Priv" }) {
            DownloadLink d = new DownloadLink(host, null, "cyberfile.me", "https://cyberfile.me/" + fid, true);
            host.setBrowser(new Local());
            try {
                DownloadLink.AvailableStatus st = host.requestFileInformation(d);
                System.out.println("RESULT info " + fid + " status=" + st + " name=" + d.getName() + " size=" + d.getView().getBytesTotal());
            } catch (Throwable e) {
                System.out.println("RESULT info " + fid + " error=" + err(e));
            }
        }
    }

    static void helpers(PluginForHost host) throws Exception {
        Class<?> k = host.getClass();
        Method fileId = method(k, "regexInternalFileID", Browser.class);
        Method details = method(k, "requestFileDetailsNewYetiShare", Browser.class, String.class);
        Method cont = method(k, "getContinueLink", Browser.class);
        Method wait = method(k, "regexWaittime", Browser.class);
        Method captcha = method(k, "containsCaptcha", Browser.class);
        Method checkErrors = method(k, "checkErrors", Browser.class, DownloadLink.class, Account.class);
        Method codes = method(k, "checkResponseCodeErrors", URLConnectionAdapter.class);
        Method last = method(k, "checkErrorsLastResort", Browser.class, DownloadLink.class, Account.class);
        Method offline = method(k, "isOfflineWebsite", Browser.class, DownloadLink.class);
        Method submit = method(k, "submitForm", Browser.class, Form.class);
        for (String fid : new String[] { "Fil1", "Trg1", "Pw01" }) {
            DownloadLink d = new DownloadLink(host, null, "cyberfile.me", "https://cyberfile.me/" + fid, true);
            Browser br = new Local();
            br.setFollowRedirects(true);
            host.setBrowser(br);
            br.getPage("https://www.cyberfile.me/" + fid);
            String id = (String) fileId.invoke(host, br);
            details.invoke(host, br, id);
            Form pw = br.getFormbyProperty("id", "folderPasswordForm");
            StringBuilder flow = new StringBuilder();
            for (String attempt : new String[] { "wrong", "s3cret" }) {
                if (pw == null) {
                    break;
                }
                pw.setMethod(Form.MethodType.POST);
                pw.put("folderPassword", jd.nutils.encoding.Encoding.urlEncode(attempt));
                submit.invoke(host, br, pw);
                Map<String, Object> r = (Map<String, Object>) org.appwork.storage.JSonStorage.restoreFromString(br.getRequest().getHtmlCode(), org.appwork.storage.TypeRef.MAP);
                flow.append(attempt).append(':').append(r.get("success")).append(',');
                if (Boolean.TRUE.equals(r.get("success"))) {
                    details.invoke(host, br, id);
                    break;
                }
            }
            String link = (String) cont.invoke(host, br);
            System.out.println("RESULT download " + fid + " fileId=" + id + " pwform=" + (pw != null ? out(pw.getAction()) + "|" + String.join(",", pw.getInputFields().stream().map(InputField::getKey).toArray(String[]::new)) : "none")
                + " pwflow=" + flow + " continue=" + link + " trigger=" + br.containsHTML("triggerFileDownload\\(" + id) + " wait=" + wait.invoke(host, br));
        }
        for (String path : new String[] { "Cap1", "Wait1" }) {
            Browser br = new Local();
            br.getPage("https://www.cyberfile.me/" + path);
            System.out.println("RESULT page " + path + " captcha=" + captcha.invoke(host, br) + " wait=" + wait.invoke(host, br) + " fileId=" + fileId.invoke(host, br));
        }
        String[] errs = { "/?e=File+not+found", "/?e=File+has+been+removed", "/?e=You+must+wait+2+minutes+between+downloads", "/?e=You+must+wait+1+hour+10+minutes", "/?e=File+is+not+publicly+available",
            "/?e=You+have+reached+the+maximum+concurrent+downloads", "/?e=Could+not+open+file+for+reading", "/?e=You+have+reached+the+maximum+permitted+downloads+in+the+last+24+hours", "/?e=Something+odd",
            "/register?f=abc", "/unknown", "/down_for_maintenance", "/Fil1" };
        for (String e : errs) {
            DownloadLink d = new DownloadLink(host, null, "cyberfile.me", "https://cyberfile.me/Fil1", true);
            Browser br = new Local();
            br.setFollowRedirects(true);
            br.setAllowedResponseCodes(new int[] { 403, 404, 416, 429, 503 });
            br.getPage("https://www.cyberfile.me" + e);
            String r;
            try {
                checkErrors.invoke(host, br, d, null);
                r = "none";
            } catch (Throwable t) {
                r = err(t);
            }
            String lr;
            try {
                last.invoke(host, br, d, null);
                lr = "none";
            } catch (Throwable t) {
                lr = err(t);
            }
            System.out.println("RESULT errors " + e + " check=" + r + " last=" + lr + " offline=" + offline.invoke(host, br, d));
        }
        for (String c : new String[] { "403", "404", "416", "429", "503" }) {
            Browser br = new Local();
            br.setAllowedResponseCodes(new int[] { 403, 404, 416, 429, 503 });
            br.getPage("https://www.cyberfile.me/code" + c);
            String r;
            try {
                codes.invoke(host, br.getHttpConnection());
                r = "none";
            } catch (Throwable t) {
                r = err(t);
            }
            System.out.println("RESULT code " + c + " " + r);
        }
    }

    static void crawl(PluginClassLoader.PluginClassLoaderChild loader) throws Exception {
        String[][] cases = { { "https://cyberfile.me/shared/ShareA" }, { "https://cyberfile.me/folder/0123456789abcdef0123456789abcdef" }, { "https://cyberfile.me/folder/00000000000000000000000000000000" },
            { "https://cyberfile.me/folder/fedcba9876543210fedcba9876543210", "wrong", "s3cret" }, { "https://cyberfile.me/folder/fedcba9876543210fedcba9876543210", "a", "b", "c" },
            { "https://cyberfile.me/folder/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" }, { "https://cyberfile.me/folder/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" }, { "https://cyberfile.me/folder/cccccccccccccccccccccccccccccccc" },
            { "https://cyberfile.me/folder/123/My_Folder?sharekey=Key-1" }, { "https://cyberfile.me/folder/125" }, { "https://cyberfile.me/folder/126", "x", "y", "z" }, { "https://cyberfile.me/shared/Gone" } };
        for (String[] c : cases) {
            answers.clear();
            answers.addAll(Arrays.asList(c).subList(1, c.length));
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("cyberfile.me").newInstance(loader);
            Local cb = new Local();
            cb.setFollowRedirects(true);
            crawler.setBrowser(cb);
            String tag = c[0] + (c.length > 1 ? " pw=" + String.join("|", Arrays.asList(c).subList(1, c.length)) : "");
            try {
                Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class);
                List<DownloadLink> links = (List<DownloadLink>) m.invoke(crawler, new CryptedLink(c[0], c[0]), null);
                int n = 0;
                for (DownloadLink l : links) {
                    String pkg = l.getFilePackage() == null || l.getFilePackage() == FilePackage.getDefaultFilePackage() ? "-" : l.getFilePackage().getName();
                    System.out.println("RESULT crawl " + tag + " #" + (n++) + " -> " + out(l.getPluginPatternMatcher()) + " name=" + (l.isNameSet() ? l.getName() : null) + " size=" + l.getView().getBytesTotal()
                        + " path=" + l.getRelativeDownloadFolderPath() + " pkg=" + pkg + " fileId=" + l.getStringProperty("INTERNALFILEID") + " pw=" + l.getDownloadPassword());
                }
                System.out.println("RESULT crawl " + tag + " total=" + links.size() + " unanswered=" + answers.size());
            } catch (Throwable e) {
                System.out.println("RESULT crawl " + tag + " error=" + err(e) + " unanswered=" + answers.size());
            }
        }
    }
}
