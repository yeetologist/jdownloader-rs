import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import org.appwork.utils.net.ChunkedInputStream;
import rustanything.RustAnythingJson;

public final class ChunkedCases {
    private static final int[] LIMITS = {0, 3, 5, 16, 1 << 20};
    private static final String[] FIXED = {
        "", "0\r\n\r\n", "0\r\n", "0", "0\n\n", "0\r\n\r", "5\r\nhello\r\n0\r\n\r\n",
        "3\r\nabc\r\n4\r\ndefg\r\n0\r\n\r\n", "a\r\n0123456789\r\n0\r\n\r\n", "A\r\n0123456789\r\n0\r\n\r\n",
        "1F\r\n0123456789abcdef0123456789abcde\r\n0\r\n\r\n", "3;name=value\r\nabc\r\n0;last\r\n\r\n",
        "3 ; ext\r\nabc\r\n0\r\n\r\n", " 3 \r\nabc\r\n0\r\n\r\n", "3\nabc\n0\n\r\n", "3\rabc\r0\r\r\n",
        "3\r\nabcXY0\r\n\r\n", "3\r\nabc0\r\n\r\n", "3\r\nabc\r\n0\r\nTrailer: x\r\n\r\n", "3\r\nabc\r\n0\r\nTrailer: x\r\n",
        "5\r\nabc", "5\r\n", "5", "zz\r\nabc\r\n0\r\n\r\n", "\r\n", "\r\n\r\n", "+3\r\nabc\r\n0\r\n\r\n",
        "-1\r\nabc\r\n0\r\n\r\n", "-0\r\n\r\n", "+\r\n", "-\r\n", "7fffffff\r\nab", "80000000\r\nab", "-80000000\r\nab",
        "100000000\r\nab", "0x3\r\nabc\r\n0\r\n\r\n", ";\r\n\r\n", ";ext\r\n\r\n", "3\u00ff\r\nabc\r\n0\r\n\r\n",
        "\u00003\r\nabc\r\n0\r\n\r\n", "3\r\nabc\r\n", "3\r\nabc\r\n\r\n", "3\r\nabc", "0000003\r\nabc\r\n00\r\n\r\n",
        "2\r\n\r\n\r\n0\r\n\r\n", "1\r\n\n\r\n0\r\n\r\n\r\n", "3\r\nabc\r\n0\r\n\r\nextra", "1 2\r\nabc\r\n", "\t4\t\r\nwxyz\r\n0\r\n\r\n"
    };
    private static final String[] SEPARATORS = {"\r\n", "\n", "\r", "X", "", "\r\r\n"};
    private static final String[] EXTENSIONS = {"", ";a=b", " ; q", ";", ";\"x;y\""};
    private static final String[] TERMINATORS = {"0\r\n\r\n", "0\n\r\n", "0;e\r\n\r\n", "00\r\nT: v\r\n\r\n", "0\r\n", "", "\r\n\r\n", "0\r\n\n"};

    private static String hex(byte[] bytes, int length) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < length; i++) sb.append(String.format("%02x", bytes[i] & 0xff));
        return sb.toString();
    }

    private static void record(PrintStream out, byte[] input, int limit) {
        ChunkedInputStream in = new ChunkedInputStream(new ByteArrayInputStream(input));
        ByteArrayOutputStream data = new ByteArrayOutputStream();
        String error = null;
        byte[] buffer = new byte[7];
        try {
            int n;
            while ((n = in.read(buffer, 0, buffer.length)) != -1) data.write(buffer, 0, n);
        } catch (IOException e) {
            error = e.getClass().getName();
        }
        byte[] bytes = data.toByteArray();
        out.println(RustAnythingJson.write(Arrays.asList(hex(input, input.length), limit, hex(bytes, bytes.length), error, in.isValidEOF())));
    }

    private static String size(Random rng, int length) {
        String text = Integer.toHexString(length);
        StringBuilder sb = new StringBuilder();
        for (char c : text.toCharArray()) sb.append(rng.nextBoolean() ? Character.toUpperCase(c) : c);
        return sb.toString();
    }

    private static byte[] fresh(Random rng) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int chunks = rng.nextInt(4);
        for (int i = 0; i < chunks; i++) {
            int length = 1 + rng.nextInt(20);
            int declared = rng.nextInt(8) == 0 ? length + rng.nextInt(3) - 1 : length;
            String line = rng.nextInt(10) == 0 ? "g" + size(rng, declared) : size(rng, declared);
            out.writeBytes((line + EXTENSIONS[rng.nextInt(EXTENSIONS.length)]).getBytes(StandardCharsets.ISO_8859_1));
            out.writeBytes((rng.nextInt(6) == 0 ? "\n" : "\r\n").getBytes(StandardCharsets.ISO_8859_1));
            byte[] body = new byte[length];
            rng.nextBytes(body);
            out.writeBytes(body);
            String sep = rng.nextInt(4) == 0 ? SEPARATORS[rng.nextInt(SEPARATORS.length)] : "\r\n";
            out.writeBytes(sep.getBytes(StandardCharsets.ISO_8859_1));
        }
        out.writeBytes(TERMINATORS[rng.nextInt(TERMINATORS.length)].getBytes(StandardCharsets.ISO_8859_1));
        byte[] bytes = out.toByteArray();
        if (rng.nextInt(5) == 0 && bytes.length > 0) bytes = Arrays.copyOf(bytes, rng.nextInt(bytes.length));
        return bytes;
    }

    public static void main(String[] args) throws Exception {
        PrintStream out = System.out;
        System.setOut(System.err);
        if (args.length == 0) {
            for (String text : FIXED) for (int limit : LIMITS) record(out, text.getBytes(StandardCharsets.ISO_8859_1), limit);
        } else {
            Random rng = new Random(Long.parseLong(args[0]));
            for (int i = 0; i < 256; i++) record(out, fresh(rng), LIMITS[rng.nextInt(LIMITS.length)]);
        }
        out.flush();
    }
}
