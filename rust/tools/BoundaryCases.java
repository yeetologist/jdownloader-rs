import java.io.ByteArrayOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPOutputStream;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.http.requests.PostFormDataRequest;
import rustanything.RustAnythingJson;

public final class BoundaryCases {
    private static final String[] BOUNDARIES = {
        "", "-", "--", "---", "x", "ab", "--abc", "---------------------1700000000000123456789012345678901234",
        "--é", "--😀", "😀", "😀x", "é", "éa", "--汉字", "-- sp ace", "--\r\n", "--\"q\"", "--;=,", "--\u0000"
    };
    private static final String[] ENCODINGS = {
        "multipart/form-data", "", "text/plain", "MULTIPART/FORM-DATA", "a; b=c", "汉字", " sp "
    };
    private static final String[] PIECES = {"-", "a", "Z", "0", "9", "é", "😀", "汉", " ", "\r", "\n", "\"", ";", "="};
    private static String next;

    static final class Fixed extends PostFormDataRequest {
        Fixed() throws Exception {
            super("http://boundary.invalid/upload");
        }

        @Override
        protected String generateBoundary() {
            return next;
        }
    }

    private static void record(String encoding, String boundary) throws Exception {
        next = boundary;
        var request = new Fixed();
        request.setEncodeType(encoding);
        var calls = new ArrayList<Object>();
        var body = new ByteArrayOutputStream();
        var stream = new HTTPOutputStream(body);
        InvocationHandler handler = (proxy, method, params) -> {
            switch (method.getName()) {
                case "setRequestMethod": calls.add(Arrays.asList("method", params[0].toString())); return null;
                case "setRequestProperty": calls.add(Arrays.asList(params[0], params[1])); return null;
                case "getOutputStream": return stream;
                case "hashCode": return 0;
                case "equals": return proxy == params[0];
                case "toString": return "adapter";
                default:
                    Class<?> type = method.getReturnType();
                    if (type == boolean.class) return false;
                    if (type == int.class) return 0;
                    if (type == long.class) return 0L;
                    return null;
            }
        };
        var adapter = (URLConnectionAdapter) Proxy.newProxyInstance(
            BoundaryCases.class.getClassLoader(), new Class<?>[] {URLConnectionAdapter.class}, handler);
        var field = Request.class.getDeclaredField("httpConnection");
        field.setAccessible(true);
        field.set(request, adapter);
        String error = null;
        try {
            request.preRequest();
        } catch (RuntimeException e) {
            error = e.getClass().getName();
        }
        var post = PostFormDataRequest.class.getDeclaredMethod("postContent", URLConnectionAdapter.class);
        post.setAccessible(true);
        long written = (Long) post.invoke(request, adapter);
        List<Object> bytes = new ArrayList<>();
        for (byte b : body.toByteArray()) bytes.add(b & 0xff);
        System.out.println(RustAnythingJson.write(Arrays.asList(encoding, boundary, calls, error, written, bytes)));
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) for (String encoding : ENCODINGS) for (String boundary : BOUNDARIES) record(encoding, boundary);
        var rng = new Random(args.length == 0 ? 51234 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var boundary = new StringBuilder(rng.nextBoolean() ? "--" : "");
            int count = rng.nextInt(12);
            for (int j = 0; j < count; j++) boundary.append(PIECES[rng.nextInt(PIECES.length)]);
            record(ENCODINGS[rng.nextInt(ENCODINGS.length)], boundary.toString());
        }
    }
}
