#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export TMPDIR="$scratch" CARGO_NET_OFFLINE=true
cat > "$scratch/LinkStatus.java" <<'JAVA'
package jd.plugins;
public class LinkStatus { public static final int ERROR_PLUGIN_DEFECT = 1; }
JAVA
cat > "$scratch/PluginException.java" <<'JAVA'
package jd.plugins;
public class PluginException extends Exception { public PluginException(int code) {} }
JAVA
cat > "$scratch/Downloadable.java" <<'JAVA'
package jd.plugins.download;
public class Downloadable {
    public String getName() { return "synthetic"; }
    public jd.http.Browser getContextBrowser() { throw new AssertionError(); }
    public void waitForNextConnectionAllowed() throws InterruptedException { throw new AssertionError(); }
    public boolean isInterrupted() { return false; }
}
JAVA
cat > "$scratch/HTTPDownloader.java" <<'JAVA'
package jd.plugins.download.raf;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.plugins.download.Downloadable;
import org.appwork.utils.logging2.extmanager.DevNullLogger;
import org.appwork.utils.net.throttledconnection.SimpleThrottledConnectionHandler;

public class HTTPDownloader {
    enum VALIDATION { CONTENT_LENGTH }
    interface VALIDATION_RESULT {
        boolean isOk();
        int countOk();
        int countFailed();
        boolean hasFailed(VALIDATION field);
    }
    Request getRequest() { throw new AssertionError(); }
    boolean isInitialConnectFollowingEnabled(Request request) { throw new AssertionError(); }
    VALIDATION_RESULT validateConnection(URLConnectionAdapter con) { throw new AssertionError(); }
    DevNullLogger getLogger() { return new DevNullLogger(); }
    boolean externalDownloadStop() { return false; }
    int getRequestTimeout() { return 1000; }
    int getReadTimeout() { return 1000; }
    long getVerifiedFileSize() { return 8; }
    void updateCacheMapSize(URLConnectionAdapter con) {}
    void onChunkFinished(HTTPChunk chunk) {}
    byte[] getChunkBuffer(HTTPChunk chunk) { return new byte[3]; }
    long write(HTTPChunk chunk, byte[] bytes, int size, long position) { return size; }
    final SimpleThrottledConnectionHandler handler = new SimpleThrottledConnectionHandler("offline");
    SimpleThrottledConnectionHandler getManagedConnetionHandler() { return handler; }

    public static String run(URLConnectionAdapter con, boolean open) {
        ChunkRange range = new ChunkRange(4, open ? null : 7L);
        con.setRequestProperty("Range", range.getRangeHeaderContent(false));
        HTTPChunk chunk = new HTTPChunk(range, con, new HTTPDownloader(), new Downloadable());
        chunk.run();
        return range.getRangeHeaderContent(false) + ":" + chunk.getError() + ":" + range.getLoaded() + ":" + range.isValidLoaded();
    }
}
JAVA
cp='svn_browser/libs/*:svn_utils/libs/*:svn_utils/dev_libs/*'
raf=svn_trunk/src/jd/plugins/download/raf
javac -proc:none -encoding UTF-8 -d "$scratch/classes" -classpath "$cp" \
    -sourcepath svn_browser/src:svn_utils/src "$scratch"/*.java \
    "$raf"/{ChunkRange,HTTPChunk}.java rust/tools/RangeflowCases.java \
    rust/ports/edit-distance/java/rustanything/RustAnythingJson.java
java -Djava.awt.headless=true -Duser.home="$scratch" -Djava.io.tmpdir="$scratch" \
    -cp "$scratch/classes:$cp" RangeflowCases "$scratch/actual.jsonl" > "$scratch/java.log"
cmp rust/fixtures/rangeflow.jsonl "$scratch/actual.jsonl"
cargo test --locked --offline --manifest-path rust/Cargo.toml -p jd-download --test rangeflow
