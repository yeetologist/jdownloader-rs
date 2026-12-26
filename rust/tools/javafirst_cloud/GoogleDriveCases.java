import java.io.*;
import java.net.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import com.sun.net.httpserver.*;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.*;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.crawler.CrawlerPluginController;
import org.jdownloader.plugins.controller.host.HostPluginController;

public class GoogleDriveCases {
    static int port;

    static Browser loopbackBrowser() {
        return new Browser() {
            @Override
            public Browser cloneBrowser() {
                Browser b = loopbackBrowser();
                b.setFollowRedirects(this.isFollowingRedirects());
                b.setAllowedResponseCodes(this.getAllowedResponseCodes());
                return b;
            }

            @Override
            public URLConnectionAdapter openRequestConnection(Request request, boolean followRedirects) throws IOException {
                String orig = request.getUrl();
                if (orig != null && (orig.startsWith("https://drive.google.com/")
                        || orig.startsWith("https://docs.google.com/")
                        || orig.startsWith("https://drive.usercontent.google.com/")
                        || orig.startsWith("https://clients6.google.com/")
                        || orig.startsWith("https://content.googleapis.com/"))) {
                    URL u = new URL(orig);
                    String local = "http://127.0.0.1:" + port + u.getFile();
                    request.setURL(new URL(local));
                }
                return super.openRequestConnection(request, followRedirects);
            }
        };
    }

