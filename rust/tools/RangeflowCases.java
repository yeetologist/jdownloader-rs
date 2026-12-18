import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.io.PrintWriter;
import java.lang.reflect.Method;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.List;
import jd.http.URLConnectionAdapter;
import jd.http.URLConnectionAdapterDirectImpl;
import rustanything.RustAnythingJson;

public final class RangeflowCases extends URLConnectionAdapterDirectImpl {
    private final String body;

    private RangeflowCases(int status, String range, String length, String extra, String body) throws Exception {
        super(URI.create("http://range.invalid/").toURL());
        this.body = body;
        httpResponseCode = status;
        if (!range.isEmpty()) headers.put("Content-Range", List.of(range.split(";")));
        if (!length.isEmpty()) headers.put("Content-Length", List.of(length.split(";")));
        if (!extra.equals("missing")) headers.put("ETag", List.of(extra.equals("changed") ? "\"v2\"" : "\"v1\""));
        if (extra.equals("gzip")) headers.put("Content-Encoding", List.of("gzip"));
        if (extra.equals("chunked")) headers.put("Transfer-Encoding", List.of("chunked"));
        if (extra.equals("multipart")) headers.put("Content-Type", List.of("multipart/byteranges"));
    }

    @Override
    public InputStream getInputStream() {
        return new ByteArrayInputStream(body.getBytes(StandardCharsets.US_ASCII));
    }

    private static void cases(PrintWriter out, Method run, boolean open) throws Exception {
        String full = "bytes 4-7/8";
        String[][] cases = {
            {"exact", "206", full, "4", "", "efgh"},
            {"stream", "206", full, "", "chunked", "efgh"},
            {"ignored", "200", "", "8", "", "abcdefgh"},
            {"ok-range", "200", full, "4", "", "efgh"},
            {"precondition", "412", full, "4", "", "efgh"},
            {"unavailable", "503", full, "4", "", "efgh"},
            {"inside", "416", "bytes */8", "0", "", ""},
            {"at-end", "416", "bytes */4", "0", "", ""},
            {"no-range", "206", "", "4", "", "efgh"},
            {"no-fields", "206", "", "", "", "efgh"},
            {"no-range-short", "206", "", "3", "", "efg"},
            {"unknown", "206", "bytes 4-7/*", "4", "", "efgh"},
            {"missing-end", "206", "bytes 4-/8", "4", "", "efgh"},
            {"braces", "206", "bytes 4-7/{8}", "4", "", "efgh"},
            {"wrong-unit", "206", "items 4-7/8", "4", "", "efgh"},
            {"wrong-start", "206", "bytes 3-6/8", "4", "", "defg"},
            {"wrong-total", "206", "bytes 4-7/9", "4", "", "efgh"},
            {"short-range", "206", "bytes 4-6/8", "3", "", "efg"},
            {"reversed", "206", "bytes 4-3/8", "4", "", "efgh"},
            {"outside", "206", "bytes 4-8/8", "5", "", "efghi"},
            {"unsatisfied", "206", "bytes */8", "4", "", "efgh"},
            {"duplicate", "206", full + ";bytes 0-3/8", "4", "", "efgh"},
            {"duplicate-length", "206", full, "4;4", "", "efgh"},
            {"length", "206", full, "3", "", "efgh"},
            {"ambiguous", "206", full, "4", "chunked", "efgh"},
            {"encoded", "206", full, "4", "gzip", "efgh"},
            {"multipart", "206", full, "4", "multipart", "efgh"},
            {"changed", "206", full, "4", "changed", "efgh"},
            {"missing-tag", "206", full, "4", "missing", "efgh"},
            {"truncated", "206", full, "4", "", "efg"},
            {"empty", "206", full, "4", "", ""},
            {"surplus", "206", full, "4", "", "efghi"},
            {"corrupt", "206", full, "4", "", "efgX"}
        };
        for (String[] c : cases) {
            RangeflowCases con = new RangeflowCases(Integer.parseInt(c[1]), c[2], c[3], c[4], c[5]);
            String outcome = (String) run.invoke(null, con, open);
            long[] r = con.getRange();
            String range = r == null ? "none" : r[0] + ":" + r[1] + ":" + r[2];
            out.print(RustAnythingJson.write(List.of(c[0], c[1], c[2], c[3], c[4], c[5], range, outcome)) + "\n");
        }
    }

    public static void main(String[] args) throws Exception {
        Method run = Class.forName("jd.plugins.download.raf.HTTPDownloader").getMethod("run", URLConnectionAdapter.class, boolean.class);
        try (PrintWriter out = new PrintWriter(args[0], StandardCharsets.UTF_8)) {
            cases(out, run, false);
            cases(out, run, true);
            if (out.checkError()) throw new java.io.IOException("fixture write failed");
        }
    }
}
