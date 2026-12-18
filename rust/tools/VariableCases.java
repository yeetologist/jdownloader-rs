import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Random;
import jd.http.requests.FormData;
import jd.http.requests.PostFormDataRequest;
import rustanything.RustAnythingJson;

public final class VariableCases extends PostFormDataRequest {
    private static String next = "";

    private VariableCases() throws Exception {
        super("http://variable.invalid/upload");
    }

    @Override
    protected String generateBoundary() {
        return next;
    }

    private static final String[] BOUNDARIES = {"", "--", "--x", "-----------------------------1234567890", "--é😀", "--a\r\nb", "--\"q\"", "--boundary--"};
    private static final String[] KEYS = {"", "a", "name", "x y", "é", "汉字", "😀", "a\"b", "a\r\nb", "k=v", "--", "null", "\u0000", "a;b", "\t"};
    private static final String[] VALUES = {null, "", "v", "a b", "é", "汉字", "😀", "\r\n", "--x", "--x--", "line1\nline2", "\u0000\u0001", "a\"b", "x=1&y=2", " pad ", "\u2028"};

    private static void record(String boundary, String key, String value) {
        Object result;
        try {
            next = boundary;
            var request = new VariableCases();
            var out = new ByteArrayOutputStream();
            request.write(new FormData(key, value), out);
            var bytes = new ArrayList<Integer>();
            for (byte b : out.toByteArray()) bytes.add(b & 0xff);
            result = Arrays.asList("ok", bytes);
        } catch (Exception e) {
            result = Arrays.asList("error", e.getClass().getName());
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(boundary, key, value == null ? java.util.Optional.empty() : value, result)));
    }

    private static String pick(Random rng, String[] items) {
        return items[rng.nextInt(items.length)];
    }

    private static String mix(Random rng, String[] items) {
        var sb = new StringBuilder();
        int n = rng.nextInt(4);
        for (int i = 0; i < n; i++) {
            String item = pick(rng, items);
            if (item != null) sb.append(item);
        }
        return sb.toString();
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String b : BOUNDARIES) for (String k : KEYS) record(b, k, "v");
            for (String v : VALUES) for (String k : new String[] {"", "a", "é"}) record("--b", k, v);
        }
        var rng = new Random(args.length == 0 ? 7301 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            String b = "--" + mix(rng, BOUNDARIES);
            String k = mix(rng, KEYS);
            String v = rng.nextInt(6) == 0 ? null : mix(rng, VALUES);
            record(b, k, v);
        }
    }
}
