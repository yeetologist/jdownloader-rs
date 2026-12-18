import java.io.File;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.http.requests.FormData;
import jd.http.requests.PostRequest;
import org.appwork.utils.KeyValueStringEntry;
import rustanything.RustAnythingJson;

public final class PostvarsCases {
    private static final String[] KEYS = {"q", "Q", "a b", "", "x[]", "k=v", "&", "\u00e9", "id", "q"};
    private static final String[] VALUES = {null, "", "1", "a b", "%20", "=&", "\u00fc\u00df", " pad ", "null", "x+y"};

    private static final class Probe extends Browser {
        List<KeyValueStringEntry> entries(List<FormData> data) throws Exception {
            return toKeyValueStringEntries(null, data);
        }
    }

    private static URLConnectionAdapter offline() {
        return (URLConnectionAdapter) Proxy.newProxyInstance(PostvarsCases.class.getClassLoader(),
            new Class<?>[] {URLConnectionAdapter.class}, (proxy, method, args) -> {
                Class<?> type = method.getReturnType();
                if (type == boolean.class) return false;
                if (type == int.class) return 0;
                if (type == long.class) return 0L;
                return null;
            });
    }

    private static List<Object> run(List<List<Object>> parts) throws Exception {
        var data = new ArrayList<FormData>();
        for (var part : parts) {
            if (part.get(0).equals("var")) data.add(new FormData((String) part.get(1), (String) part.get(2)));
            else data.add(new FormData((String) part.get(1), (String) part.get(2), "application/octet-stream", new File((String) part.get(3))));
        }
        var browser = new Probe();
        PostRequest request = browser.createPostRequest("http://form.invalid/post", browser.entries(data), null);
        var field = Request.class.getDeclaredField("httpConnection");
        field.setAccessible(true);
        field.set(request, offline());
        request.preRequest();
        return Arrays.asList(parts, request.getPostDataString());
    }

    private static void emit(Random rng) throws Exception {
        for (int i = 0; i < 256; i++) {
            var parts = new ArrayList<List<Object>>();
            int count = rng.nextInt(7);
            for (int j = 0; j < count; j++) {
                String key = KEYS[rng.nextInt(KEYS.length)];
                if (rng.nextInt(4) == 0) {
                    String name = "f" + rng.nextInt(3) + ".bin";
                    parts.add(Arrays.asList("file", key, name, "/synthetic.invalid/" + name));
                } else {
                    parts.add(Arrays.asList("var", key, VALUES[rng.nextInt(VALUES.length)]));
                }
            }
            System.out.println(RustAnythingJson.write(run(parts)));
        }
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.DebugMode.TRUE_IN_IDE_ELSE_FALSE = false;
        emit(new Random(args.length == 0 ? 20261216L : Long.parseLong(args[0])));
    }
}