    static void reply(HttpExchange ex, int status, String contentType, String body) throws IOException {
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
            String query = ex.getRequestURI().getQuery();
            if (query == null) query = "";
            if (path.equals("/uc")) {
                if (query.contains("id=SynthDriveFile01")) {
                    reply(ex, 200, "application/json",
                        ")]}'\n{\"fileName\":\"alpha.bin\",\"sizeBytes\":4096,\"downloadUrl\":\"https://drive.usercontent.google.com/download?id=SynthDriveFile01&export=download\",\"scanResult\":\"CLEAN_FILE\"}");
                } else if (query.contains("id=SynthDriveQuota1")) {
                    reply(ex, 200, "application/json",
                        ")]}'\n{\"fileName\":\"quota.bin\",\"sizeBytes\":2048,\"scanResult\":\"ERROR\",\"disposition\":\"QUOTA_EXCEEDED\"}");
                } else if (query.contains("id=SynthDriveVirus1")) {
                    reply(ex, 200, "application/json",
                        ")]}'\n{\"fileName\":\"virus.bin\",\"sizeBytes\":512,\"scanResult\":\"ERROR\",\"disposition\":\"FILE_INFECTED_NOT_OWNER\"}");
                } else if (query.contains("id=SynthDrivePriv01")) {
                    reply(ex, 403, "text/html", "<html>forbidden</html>");
                } else {
                    reply(ex, 404, "text/html", "<html>not found</html>");
                }
            } else if (path.equals("/file/d/SynthDriveMiss01/view")) {
                reply(ex, 404, "text/html", "<html>not found</html>");
            } else if (path.equals("/drive/folders/SynthDriveRoot01")) {
                reply(ex, 200, "text/html",
                    "<html><head><title>Drive Root - Google Drive</title></head><body>\"AIzaSySynthKey123456\",\"AIzaSyOtherVal123456\",null</body></html>");
            } else if (path.equals("/drive/folders/SynthDriveEmpty1")) {
                reply(ex, 200, "text/html",
                    "<html><head><title>EmptyDir - Google Drive</title></head><body>\"AIzaSySynthKey123456\",\"AIzaSyOtherVal123456\",null</body></html>");
            } else if (path.equals("/drive/folders/SynthDrivePrivF1")) {
                reply(ex, 403, "text/html", "<html>private</html>");
            } else if (path.equals("/drive/v2beta/files")) {
                if (query.contains("SynthDriveEmpty1")) {
                    reply(ex, 200, "application/json", "{\"items\":[]}");
                } else if (query.contains("pageToken=p2")) {
                    reply(ex, 200, "application/json",
                        "{\"items\":[{\"kind\":\"drive#file\",\"id\":\"SynthDriveFile02\",\"title\":\"beta.bin\",\"fileSize\":\"2048\",\"md5Checksum\":\"0123456789abcdef0123456789abcdef\"}]}");
                } else {
                    reply(ex, 200, "application/json",
                        "{\"nextPageToken\":\"p2\",\"items\":[{\"kind\":\"drive#file\",\"id\":\"SynthDriveFile01\",\"title\":\"alpha.bin\",\"fileSize\":\"4096\",\"resourceKey\":\"0-RkA\"},{\"kind\":\"drive#file\",\"id\":\"SynthDriveSub001\",\"title\":\"SubDir\",\"mimeType\":\"application/vnd.google-apps.folder\"}]}");
                }
            } else {
                reply(ex, 404, "text/html", "<html>404</html>");
            }
        });
        s.start();
        port = s.getAddress().getPort();

        PluginClassLoader.PluginClassLoaderChild loader = PluginClassLoader.getInstance().getChild();
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        PluginForHost host = HostPluginController.getInstance().get("drive.google.com").newInstance(loader);

        java.lang.reflect.Method getMaxChunks = host.getClass().getMethod("getMaxChunks", DownloadLink.class);
        DownloadLink f1 = new DownloadLink(host, null, "drive.google.com", "https://drive.google.com/file/d/SynthDriveFile01/view?resourcekey=0-RkA", true);
        DownloadLink f2 = new DownloadLink(host, null, "drive.google.com", "https://drive.usercontent.google.com/download?id=SynthDriveFile01&export=download", true);
        DownloadLink doc = new DownloadLink(host, null, "drive.google.com", "https://docs.google.com/document/d/SynthDriveDoc001/edit", true);
        System.out.println("RESULT policy domains=" + String.join(",", host.siteSupportedNames())
            + " f1LinkID=" + host.getLinkID(f1)
            + " f2LinkID=" + host.getLinkID(f2)
            + " docLinkID=" + host.getLinkID(doc)
            + " f1Resume=" + host.isResumeable(f1, null)
            + " docResume=" + host.isResumeable(doc, null)
            + " f1Chunks=" + getMaxChunks.invoke(host, f1)
            + " docChunks=" + getMaxChunks.invoke(host, doc)
            + " maxFree=" + host.getMaxSimultanFreeDownloadNum());

        for (String fid : new String[] { "SynthDriveFile01", "SynthDriveQuota1", "SynthDriveVirus1", "SynthDrivePriv01", "SynthDriveMiss01" }) {
            DownloadLink dl = new DownloadLink(host, null, "drive.google.com", "https://drive.google.com/file/d/" + fid + "/view", true);
            host.setBrowser(loopbackBrowser());
            try {
                DownloadLink.AvailableStatus st = host.requestFileInformation(dl);
                System.out.println("RESULT info " + fid + " status=" + st
                    + " name=" + dl.getFinalFileName()
                    + " size=" + dl.getVerifiedFileSize()
                    + " disp=" + dl.getStringProperty("cached_last_disposition_status"));
            } catch (Throwable e) {
                System.out.println("RESULT info " + fid + " error=" + e.getClass().getSimpleName() + ":" + e.getMessage());
            }
        }

        for (String rawUrl : new String[] {
            "https://drive.google.com/drive/folders/SynthDriveRoot01",
            "https://drive.google.com/drive/folders/SynthDriveEmpty1",
            "https://drive.google.com/drive/folders/SynthDrivePrivF1",
            "https://drive.google.com/drive/folders/SynthDriveMissF1"
        }) {
            PluginForDecrypt crawler = CrawlerPluginController.getInstance().get("drive.google.com").newInstance(loader);
            crawler.setBrowser(loopbackBrowser());
            java.lang.reflect.Method m = crawler.getClass().getMethod("decryptIt", CryptedLink.class, jd.controlling.ProgressController.class);
            try {
                List<DownloadLink> links = (List<DownloadLink>) m.invoke(crawler, new CryptedLink(rawUrl, rawUrl), null);
                for (DownloadLink l : links) {
                    System.out.println("RESULT crawl " + rawUrl + " -> " + l.getPluginPatternMatcher()
                        + " name=" + l.getFinalFileName()
                        + " size=" + l.getView().getBytesTotal()
                        + " path=" + l.getRelativeDownloadFolderPath());
                }
            } catch (Throwable e) {
                Throwable c = e instanceof java.lang.reflect.InvocationTargetException ? e.getCause() : e;
                System.out.println("RESULT crawl " + rawUrl + " error=" + c.getClass().getSimpleName() + ":" + c.getMessage());
            }
        }
    }
}
