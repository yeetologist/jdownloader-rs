import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.requests.PostRequest;
import org.appwork.utils.KeyValueStringEntry;
import rustanything.RustAnythingJson;

public final class PosteditCases {
    private static final String[] KEYS = {null, "", "a", "A", "b", "key", "KEY", "Key", " a", "a ", "é", "É", "ß", "SS", "İ", "i", "I", "ı", "K", "\u212a", "k", "ſ", "s", "S", "😀", "Σ", "σ", "ς", "ǅ", "ǆ", "Ǆ", "x=y", "&"};
    private static final String[] VALUES = {null, "", "v", " v ", "1", "a&b", "x=y", "汉字", "😀", "\t\n", "null"};
    private static final String[] OPS = {"add", "put", "lookup"};

    private static List<Object> entry(KeyValueStringEntry e) {
        return e == null ? null : Arrays.asList(e.getKey(), e.getValue());
    }

    private static void run(List<List<String>> ops) throws Exception {
        PostRequest request = new PostRequest("http://post.invalid/");
        List<Object> results = new ArrayList<>();
        for (List<String> op : ops) {
            Object result = null;
            try {
                switch (op.get(0)) {
                    case "add": request.addVariable(op.get(1), op.get(2)); break;
                    case "put": request.put(op.get(1), op.get(2)); break;
                    default: result = entry(request.getKeyValue(op.get(1)));
                }
            } catch (RuntimeException e) {
                result = "error:" + e.getClass().getName();
            }
            results.add(result);
        }
        var field = PostRequest.class.getDeclaredField("postVariables");
        field.setAccessible(true);
        List<Object> entries = new ArrayList<>();
        for (Object e : (List<?>) field.get(request)) entries.add(entry((KeyValueStringEntry) e));
        System.out.println(RustAnythingJson.write(Arrays.asList(ops, results, entries)));
    }

    private static List<String> op(String name, String key, String value) {
        return Arrays.asList(name, key, value);
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) {
            for (String a : KEYS) for (String b : KEYS) {
                run(Arrays.asList(op("add", a, "1"), op("add", b, "2"), op("lookup", b, null), op("put", b, " 3 "), op("lookup", a, null)));
            }
            for (String v : VALUES) run(Arrays.asList(op("put", "k", v), op("put", "K", v), op("add", "k", v), op("put", "k", null), op("lookup", "K", null)));
        }
        var rng = new Random(args.length == 0 ? 81277 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            List<List<String>> ops = new ArrayList<>();
            int count = rng.nextInt(9);
            for (int j = 0; j < count; j++) {
                ops.add(op(OPS[rng.nextInt(OPS.length)], KEYS[rng.nextInt(KEYS.length)], VALUES[rng.nextInt(VALUES.length)]));
            }
            run(ops);
        }
    }
}
