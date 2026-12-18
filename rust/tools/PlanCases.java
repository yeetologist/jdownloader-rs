import java.io.ByteArrayOutputStream;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Random;
import jd.http.Browser;
import jd.http.Request;
import jd.http.URLConnectionAdapter;
import jd.http.requests.GetRequest;
import jd.http.requests.PostFormDataRequest;
import jd.parser.html.Form;
import org.appwork.utils.net.httpconnection.HTTPOutputStream;
import rustanything.RustAnythingJson;

public final class PlanCases {
    static final String BASE = "https://example.invalid/dir/page?p=1";
    static final String[] ACTION = {"", "next", "../save?q=1&amp;y=2", "?x=1", "/a b#frag", "https://cdn.example.invalid/a/../b"};
    static final String[] METHOD = {"get", "post", "post enctype=text/plain", "post enctype=multipart/form-data"};
    static final String[] INPUT = {"", "<input name=a value='c d'><input name=a value='x+y'>",
        "<input name=q><button name=go value=ok>", "<input disabled name=no><input name=t value='雪'>",
        "<input type=submit name=s value=a><input type=submit name=s value=b>"};

    static String html(String action, String method, String inputs) {
        return "<form action='" + action + "' method=" + method + ">" + inputs + "</form>";
    }

    static int run(String html, boolean print) throws Exception {
        var browser = new Browser();
        browser.setRequest(new GetRequest(BASE));
        var request = browser.createFormRequest(Form.getForms(html)[0]);
        var headers = new HashMap<String, String>();
        var bytes = capture(request, headers);
        String url = request.getURL().toString();
        if (print) System.out.println(RustAnythingJson.write(Arrays.asList(BASE, html, request.getRequestMethod().name(), url,
            headers.get("Content-Type"), headers.get("Content-Length"), bytes.toString(StandardCharsets.UTF_8))));
        return url.length() + bytes.size();
    }

    static ByteArrayOutputStream capture(Request request, HashMap<String,String> headers) throws Exception {
        if (request instanceof PostFormDataRequest multipart) {
            var boundary = PostFormDataRequest.class.getDeclaredField("boundary");
            boundary.setAccessible(true);
            boundary.set(multipart, "--jd-test");
        }
        var bytes = new ByteArrayOutputStream();
        var output = new HTTPOutputStream(bytes);
        var adapter = Proxy.newProxyInstance(PlanCases.class.getClassLoader(), new Class[]{URLConnectionAdapter.class},
            (proxy, method, args) -> switch (method.getName()) {
                case "getOutputStream" -> output;
                case "setRequestProperty" -> { headers.put((String)args[0], (String)args[1]); yield null; }
                case "setRequestMethod", "connect" -> null;
                default -> throw new AssertionError(method);
            });
        var connection = Request.class.getDeclaredField("httpConnection");
        connection.setAccessible(true);
        connection.set(request, adapter);
        request.preRequest();
        if (!(request instanceof GetRequest)) request.postRequest();
        return bytes;
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.DebugMode.TRUE_IN_IDE_ELSE_FALSE = false;
        if (args.length == 0) {
            for (String a : ACTION) for (String m : METHOD) for (String i : INPUT) run(html(a,m,i),true);
        } else if (args[0].equals("bench")) {
            String html = html(ACTION[2], METHOD[1], INPUT[1]);
            for (int r=0;r<6;r++) {
                long start = System.nanoTime(), sum = 0;
                for (int i=0;i<2000;i++) sum += run(html,false);
                System.out.println(sum + " " + (System.nanoTime()-start)/2000);
            }
        } else {
            var rng = new Random(Long.parseLong(args[0]));
            for (int i=0;i<256;i++) run(html(ACTION[rng.nextInt(ACTION.length)],METHOD[rng.nextInt(METHOD.length)],
                INPUT[rng.nextInt(INPUT.length)] + "<input name=n value=" + rng.nextInt() + ">"), true);
        }
    }
}
