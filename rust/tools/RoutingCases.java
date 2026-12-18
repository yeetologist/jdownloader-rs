import java.util.Arrays;
import java.util.Random;
import jd.http.Browser;
import jd.http.Request;
import jd.http.requests.GetRequest;
import jd.http.requests.PostFormDataRequest;
import jd.http.requests.PostRequest;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class RoutingCases {
    private static final String[] ENCODINGS = {
        null, "", "form-data", "multipart/form-data", "MULTIPART/FORM-DATA", "Multipart/Form-Data", "text/plain",
        "application/x-www-form-urlencoded", "form-data ", " form-data", "form-data;", "xform-data", "form_data",
        "formdata", "multipart/form-data; boundary=x", "FORM-DATA", "fOrM-dAtA", "form-dat\u0130", "\u0130form-data",
        "form-\u212aata", "FORM-D\u0041TA", "form-data\n", "\nform-data", "form\u2028-data", "\u00dfform-data",
        "form-data\u0000", "\ud83d\ude00form-data", "f\u00f6rm-data", "-data", "data", "a"
    };

    private static void record(String method, String encoding) {
        Form form = new Form();
        form.setAction("http://example.invalid/submit");
        form.setMethod(Form.MethodType.valueOf(method));
        form.setEncoding(encoding);
        String route;
        try {
            Request request = new Browser().createFormRequest(form);
            if (request instanceof PostFormDataRequest) {
                route = "Multipart";
            } else if (request instanceof PostRequest) {
                route = "Post";
            } else if (request instanceof GetRequest) {
                route = "Get";
            } else {
                route = request.getClass().getName();
            }
        } catch (Throwable e) {
            route = "error:" + e.getClass().getName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(method, encoding, route)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String m : new String[] {"GET", "POST"}) {
                for (String e : ENCODINGS) record(m, e);
            }
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        for (int c = 0; c < 256; c++) {
            String m = rng.nextBoolean() ? "GET" : "POST";
            String e = ENCODINGS[rng.nextInt(ENCODINGS.length)];
            if (e != null && rng.nextInt(3) == 0) e = ENCODINGS[1 + rng.nextInt(ENCODINGS.length - 1)] + e;
            record(m, e);
        }
    }
}
