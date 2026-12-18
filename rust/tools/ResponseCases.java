import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PrintStream;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import org.appwork.utils.net.httpconnection.SocketStreamInterface;
import rustanything.RustAnythingJson;

public final class ResponseCases {
    private static final String[] STATUS = {
        "HTTP/1.1 200 OK", "HTTP/1.0 404 Not Found", "http/1.1 301 Moved Permanently", "HTTP/1.1 200", "HTTP/1.1  503   Busy now  ",
        "HTTP/1.1 204 No Content", "HTTP/1.1200 OK", "HTTP/2 302 Found", "ICY 200 OK", "HTTP/1.1 99999999999 Big", "<html>",
        "", " HTTP/1.1 201 Created", "HTTP/1.1 418 I\u00e9m", "HTTP/1.1\t500\tError"
    };
    private static final String[][] HEADERS = {
        {}, {"Content-Type: text/plain"}, {"Content-Length: 5"}, {"content-length:3"}, {"Content-Length: 0", "X-A: b"},
        {"Content-Length: 99"}, {"Content-Length: abc"}, {"Content-Length: 2", "Content-Length: 4"}, {"X-Bin: a\u00ffb"},
        {"NoColon"}, {"Content-Length: 99999999999999999999"}, {":empty", "Content-Length:  4  "}, {"X-Spaces :  v  "}
    };
    private static final byte[][] BODIES = {
        {}, "hello".getBytes(StandardCharsets.US_ASCII), {0, (byte) 0xff, '\r', '\n', 1, 2, 3}, "a\n\nb".getBytes(StandardCharsets.US_ASCII),
        "\r\n\r\nrest".getBytes(StandardCharsets.US_ASCII)
    };
    private static final String[] ENDS = {"\r\n", "\n"};
    private static PrintStream out;

    private static final class Offline extends HTTPConnectionImpl {
        private final byte[] data;
        private String block = "";

        Offline(byte[] data) throws Exception {
            super(new URL("http://response.invalid/"));
            this.data = data;
        }

        @Override
        protected SocketStreamInterface getConnectionSocket() {
            return new SocketStreamInterface() {
                private final InputStream in = new ByteArrayInputStream(data);

                public Socket getSocket() {
                    return null;
                }

                public InputStream getInputStream() {
                    return in;
                }

                public OutputStream getOutputStream() {
                    return new ByteArrayOutputStream();
                }

                public void close() {
                }
            };
        }

        @Override
        protected String fromBytes(byte[] bytes, int start, int end) throws java.io.IOException {
            block = super.fromBytes(bytes, start, end);
            return block;
        }

        List<Object> run() throws Exception {
            connectInputStream();
            byte[] body = getRawInputStream().readAllBytes();
            return Arrays.asList(getResponseCode(), getResponseMessage(), String.join("\n", block.split("(\r\n)|(\n)")), hex(body));
        }
    }

    private static String hex(byte[] bytes) {
        StringBuilder sb = new StringBuilder();
        for (byte b : bytes) sb.append(String.format("%02x", b & 0xff));
        return sb.toString();
    }

    private static byte[] build(String status, String[] headers, String end, byte[] body) {
        ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        StringBuilder head = new StringBuilder(status).append(end);
        for (String header : headers) head.append(header).append(end);
        if (!status.isEmpty() || headers.length > 0) head.append(end);
        buffer.writeBytes(head.toString().getBytes(StandardCharsets.ISO_8859_1));
        buffer.writeBytes(body);
        return buffer.toByteArray();
    }

    private static void record(byte[] data) {
        Object result = null;
        String error = null;
        try {
            result = new Offline(data).run();
        } catch (Throwable e) {
            error = e.getClass().getName();
        }
        out.println(RustAnythingJson.write(Arrays.asList(hex(data), result, error)));
    }

    public static void main(String[] args) throws Exception {
        out = System.out;
        System.setOut(System.err);
        if (args.length == 0) {
            for (int s = 0; s < STATUS.length; s++) for (int h = 0; h < HEADERS.length; h++) {
                record(build(STATUS[s], HEADERS[h], ENDS[(s + h) % 2], BODIES[(s * 3 + h) % BODIES.length]));
            }
            record("HTTP/1.1 200 OK".getBytes(StandardCharsets.US_ASCII));
            record("HTTP/1.1 200 OK\r\nContent-Length: 1\n\r\nxy".getBytes(StandardCharsets.US_ASCII));
            out.flush();
            System.exit(0);
        }
        Random rng = new Random(Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            int count = rng.nextInt(4);
            List<String> headers = new ArrayList<>();
            for (int k = 0; k < count; k++) headers.addAll(Arrays.asList(HEADERS[rng.nextInt(HEADERS.length)]));
            byte[] body = new byte[rng.nextInt(12)];
            rng.nextBytes(body);
            if (rng.nextBoolean()) body = BODIES[rng.nextInt(BODIES.length)];
            String[] list = headers.toArray(new String[0]);
            if (rng.nextInt(5) == 0) list = new String[] {"Content-Length: " + body.length};
            record(build(STATUS[rng.nextInt(STATUS.length)], list, ENDS[rng.nextInt(2)], body));
        }
        out.flush();
        System.exit(0);
    }
}
