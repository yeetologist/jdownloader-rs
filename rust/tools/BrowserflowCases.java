import java.io.ByteArrayInputStream;
import java.io.OutputStream;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;
import jd.http.Browser;
import jd.http.Cookies;
import jd.http.Request;
import jd.http.RequestHeader;
import jd.http.URLConnectionAdapterDirectImpl;
import jd.http.requests.GetRequest;
import jd.http.requests.HeadRequest;
import jd.http.requests.PostRequest;
import org.appwork.utils.net.HTTPHeader;
import org.appwork.utils.net.httpconnection.HTTPOutputStream;
import org.appwork.utils.net.httpconnection.SocketStreamInterface;
import rustanything.RustAnythingJson;

public final class BrowserflowCases extends Browser {
    private static final String START = "https://shop.example.invalid/cart/start";
    private static final String[] METHODS = {"GET", "HEAD", "POST"};
    private static final int[] STATUS = {201, 301, 302, 303, 307, 308};
    private static final String[] FIRST = {
        "next", "../pay", "/cartoon/item", "//cdn.example.invalid/cart/item",
        "https://other.invalid/cart/item", "https://shop.example.invalid:8443/cart/item"
    };
    private static final String[] SECOND = {
        "finish", "../cart/receipt", "/done", "https://shop.example.invalid/cart/end",
        "https://cdn.example.invalid/cart/end", "https://other.invalid/end"
    };
    private static final java.io.PrintStream OUTPUT = System.out;

    private static final class Response extends URLConnectionAdapterDirectImpl {
        Response(Request request, String message) throws Exception {
            super(request.getURL());
            setRequest(request);
            setRequestMethod(request.getRequestMethod());
            outputStream = new HTTPOutputStream(OutputStream.nullOutputStream());
            var data = new ByteArrayInputStream(message.getBytes(StandardCharsets.US_ASCII));
            connectionSocket = new SocketStreamInterface() {
                public ByteArrayInputStream getInputStream() { return data; }
                public java.net.Socket getSocket() { throw new AssertionError(); }
                public OutputStream getOutputStream() { throw new AssertionError(); }
                public void close() {}
            };
            connectInputStream();
            Field field = Request.class.getDeclaredField("httpConnection");
            field.setAccessible(true);
            field.set(request, this);
        }
    }

    private static RequestHeader headers(List<List<String>> pairs) {
        var headers = new RequestHeader();
        for (var pair : pairs) headers.put(pair.get(0), pair.get(1));
        return headers;
    }

    private Request follow(Request request, String message, List<List<String>> browser, boolean dominant) throws Exception {
        new Response(request, message);
        request.getCookies().add(Cookies.parseSetCookies(request));
        updateCookies(request);
        Request next = createRedirectFollowingRequest(request);
        forwardCookies(next);
        var overrides = headers(browser);
        overrides.setDominant(dominant);
        setHeaders(overrides);
        mergeHeaders(next);
        return next;
    }

    private static String response(int status, String location, String cookies) {
        return "HTTP/1.1 " + status + " Sample\r\nlOcAtIoN: " + location + "\r\n"
            + cookies + "Content-Length: 0\r\n\r\n";
    }

    private static void record(String method, int first, int second, String via, String end, int mode, int id) throws Exception {
        var probe = new BrowserflowCases();
        Request request = switch (method) {
            case "GET" -> new GetRequest(START);
            case "POST" -> new PostRequest(START);
            default -> new HeadRequest(START);
        };
        var initial = List.of(List.of("Accept", "text/plain"), List.of("User-Agent", "fixture-" + id),
            List.of("Accept-Language", "en"));
        request.setHeaders(headers(initial));
        String[] messages = {
            response(first, via, "Set-Cookie: local=" + id + "\r\n"
                + "set-cookie: shared=one; Domain=.example.invalid; Path=/; Secure\r\n"
                + "Set-Cookie: cart=on; Domain=example.invalid; Path=/cart\r\n"),
            response(second, end, "Set-Cookie: step=" + id + "; Path=/\r\n"
                + "set-cookie: shared=two; Domain=example.invalid; Path=/" + ((mode & 4) == 0 ? "" : "; Secure") + "\r\n")
        };
        var steps = new ArrayList<Object>();
        for (int i = 0; i < messages.length; i++) {
            var browser = i == 0 ? List.of(List.of("accept", "text/html"), List.of("Cache-Control", "no-cache"))
                : List.of(List.of("ACCEPT-LANGUAGE", "de"), List.of("Pragma", "no-cache"));
            boolean dominant = (mode & (1 << i)) != 0;
            request = probe.follow(request, messages[i], browser, dominant);
            var merged = new ArrayList<Object>();
            for (HTTPHeader header : request.getHeaders()) merged.add(List.of(header.getKey(), header.getValue()));
            var snapshot = java.util.Arrays.asList(request.getRequestMethod().name(), request.getURL().toString(),
                merged, request.getCookieString());
            steps.add(List.of(messages[i], browser, dominant, snapshot));
        }
        OUTPUT.println(RustAnythingJson.write(List.of(method, START, initial, steps)));
    }

    public static void main(String[] args) throws Exception {
        System.setOut(System.err);
        if (args.length == 0) {
            for (String method : METHODS) {
                for (int i = 0; i < FIRST.length; i++) {
                    record(method, STATUS[i], STATUS[5-i], FIRST[i], SECOND[3], i, i);
                }
            }
        } else {
            var rng = new Random(Long.parseLong(args[0]));
            for (int i = 0; i < 256; i++) {
                record(METHODS[rng.nextInt(METHODS.length)], STATUS[rng.nextInt(STATUS.length)],
                    STATUS[rng.nextInt(STATUS.length)], FIRST[rng.nextInt(FIRST.length)],
                    SECOND[rng.nextInt(SECOND.length)], rng.nextInt(8), rng.nextInt(100000));
            }
        }
    }
}
