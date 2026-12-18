import java.io.PrintStream;
import java.net.URL;
import java.util.Arrays;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import rustanything.RustAnythingJson;

public final class LengthCases {
    private static final int[] STATUSES = {200, 206, 416, 0};
    private static final String[] LENGTHS = {
        null, "", "0", " 42 ", "+5", "-1", "9223372036854775807", "9223372036854775808", "12a", "\u0661\u0662",
        "\t7\n", "1 2", "007", "99999999999999999999"
    };
    private static final String[] RANGES = {
        null, "", "bytes 0-99/100", "bytes 0-99/*", "bytes 5-/100", "bytes 5-/*", "bytes */100", "bytes */*", "* /55",
        "bytes -7601730/7601731", "BYTES -1/2", "bytes 0-9/{10", "bytes 0-9223372036854775808/1",
        "bytes 1-2/9223372036854775808", "garbage", "bytes 5-/0", "bytes \u0663-4/5", "BYTE\u017f -1/2",
        " bytes 1 - 2 / 3", "x*/7", "bytes 1-/9223372036854775808", "bytes */9223372036854775808", "bytes -9223372036854775808/1",
        "bytes 1-2/3 4-5/6", "a */ { 8", "bytes\u00a01-2/3", "bytes 1-2/\u0663", "*/*/5"
    };

    private static final class Fake extends HTTPConnectionImpl {
        private final int status;
        private final String length;
        private final String range;

        Fake(int status, String length, String range) throws Exception {
            super(new URL("http://length.invalid/"));
            this.status = status;
            this.length = length;
            this.range = range;
        }

        @Override
        public String getHeaderField(final String name) {
            if ("Content-Length".equalsIgnoreCase(name)) return length;
            if ("Content-Range".equalsIgnoreCase(name)) return range;
            return null;
        }

        @Override
        public int getResponseCode() {
            return status;
        }
    }

    private static void record(PrintStream out, int status, String length, String range) throws Exception {
        Object plain = null, total = null;
        String plainError = null, totalError = null;
        try {
            plain = new Fake(status, length, range).getContentLength();
        } catch (RuntimeException e) {
            plainError = e.getClass().getName();
        }
        try {
            total = new Fake(status, length, range).getCompleteContentLength();
        } catch (RuntimeException e) {
            totalError = e.getClass().getName();
        }
        out.println(RustAnythingJson.write(Arrays.asList(status, length, range, plain, plainError, total, totalError)));
    }

    public static void main(String[] args) throws Exception {
        PrintStream out = System.out;
        System.setOut(System.err);
        if (args.length == 0) {
            for (int status : STATUSES) for (String length : LENGTHS) for (String range : RANGES) record(out, status, length, range);
        } else {
            Random rng = new Random(Long.parseLong(args[0]));
            for (int i = 0; i < 256; i++) {
                record(out, STATUSES[rng.nextInt(STATUSES.length)], LENGTHS[rng.nextInt(LENGTHS.length)], RANGES[rng.nextInt(RANGES.length)]);
            }
        }
        out.flush();
    }
}
