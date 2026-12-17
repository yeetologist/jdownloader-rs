import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.controlling.downloadcontroller.DiskSpaceReservation;
import jd.controlling.downloadcontroller.ExceptionRunnable;
import jd.controlling.downloadcontroller.ManagedThrottledConnectionHandler;
import jd.http.Browser;
import jd.plugins.*;
import jd.plugins.download.*;
import jd.plugins.download.raf.HTTPDownloader;
import org.appwork.utils.logging2.LogInterface;
import org.appwork.utils.logging2.extmanager.DevNullLogger;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class DownloaderCases {
    static final class Harnessed extends DownloadLinkDownloadable {
        final File out;
        int status;
        HashResult hash;
        final LogInterface log = new DevNullLogger();

        Harnessed(DownloadLink link, Browser br, File out) {
            super(link, br);
            this.out = out;
        }

        @Override public void setLinkStatus(int s) { status = s; }
        @Override public int getLinkStatus() { return status; }
        @Override public void setConnectionHandler(ManagedThrottledConnectionHandler h) {}
        @Override public void removeConnectionHandler(ManagedThrottledConnectionHandler h) {}
        @Override public boolean checkIfWeCanWrite(ExceptionRunnable ok, ExceptionRunnable no) throws Exception { ok.run(); return true; }
        @Override public void lockFiles(File... f) {}
        @Override public void unlockFiles(File... f) {}
        @Override public void setLinkStatusText(String s) {}
        @Override public boolean isInterrupted() { return false; }
        @Override public String getFileOutput() { return out.getAbsolutePath(); }
        @Override public String getFinalFileOutput() { return out.getAbsolutePath(); }
        @Override public void checkAndReserve(DiskSpaceReservation r) {}
        @Override public void free(DiskSpaceReservation r) {}
        @Override public void setHashResult(HashResult r) { hash = r; }
        @Override public void updateFinalFileName() {}
        @Override public void waitForNextConnectionAllowed() {}
        @Override public LogInterface getLogger() { return log; }
        @Override public PluginForHost getPlugin() { return getDownloadLink().getDefaultPlugin(); }
        @Override public void addPluginProgress(PluginProgress p) {}
        @Override public boolean removePluginProgress(PluginProgress p) { return true; }
    }

    static final class Spec {
        String name, body = "abc", mode = "full", type = "application/octet-stream";
        Map<String, String> headers = new LinkedHashMap<>();
        long verified = -1;
        String md5, sha256;
        Spec(String name) { this.name = name; }
        Spec large() { StringBuilder b = new StringBuilder(); for (int i = 0; i < 3 * 1024 * 1024; i++) b.append((char) ('a' + i % 26)); body = b.toString(); return this; }
        Spec mode(String m) { mode = m; return this; }
        Spec body(String b) { body = b; return this; }
        Spec header(String k, String v) { headers.put(k, v); return this; }
        Spec verified(long v) { verified = v; return this; }
        Spec md5(String v) { md5 = v; return this; }
        Spec sha256(String v) { sha256 = v; return this; }
    }

    static final String MD5_ABC = "900150983cd24fb0d6963f7d28e17f72";
    static final String WRONG_MD5 = "0123456789abcdef0123456789abcdef";
    static final String SHA_ABC = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    static List<Spec> specs() {
        return List.of(
            new Spec("plain-200"),
            new Spec("provider-md5-match-200").md5(MD5_ABC).verified(3),
            new Spec("provider-md5-wrong-200").md5(WRONG_MD5).verified(3),
            new Spec("provider-md5-wrong-206").mode("ranges").md5(WRONG_MD5).verified(3),
            new Spec("provider-md5-wrong-nolength").mode("nolength").md5(WRONG_MD5).verified(3),
            new Spec("provider-size-larger-200").verified(5),
            new Spec("provider-size-smaller-200").verified(2),
            new Spec("provider-size-larger-nolength").mode("nolength").verified(5),
            new Spec("provider-size-match-nolength").mode("nolength").verified(3),
            new Spec("user-sha256-wrong-200").sha256("00" + SHA_ABC.substring(2)),
            new Spec("goog-md5-empty").header("X-Goog-Hash", "md5=1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("goog-md5-correct").header("X-Goog-Hash", "md5=kAFQmDzST7DWlj99KOF/cg=="),
            new Spec("goog-md5-zero").header("X-Goog-Hash", "md5=AAAAAAAAAAAAAAAAAAAAAA=="),
            new Spec("goog-crc32c-wrong").header("X-Goog-Hash", "crc32c=AAAAAQ=="),
            new Spec("goog-md5-wrong-206").mode("ranges").header("X-Goog-Hash", "md5=1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("amz-md5-wrong").header("x-amz-meta-md5-hash", WRONG_MD5),
            new Spec("content-md5-wrong-200").header("Content-MD5", "1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("content-md5-wrong-206").mode("ranges").header("Content-MD5", "1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("goog-md5-wrong-user-sha256").sha256(SHA_ABC).header("X-Goog-Hash", "md5=1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("html-200").header("Content-Type", "text/html").body("<html>offline</html>"),
            new Spec("provider-size-smaller-nolength").mode("nolength").verified(2),
            new Spec("goog-crc32c-and-md5").header("X-Goog-Hash", "crc32c=AAAAAQ==,md5=kAFQmDzST7DWlj99KOF/cg=="),
            new Spec("goog-invalid").header("X-Goog-Hash", "md5=???"),
            new Spec("content-sha1-wrong").header("Content-SHA1", "0000000000000000000000000000000000000001"),
            new Spec("content-md5-wrong-nolength").mode("nolength").header("Content-MD5", "1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("content-md5-wrong-streaming").header("Content-MD5", "1B2M2Y8AsgTpgAmY7PhCfg==").header("X-Mod-H264-Streaming", "1"),
            new Spec("content-md5-wrong-provider-md5").md5(MD5_ABC).header("Content-MD5", "1B2M2Y8AsgTpgAmY7PhCfg=="),
            new Spec("plan-3mib-ranges").mode("ranges").large(),
            new Spec("plan-3mib-full").large(),
            new Spec("goog-md5-correct-user-sha256-wrong").sha256("00" + SHA_ABC.substring(2)).header("X-Goog-Hash", "md5=kAFQmDzST7DWlj99KOF/cg==")
        );
    }

    static void serve(Spec spec, HttpExchange ex, List<String> requests) throws IOException {
        String range = ex.getRequestHeaders().getFirst("Range");
        requests.add(range == null ? "-" : range);
        byte[] body = spec.body.getBytes(StandardCharsets.UTF_8);
        Headers h = ex.getResponseHeaders();
        h.add("Content-Type", spec.type);
        spec.headers.forEach(h::set);
        if (spec.mode.equals("ranges")) {
            h.add("Accept-Ranges", "bytes");
            h.add("ETag", "\"v1\"");
            if (range != null && range.startsWith("bytes=")) {
                String[] p = range.substring(6).split("-", -1);
                int from = Integer.parseInt(p[0]);
                int to = p.length > 1 && !p[1].isEmpty() ? Math.min(Integer.parseInt(p[1]), body.length - 1) : body.length - 1;
                byte[] part = Arrays.copyOfRange(body, from, to + 1);
                h.add("Content-Range", "bytes " + from + "-" + to + "/" + body.length);
                ex.sendResponseHeaders(206, part.length);
                ex.getResponseBody().write(part);
                ex.close();
                return;
            }
        }
        ex.sendResponseHeaders(200, spec.mode.equals("nolength") ? 0 : body.length);
        ex.getResponseBody().write(body);
        ex.close();
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        File root = new File(args[0], "downloads");
        root.mkdirs();
        PluginForHost plugin = HostPluginController.getInstance().get("DirectHTTP").newInstance(PluginClassLoader.getInstance().getChild());
        for (Spec spec : specs()) {
            List<String> requests = Collections.synchronizedList(new ArrayList<>());
            HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
            server.createContext("/f", ex -> serve(spec, ex, requests));
            server.start();
            String url = "http://127.0.0.1:" + server.getAddress().getPort() + "/f";
            Browser br = new Browser();
            plugin.setBrowser(br);
            DownloadLink link = new DownloadLink(plugin, spec.name, "DirectHTTP", url, true);
            if (spec.verified >= 0) link.setVerifiedFileSize(spec.verified);
            if (spec.md5 != null) link.setMD5Hash(spec.md5);
            if (spec.sha256 != null) link.setSha256Hash(spec.sha256);
            File out = new File(root, spec.name);
            Harnessed d = new Harnessed(link, br, out);
            final String[] result = {"timeout"};
            Thread worker = new Thread(() -> {
                try {
                    HTTPDownloader dl = new HTTPDownloader(d, br.createGetRequest(url));
                    result[0] = "ok=" + dl.startDownload() + " status=" + d.status;
                } catch (PluginException e) {
                    result[0] = "status=" + e.getLinkStatus() + " msg=" + e.getMessage();
                } catch (Throwable e) {
                    result[0] = "error=" + e.getClass().getSimpleName();
                }
            });
            worker.setDaemon(true);
            worker.start();
            worker.join(10000);
            String outcome = result[0];
            String content = out.exists() && out.length() < 64 ? new String(Files.readAllBytes(out.toPath()), StandardCharsets.UTF_8) : out.exists() ? "large" : "-";
            String unused = out.exists() ? new String(Files.readAllBytes(out.toPath()), StandardCharsets.UTF_8) : "-";
            HashInfo info = link.getHashInfo();
            System.out.println("RESULT " + spec.name + " " + outcome + " published=" + content + " part=" + new File(out + ".part").exists()
                + " hash=" + (info == null ? "-" : info.getType() + (info.isTrustworthy() ? "" : "(untrusted)"))
                + " result=" + (d.hash == null ? "-" : d.hash.match()) + " requests=" + (requests.size() > 3 ? requests.subList(0, 3) + "+more" : requests));
            server.stop(0);
        }
        System.exit(0);
    }
}
