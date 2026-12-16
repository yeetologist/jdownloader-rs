import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.PrintStream;
import java.util.Arrays;
import java.util.Random;
import org.appwork.utils.net.LimitedInputStream;
import rustanything.RustAnythingJson;

public final class FixedbodyCases {
    private static final int[] SIZES = {0, 1, 5, 16, 100};
    private static final int[] FRAGMENTS = {1, 3, 7, 64};
    private static final long[] LENGTHS = {0, 1, 4, 5, 16, 17, 100, 101};
    private static final int[] LIMITS = {0, 5, 16, 1000};

    private static final class Fragmented extends InputStream {
        private final ByteArrayInputStream in;
        private final int fragment;

        Fragmented(byte[] data, int fragment) {
            this.in = new ByteArrayInputStream(data);
            this.fragment = fragment;
        }

        @Override
        public int read() {
            return in.read();
        }

        @Override
        public int read(byte[] b, int off, int len) {
            return in.read(b, off, Math.min(len, fragment));
        }

        int remaining() {
            return in.available();
        }
    }

    private static void record(PrintStream out, int size, int fragment, long length, int limit) throws Exception {
        byte[] data = new byte[size];
        for (int i = 0; i < size; i++) data[i] = (byte) (i * 37 + 11);
        Fragmented source = new Fragmented(data, fragment);
        LimitedInputStream limited = new LimitedInputStream(source, length);
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        byte[] buffer = new byte[8];
        String error = null;
        try {
            int n;
            while ((n = limited.read(buffer, 0, buffer.length)) != -1) body.write(buffer, 0, n);
        } catch (Exception e) {
            error = e.getClass().getName();
        }
        StringBuilder hex = new StringBuilder();
        for (byte b : body.toByteArray()) hex.append(String.format("%02x", b & 0xff));
        out.println(RustAnythingJson.write(Arrays.asList(size, fragment, length, limit, hex.toString(),
            limited.isValidEOF(), source.remaining(), error)));
    }

    public static void main(String[] args) throws Exception {
        PrintStream out = System.out;
        System.setOut(System.err);
        if (args.length == 0) {
            for (int size : SIZES) for (int fragment : FRAGMENTS) for (long length : LENGTHS) for (int limit : LIMITS)
                record(out, size, fragment, length, limit);
        } else {
            Random rng = new Random(Long.parseLong(args[0]));
            for (int i = 0; i < 256; i++) {
                record(out, rng.nextInt(130), 1 + rng.nextInt(70), rng.nextInt(140), rng.nextInt(150));
            }
        }
        out.flush();
    }
}
