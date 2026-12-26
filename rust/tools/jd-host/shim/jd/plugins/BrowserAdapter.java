package jd.plugins;

import java.io.IOException;
import java.io.InputStream;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.parser.html.Form;
import jd.plugins.download.DownloadInterface;
import jd.plugins.download.Downloadable;
import jdhost.HttpTape;
import org.appwork.net.protocol.http.HTTPConstants;
import jd.controlling.downloadcontroller.ManagedThrottledConnectionHandler;
import jd.plugins.download.DownloadLinkDownloadable;

public class BrowserAdapter {
    public static final int ERROR_REDIRECTED = -1;

    public BrowserAdapter() {
    }

    public static DownloadInterface openDownload(final Browser br, DownloadLink downloadLink, String link) throws Exception {
        return openDownload(br, downloadLink, br.createRequest(link), false, 1);
    }

    public static DownloadInterface openDownload(final Browser br, final DownloadLink downloadLink, final Request request, final boolean resume, final int chunks) throws Exception {
        return openImpl(br, downloadLink, request, resume, chunks);
    }

    public static DownloadInterface openDownload(Browser br, Downloadable downloadable, Request request, boolean resume, int chunks) throws Exception {
        DownloadLink link = downloadable instanceof DownloadLinkDownloadable ? ((DownloadLinkDownloadable) downloadable).getDownloadLink() : null;
        return openImpl(br, link, request, resume, chunks);
    }

    public static DownloadInterface openDownload(Browser br, DownloadLink downloadLink, String url, String postdata, boolean resume, int chunks) throws Exception {
        return openDownload(br, downloadLink, br.createPostRequest(url, postdata), resume, chunks);
    }

    public static DownloadInterface openDownload(Browser br, DownloadLink downloadLink, String link, boolean resume, int chunks) throws Exception {
        return openDownload(br, downloadLink, br.createRequest(link), resume, chunks);
    }

    public static DownloadInterface openDownload(Browser br, DownloadLink downloadLink, Form form, boolean resume, int chunks) throws Exception {
        return openDownload(br, downloadLink, br.createRequest(form), resume, chunks);
    }

    private static DownloadInterface openImpl(Browser br, DownloadLink link, Request initial, boolean resume, int chunks) throws Exception {
        String originalUrl = br.getURL();
        Request req = initial;
        int maxRedirects = 10;
        while (maxRedirects-- > 0) {
            URLConnectionAdapter con = br.openRequestConnection(req, false);
            if (con.getRequest().getLocation() == null) {
                return new RecordingDownload(link, req, con, resume, chunks);
            }
            con.disconnect();
            req = br.createRedirectFollowingRequest(req);
            if (originalUrl != null) {
                req.getHeaders().put(HTTPConstants.HEADER_REQUEST_REFERER, originalUrl);
            }
        }
        throw new PluginException(LinkStatus.ERROR_PLUGIN_DEFECT, "Redirectloop");
    }

    private static final class RecordingDownload extends DownloadInterface {
        private final DownloadLink link;
        private final Request request;
        private final URLConnectionAdapter connection;
        private final boolean resume;
        private final int chunks;

        RecordingDownload(DownloadLink link, Request request, URLConnectionAdapter connection, boolean resume, int chunks) {
            this.link = link;
            this.request = request;
            this.connection = connection;
            this.resume = resume;
            this.chunks = chunks;
        }

        @Override
        public ManagedThrottledConnectionHandler getManagedConnetionHandler() {
            return null;
        }

        @Override
        public URLConnectionAdapter connect(Browser b) throws Exception {
            return connection;
        }

        @Override
        public long getTotalLinkBytesLoadedLive() {
            return 0;
        }

        @Override
        public boolean startDownload() throws Exception {
            try {
                InputStream in = connection.getInputStream();
                if (in != null) {
                    in.readAllBytes();
                }
            } catch (IOException ignore) {
            } finally {
                connection.disconnect();
            }
            HttpTape tape = HttpTape.current();
            if (tape != null) {
                String method = request.getRequestMethod() != null ? request.getRequestMethod().name() : "GET";
                String filename = link == null ? null : (link.getFinalFileName() != null ? link.getFinalFileName() : link.getName());
                tape.recordPlan(new HttpTape.Plan(
                    connection.getURL().toExternalForm(),
                    method,
                    resume,
                    chunks,
                    filename
                ));
            }
            return true;
        }

        @Override
        public URLConnectionAdapter getConnection() {
            return connection;
        }

        @Override
        public void stopDownload() {
        }

        @Override
        public boolean externalDownloadStop() {
            return false;
        }

        @Override
        public long getStartTimeStamp() {
            return 0;
        }

        @Override
        public void close() {
            connection.disconnect();
        }

        @Override
        public Downloadable getDownloadable() {
            return null;
        }

        @Override
        public boolean isResumedDownload() {
            return false;
        }
    }
}
