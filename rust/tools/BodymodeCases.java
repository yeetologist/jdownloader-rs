import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PrintStream;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import org.appwork.utils.net.httpconnection.HTTPOutputStream;
import org.appwork.utils.net.httpconnection.RequestMethod;
import org.appwork.utils.net.httpconnection.SocketStreamInterface;
import rustanything.RustAnythingJson;

public final class BodymodeCases {
    private static final String[] METHODS = {"GET", "POST", "HEAD"};
    private static final int[] STATUS = {200, 204, 304, 205, 206, 301, 404, 500};
    private static final String[] LENGTHS = {
        null, "0", "3", "5", "  2 ", "99", "abc", "-1", "+3", "", "99999999999999999999", "9223372036854775807", "1x", "007"
    };
    private static final String[] BODIES = {"", "hello", "0\r\n\r\n", "3\r\nabc\r\n0\r\n\r\n", "\u00ff\u0000ab", "xy"};
    private static PrintStream out;

    private static final class Offline extends HTTPConnectionImpl {
        private final byte[] data;

        Offline(byte[] data, String method) throws Exception {
            super(new URL("http://bodymode.invalid/"));
            this.data = data;
            setRequestMethod(RequestMethod.valueOf(method));
            outputStream = new HTTPOutputStream(new ByteArrayOutputStream());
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

        String run(boolean chunked) throws Exception {
            connectInputStream();
            if (chunked && !"HEAD".equals(getRequestMethod().name())) return null;
            return hex(getRawInputStream().readAllBytes());
        }
    }

    private static String hex(byte[] bytes) {
        StringBuilder sb = new StringBuilder();
        for (byte b : bytes) sb.append(String.format("%02x", b & 0xff));
        return sb.toString();
    }

    private static void record(String method, int status, String length, boolean chunked, String body) {
        StringBuilder head = new StringBuilder("HTTP/1.1 ").append(status).append(" X\r\nX-Case: 1\r\n");
        if (length != null) head.append("Content-Length: ").append(length).append("\r\n");
        if (chunked) head.append("Transfer-Encoding: Chunked\r\n");
        head.append("\r\n").append(body);
        byte[] data = head.toString().getBytes(StandardCharsets.ISO_8859_1);
        Object result = null;
        String error = null;
        try {
            result = new Offline(data, method).run(chunked);
        } catch (Throwable e) {
            error = e.getClass().getName();
        }
        String bodyHex = hex(body.getBytes(StandardCharsets.ISO_8859_1));
        out.println(RustAnythingJson.write(Arrays.asList(Arrays.asList(method, status, length, chunked, bodyHex), result, error)));
    }

    public static void main(String[] args) throws Exception {
        out = System.out;
        System.setOut(System.err);
        if (args.length == 0) {
            int i = 0;
            for (String method : METHODS) for (int status : STATUS) for (String length : LENGTHS) {
                record(method, status, length, i % 7 == 0, BODIES[i % BODIES.length]);
                i++;
            }
            out.flush();
            System.exit(0);
        }
        Random rng = new Random(Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            String length = rng.nextInt(3) == 0 ? String.valueOf(rng.nextInt(9)) : LENGTHS[rng.nextInt(LENGTHS.length)];
            record(METHODS[rng.nextInt(METHODS.length)], STATUS[rng.nextInt(STATUS.length)], length, rng.nextInt(5) == 0,
                BODIES[rng.nextInt(BODIES.length)]);
        }
        out.flush();
        System.exit(0);
    }
}
