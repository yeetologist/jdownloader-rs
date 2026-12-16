import java.io.ByteArrayInputStream;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import org.appwork.utils.net.httpconnection.HTTPConnectionUtils;
import org.appwork.utils.net.httpconnection.SocketStreamInterface;
import rustanything.RustAnythingJson;

public final class ExchangeCases extends HTTPConnectionImpl {
    private static final int[] CODES = {200, 206, 302, 307, 404, 503};

    private ExchangeCases(byte[] data) throws Exception {
        super(URI.create("https://example.invalid/start").toURL());
        connectionSocket = new SocketStreamInterface() {
            public ByteArrayInputStream getInputStream() { return new ByteArrayInputStream(data); }
            public java.net.Socket getSocket() { throw new AssertionError(); }
            public java.io.OutputStream getOutputStream() { throw new AssertionError(); }
            public void close() {}
        };
        setAllowedResponseCodes(new int[]{404});
        connectInputStream();
    }

    private static void record(int code, int id) throws Exception {
        String body = "payload-" + id;
        String message = "HTTP/1.1 " + code + " Sample\r\nContent-Length: " + body.length() + "\r\n"
            + (code == 206 ? "Content-Range: bytes 0-" + (body.length()-1) + "/1024\r\n" : "")
            + (code / 100 == 3 ? "Location: /next/" + id + "\r\n" : "")
            + (id % 2 == 0 ? "Content-Type: text/plain; charset=\"UTF-8\"\r\n" : "")
            + "Content-Disposition: attachment; filename=\"sample-" + id + ".txt\"\r\n"
            + "Set-Cookie: a=" + id + "; Path=/\r\nset-cookie: b=test; Secure\r\n\r\n" + body;
        var r = new ExchangeCases(message.getBytes(StandardCharsets.US_ASCII));
        var row = new LinkedHashMap<String,Object>();
        row.put("message", message);
        row.put("status", r.getResponseCode());
        row.put("ok", r.isOK());
        row.put("type", r.getContentType());
        row.put("charset", r.getCharset());
        row.put("length", r.getContentLength());
        row.put("complete", r.getCompleteContentLength());
        row.put("filename", HTTPConnectionUtils.getFileNameFromDispositionHeader(r.getHeaderField("Content-Disposition")));
        row.put("location", r.getHeaderField("Location"));
        row.put("cookies", r.getHeaderFields("Set-Cookie"));
        row.put("body", HexFormat.of().formatHex(r.inputStream.readAllBytes()));
        System.out.println(RustAnythingJson.write(row));
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 1 && args[0].equals("bench")) {
            byte[] data = ("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Type: text/plain; charset=UTF-8\r\n"
                + "X-Test: first\r\nx-test: second\r\n\r\nhello").getBytes(StandardCharsets.US_ASCII);
            for (int round = 0; round < 6; round++) {
                long start = System.nanoTime();
                long sum = 0;
                for (int i = 0; i < 2000; i++) {
                    var r = new ExchangeCases(data);
                    sum += r.getResponseCode() + r.getHeaderFields("X-Test").size() + r.getCharset().length()
                        + r.getContentLength() + r.inputStream.readAllBytes().length;
                }
                System.out.println(sum + " " + (System.nanoTime() - start) / 2000);
            }
        } else if (args.length == 0) {
            for (int code : CODES) for (int id : new int[]{0, 123}) record(code, id);
        } else {
            var rng = new Random(Long.parseLong(args[0]));
            for (int i=0;i<256;i++) record(CODES[rng.nextInt(CODES.length)],rng.nextInt(100000));
        }
    }
}
