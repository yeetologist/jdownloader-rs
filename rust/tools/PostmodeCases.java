import java.lang.reflect.Proxy;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.http.requests.PostRequest;
import org.appwork.utils.KeyValueStringEntry;
import rustanything.RustAnythingJson;

public final class PostmodeCases {
    private static final String[] TEXTS = {null, "", " ", "\t\n", "\u0000", "\u0020\u001f", "a", " a ", "x=1&y=2", "é", "汉字", "😀", "\u00a0", "\u2028", "a\r\nb", "null"};
    private static final String[] KEYS = {null, "", "a", "Key", "é", "汉", "😀", "a b", "x=y", "&"};
    private static final String[] VALUES = {null, "", "v", "1 2", "é😀", "汉字", "=&", "\t"};
    private static final String[] TYPES = {null, "", "application/x-www-form-urlencoded", "text/plain; charset=UTF-8", "application/octet-stream", " "};

    private static Object defaultValue(Class<?> type) {
        if (type == boolean.class) return false;
        if (type == int.class) return 0;
        if (type == long.class) return 0L;
        if (type == short.class) return (short) 0;
        if (type == byte.class) return (byte) 0;
        if (type == char.class) return (char) 0;
        if (type == float.class) return 0f;
        if (type == double.class) return 0d;
        return null;
    }

    private static void record(List<List<String>> variables, String text, byte[] bytes, String type) {
        List<Object> input = new ArrayList<>();
        input.add(variables);
        int length = 0;
        boolean any = false;
        var out = new StringBuilder();
        for (List<String> pair : variables) {
            if (pair.get(0) == null) continue;
            out.append(any ? "&" : "").append(pair.get(0)).append('=').append(pair.get(1) == null ? "" : pair.get(1));
            any = true;
        }
        length = out.toString().getBytes(StandardCharsets.UTF_8).length;
        input.add(variables.isEmpty() ? null : length);
        input.add(text);
        List<Integer> raw = null;
        if (bytes != null) {
            raw = new ArrayList<>();
            for (byte b : bytes) raw.add((int) b);
        }
        input.add(raw);
        input.add(type);
        try {
            var calls = new ArrayList<Object>();
            URLConnectionAdapter adapter = (URLConnectionAdapter) Proxy.newProxyInstance(PostmodeCases.class.getClassLoader(), new Class<?>[] {URLConnectionAdapter.class}, (proxy, method, args) -> {
                String name = method.getName();
                if (name.equals("setRequestMethod")) calls.add(Arrays.asList("method", String.valueOf(args[0])));
                else if (name.equals("setRequestProperty")) calls.add(Arrays.asList(args[0], args[1]));
                else if (name.equals("toString")) return "adapter";
                else if (name.equals("hashCode")) return 0;
                else if (name.equals("equals")) return proxy == args[0];
                else calls.add(Arrays.asList("call", name));
                return defaultValue(method.getReturnType());
            });
            var request = new PostRequest(new URL("http://post.invalid/form"));
            for (List<String> pair : variables) request.addVariable(pair.get(0), pair.get(1));
            request.setPostDataString(text);
            request.setPostBytes(bytes);
            request.setContentType(type);
            var field = Request.class.getDeclaredField("httpConnection");
            field.setAccessible(true);
            field.set(request, adapter);
            request.preRequest();
            input.add(String.valueOf(request.getMode()));
            input.add(calls);
        } catch (Exception e) {
            input.add("error");
            input.add(e.getClass().getName());
        }
        System.out.println(RustAnythingJson.write(input));
    }

    private static void random(Random rng) {
        var variables = new ArrayList<List<String>>();
        int count = rng.nextInt(3) == 0 ? 0 : rng.nextInt(4);
        for (int i = 0; i < count; i++) variables.add(Arrays.asList(KEYS[rng.nextInt(KEYS.length)], VALUES[rng.nextInt(VALUES.length)]));
        String text = TEXTS[rng.nextInt(TEXTS.length)];
        byte[] bytes = null;
        if (rng.nextBoolean()) {
            bytes = new byte[rng.nextInt(9)];
            rng.nextBytes(bytes);
        }
        record(variables, text, bytes, TYPES[rng.nextInt(TYPES.length)]);
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            List<List<List<String>>> lists = List.of(List.of(), List.of(Arrays.asList(null, "v")), List.of(Arrays.asList("a", null)), List.of(Arrays.asList("a", "é"), Arrays.asList("b", "😀")));
            byte[][] blobs = {null, {}, {0}, {-1, 127, -128}};
            for (var list : lists)
                for (String text : TEXTS)
                    for (byte[] blob : blobs) record(list, text, blob, TYPES[(text == null ? 0 : text.length()) % TYPES.length]);
        }
        var rng = new Random(args.length == 0 ? 51017 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) random(rng);
    }
}
