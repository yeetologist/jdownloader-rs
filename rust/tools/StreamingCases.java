import java.io.ByteArrayInputStream;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import java.io.ByteArrayOutputStream;
import java.util.zip.*;
import org.appwork.utils.net.httpconnection.SocketStreamInterface;
import rustanything.RustAnythingJson;

public final class StreamingCases extends HTTPConnectionImpl {

    private StreamingCases(byte[] data) throws Exception {
        super(URI.create("https://example.invalid/start").toURL());
        connectionSocket = new SocketStreamInterface() {
            public ByteArrayInputStream getInputStream() { return new ByteArrayInputStream(data); }
            public java.net.Socket getSocket() { throw new AssertionError(); }
            public java.io.OutputStream getOutputStream() { throw new AssertionError(); }
            public void close() {}
        };
        setContentDecoded(true);
        connectInputStream();
    }

    @Override public void connect() {}
    @Override protected boolean isConnectionSocketValid() { return true; }

    private static byte[] message(int kind, byte[] payload) throws Exception {
        String encoding = new String[]{"identity", "gzip", "deflate"}[kind % 3];
        var encoded = new ByteArrayOutputStream();
        if (kind % 3 == 0) encoded.write(payload);
        else try (var codec = kind % 3 == 1 ? new GZIPOutputStream(encoded) : new DeflaterOutputStream(encoded)) {
            codec.write(payload);
        }
        var wire = new ByteArrayOutputStream();
        String framing = switch (kind / 3) {
            case 0 -> "Content-Length: " + encoded.size() + "\r\n";
            case 1 -> "Transfer-Encoding: chunked\r\n";
            default -> "";
        };
        wire.write(("HTTP/1.1 200 OK\r\nContent-Encoding: " + encoding + "\r\n" + framing + "\r\n").getBytes(StandardCharsets.US_ASCII));
        if (kind / 3 == 1) {
            byte[] bytes = encoded.toByteArray();
            for (int i=0;i<bytes.length;i+=11) {
                int size = Math.min(11,bytes.length-i);
                wire.write((Integer.toHexString(size)+"\r\n").getBytes(StandardCharsets.US_ASCII));
                wire.write(bytes,i,size);
                wire.write(13); wire.write(10);
            }
            wire.write("0\r\n\r\n".getBytes(StandardCharsets.US_ASCII));
        } else encoded.writeTo(wire);
        return wire.toByteArray();
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 0 && (args[0].equals("bench") || args[0].equals("wire"))) {
            byte[] wire = message(4,"offline replay".repeat(64).getBytes(StandardCharsets.US_ASCII));
            if (args[0].equals("wire")) { System.out.write(wire); System.out.flush(); return; }
            for (int round=0;round<6;round++) {
                long start=System.nanoTime(), sum=0;
                for (int i=0;i<2000;i++) sum += new StreamingCases(wire).getInputStream().readAllBytes().length;
                System.out.println(sum+" "+(System.nanoTime()-start)/2000);
            }
            return;
        }
        var random = new Random(args.length==0 ? 0 : Long.parseLong(args[0]));
        for (int i=0;i<(args.length==0 ? 36 : 256);i++) {
            byte[] data = new byte[args.length==0 ? new int[]{0,1,11,257}[i/9] : random.nextInt(512)];
            random.nextBytes(data);
            byte[] wire = message(i%9,data);
            var row = new LinkedHashMap<String,Object>();
            row.put("wire",HexFormat.of().formatHex(wire));
            row.put("body",HexFormat.of().formatHex(new StreamingCases(wire).getInputStream().readAllBytes()));
            System.out.println(RustAnythingJson.write(row));
        }
    }
}
