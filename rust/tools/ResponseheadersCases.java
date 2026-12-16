import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import org.appwork.utils.net.httpconnection.SocketStreamInterface;
import rustanything.RustAnythingJson;

public final class ResponseheadersCases {
    private static final String[][] FIXED = {
        {},
        {"Content-Type: text/html"},
        {"Set-Cookie: a=1", "set-cookie: b=2", "SET-COOKIE: c=3"},
        {"X-A: 1", "X-B: 2", "x-a: 3", "X-C: 4", "X-B: 5"},
        {"Key:value", "Key2:  spaced  ", "Key3 : v", "  Key4: v4", "\tKey5:\tv5\t"},
        {"NoColon", "another line", " ", "Key: v"},
        {":leading", ": empty-key", "Key:", "Key: ", "Key:: double"},
        {"A: b: c", "A:b:c", "Url: http://host.invalid/p?q=1"},
        {"X-Bytes: \u00e9\u00ff\u0080", "X-\u00c4: v", "\u00c4\u00e4: w"},
        {"Kelvin: 1", "kelvin: 2", "Id: 3", "SS: 4"},
        {"Content-Length: 12", "Transfer-Encoding: chunked", "Connection: close"},
        {"X-Ctl: a\u0000b", "X-Tab:\tvalue", "X-Vt: \u000bv\u000b", "\u0001: c"},
        {"Folded: a", " continuation", "\tmore"},
        {"Dup: 1", "Dup: 1", "dup: 1"},
        {"Content-Type: a", "Content-Length: x", "content-type: b"}
    };
    private static final String[] NAMES = {"Content-Type", "Set-Cookie", "X-Test", "Location", "Content-Length", "Server", "X-A", "Kelvin", "Id", "SS", "A", ""};
    private static final String[] VALUES = {"", "text/html", "a b", "1", "synthetic.invalid", "http://host.invalid/p", " padded ", "x;y=z", "a:b", ": c"};
    private static final String[] SEPS = {": ", ":", " : ", ":  ", "\t:\t", " :", "::"};
    private static final String[] EXTRA = {"Kelvin", "\u212Aelvin", "\u0130d", "\u0131d", "id", "ID", "ss", "\u00df", "missing", "", " ", "X-\u00c4", "X-%C4", "Set-Cookie ", "content-type", "CONTENT-TYPE"};

    static final class Probe extends HTTPConnectionImpl {
        Probe(URL url) {
            super(url);
        }

        void feed(byte[] response) throws Exception {
            connectionSocket = new SocketStreamInterface() {
                private final InputStream in = new ByteArrayInputStream(response);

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
            connectInputStream();
        }

        String decode(byte[] bytes) throws Exception {
            return fromBytes(bytes, -1, -1);
        }
    }

    private static String rand(Random random) {
        var sb = new StringBuilder();
        int kind = random.nextInt(10);
        String name = NAMES[random.nextInt(NAMES.length)];
        if (random.nextInt(3) == 0) name = random.nextBoolean() ? name.toLowerCase() : name.toUpperCase();
        if (kind == 0) {
            for (int i = random.nextInt(6) + 1; i > 0; i--) {
                int c = random.nextInt(256);
                if (c == '\r' || c == '\n') c = 'x';
                sb.append((char) c);
            }
            return sb.toString();
        }
        if (random.nextInt(8) == 0) sb.append(random.nextBoolean() ? " " : "\t");
        sb.append(name);
        if (kind == 1) return sb.toString();
        sb.append(SEPS[random.nextInt(SEPS.length)]);
        sb.append(VALUES[random.nextInt(VALUES.length)]);
        if (random.nextInt(6) == 0) sb.append((char) (128 + random.nextInt(128)));
        return sb.toString();
    }

    private static Object record(String[] lines, boolean bareNewlines) throws Exception {
        var probe = new Probe(new URL("http://host.invalid/"));
        var block = new ByteArrayOutputStream();
        for (int i = 0; i < lines.length; i++) {
            if (i > 0) block.write((bareNewlines && i % 2 == 1 ? "\n" : "\r\n").getBytes(StandardCharsets.ISO_8859_1));
            block.write(lines[i].getBytes(StandardCharsets.ISO_8859_1));
        }
        byte[] blockBytes = block.toByteArray();
        var response = new ByteArrayOutputStream();
        response.write("HTTP/1.1 200 OK\r\n".getBytes(StandardCharsets.ISO_8859_1));
        response.write(blockBytes);
        response.write((lines.length == 0 ? "\r\n" : "\r\n\r\n").getBytes(StandardCharsets.ISO_8859_1));
        var out = new LinkedHashMap<String, Object>();
        out.put("lines", Arrays.asList(lines));
        out.put("block", probe.decode(blockBytes));
        try {
            probe.feed(response.toByteArray());
            var entries = new ArrayList<Object>();
            for (Map.Entry<String, List<String>> e : probe.getHeaderFields().entrySet()) entries.add(Arrays.asList(e.getKey(), e.getValue()));
            out.put("entries", entries);
            var keys = new ArrayList<String>();
            for (String line : lines) {
                int idx = line.indexOf(':');
                if (idx > 0) {
                    String k = line.substring(0, idx).trim();
                    keys.add(k);
                    keys.add(k.toUpperCase());
                    keys.add(k.toLowerCase());
                }
            }
            keys.addAll(Arrays.asList(EXTRA));
            var queries = new ArrayList<Object>();
            for (String k : keys) queries.add(Arrays.asList(k, probe.getHeaderField(k), probe.getHeaderFields(k)));
            out.put("queries", queries);
            out.put("code", probe.getResponseCode());
        } catch (Exception e) {
            out.put("error", e.getClass().getName());
        }
        return out;
    }

    public static void main(String[] args) throws Exception {
        var stdout = System.out;
        System.setOut(System.err);
        var cases = new ArrayList<Object>();
        if (args.length == 0) {
            for (String[] lines : FIXED) {
                cases.add(record(lines, false));
                cases.add(record(lines, true));
            }
            var random = new Random(16122028L);
            for (int i = 0; i < 226; i++) cases.add(randomCase(random));
        } else {
            var random = new Random(Long.parseLong(args[0]));
            for (int i = 0; i < 256; i++) cases.add(randomCase(random));
        }
        for (Object c : cases) stdout.println(RustAnythingJson.write(c));
        stdout.flush();
    }

    private static Object randomCase(Random random) throws Exception {
        String[] lines = new String[random.nextInt(8)];
        for (int i = 0; i < lines.length; i++) lines[i] = rand(random);
        return record(lines, random.nextBoolean());
    }
}
