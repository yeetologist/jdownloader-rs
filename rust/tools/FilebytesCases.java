import java.io.ByteArrayOutputStream;
import java.io.File;
import java.net.URL;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Random;
import jd.http.requests.FormData;
import jd.http.requests.PostFormDataRequest;
import rustanything.RustAnythingJson;

public final class FilebytesCases {
    private static String next = "";

    private static final class Probe extends PostFormDataRequest {
        Probe() throws Exception {
            super(new URL("http://example.invalid/upload"));
        }

        @Override
        protected String generateBoundary() {
            return next;
        }

        byte[] bytes(FormData data) throws Exception {
            var out = new ByteArrayOutputStream();
            write(data, out);
            return out.toByteArray();
        }
    }

    private static final String[] BOUNDARIES = {"--", "--x", "-----------------------------1234567890", "--a b", "--汉字", "--😀", "", "x"};
    private static final String[] KEYS = {"", "f", "file", "a b", "x=y", "q\"t", "汉字", "é", "😀", "a\r\nb", "n;m"};
    private static final String[] NAMES = {"", "a.bin", "dir/sub/x.txt", "C:\\x\\y.dat", "q\"t.bin", "汉字 😀.bin", " sp ", "a\nb", "%20.png"};
    private static final String[] MIMES = {"application/octet-stream", "", "text/plain", "image/png", "text/plain; charset=UTF-8", "x/汉字", "a\r\nb"};

    private static String hex(byte[] bytes) {
        var sb = new StringBuilder();
        for (byte b : bytes) sb.append(String.format("%02x", b & 0xff));
        return sb.toString();
    }

    private static void record(String boundary, String key, String filename, String mime, byte[] data) throws Exception {
        var dir = new File(System.getProperty("java.io.tmpdir"), "filebytes-cases");
        dir.mkdirs();
        var file = new File(dir, "synthetic.bin");
        Files.write(file.toPath(), data);
        next = boundary;
        byte[] out;
        try {
            out = new Probe().bytes(new FormData(key, filename, mime, file));
        } finally {
            Files.delete(file.toPath());
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(boundary, key, filename, mime, hex(data), hex(out))));
    }

    private static byte[] filled(int length, Random rng) {
        byte[] bytes = new byte[length];
        rng.nextBytes(bytes);
        return bytes;
    }

    private static byte[] data(Random rng) {
        int pick = rng.nextInt(16);
        return filled(pick == 0 ? 1020 + rng.nextInt(40) : pick < 4 ? rng.nextInt(300) : rng.nextInt(12), rng);
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) {
            var fill = new Random(91);
            byte[][] fixed = {{}, {0}, {(byte) 0xff, (byte) 0xfe}, "\r\n--x--\r\n".getBytes("UTF-8"), {(byte) 0xc3, 0x28, (byte) 0xed, (byte) 0xa0, (byte) 0x80}};
            for (String boundary : BOUNDARIES) for (byte[] d : fixed) record(boundary, "file", "a.bin", "application/octet-stream", d);
            for (int length : new int[] {1023, 1024, 1025, 2048, 2049}) record("--x", "file", "a.bin", "application/octet-stream", filled(length, fill));
            for (String key : KEYS) for (String name : NAMES) record("--b", key, name, "text/plain", new byte[] {1, 2, 3});
            for (String mime : MIMES) record("--m", "k", "f", mime, new byte[] {'z'});
        }
        var rng = new Random(args.length == 0 ? 160317 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            record(BOUNDARIES[rng.nextInt(BOUNDARIES.length)] + (rng.nextBoolean() ? "" : Long.toString(rng.nextLong() & 0xffffffffL)),
                KEYS[rng.nextInt(KEYS.length)], NAMES[rng.nextInt(NAMES.length)], MIMES[rng.nextInt(MIMES.length)], data(rng));
        }
    }
}
