import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class MethodCases {
    private static final String[] KEYS = {
        "method", "METHOD", "Method", "mEtHoD", "enctype", "ENCTYPE", "EncType", "action", "target", "id",
        "methods", "xmethod", "enc-type", "m\u00e9thod", "\u212aenctype", "data-method"
    };
    private static final String[] VALUES = {
        "", "get", "post", "GET", "POST", "Post", "put", "delete", "postal", "forget", "getpost", "postget",
        "multipart/form-data", "text/plain", "application/x-www-form-urlencoded", "\npost", "post\r\n", "a\u2028get",
        "get\u0085", "po\nst", "\u0130POST", "\u212aget", "  post  ", "\tget\t", "&amp;post", "x'post", "x\"get",
        "p\u00d6st", "G\u00c9T", "\u00df", "\u0000", "\u00fcpost\u00fc", "\ud83d\ude00", "a\u2029b", "\r"
    };

    private static String html(List<List<String>> pairs) {
        StringBuilder sb = new StringBuilder("<form");
        for (List<String> p : pairs) {
            String k = p.get(0);
            String v = p.get(1);
            if (k.isEmpty() || !k.matches(Form.ATTRIBUTE_NAME_PATTERN) || v.indexOf('>') >= 0 || (v.indexOf('"') >= 0 && v.indexOf('\'') >= 0)) {
                throw new IllegalArgumentException(k + "=" + v);
            }
            char q = v.indexOf('"') >= 0 ? '\'' : '"';
            sb.append(' ').append(k).append('=').append(q).append(v).append(q);
        }
        return sb.append("></form>").toString();
    }

    private static void record(List<List<String>> pairs) {
        Form form = new Form(html(pairs));
        System.out.println(RustAnythingJson.write(Arrays.asList(pairs, form.getMethod().name(), form.getEncoding())));
    }

    private static List<String> p(String k, String v) {
        return Arrays.asList(k, v);
    }

    @SafeVarargs
    private static void fixed(List<String>... pairs) {
        record(new ArrayList<>(Arrays.asList(pairs)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            fixed();
            fixed(p("action", "/x"));
            for (String k : KEYS) {
                for (String v : VALUES) fixed(p(k, v));
            }
            fixed(p("method", "post"), p("method", "get"));
            fixed(p("method", "get"), p("method", "post"));
            fixed(p("method", "get"), p("METHOD", "put"));
            fixed(p("method", "post"), p("Method", "\npost"));
            fixed(p("enctype", "text/plain"), p("ENCTYPE", "multipart/form-data"));
            fixed(p("enctype", "multipart/form-data"), p("enctype", ""));
            fixed(p("enctype", "a\nb"), p("method", "x\r\nget"), p("action", "post"));
            fixed(p("method", "getpost"), p("enctype", "x'y"), p("target", "post"));
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        for (int c = 0; c < 256; c++) {
            List<List<String>> pairs = new ArrayList<>();
            int n = rng.nextInt(6);
            for (int i = 0; i < n; i++) {
                String v = VALUES[rng.nextInt(VALUES.length)];
                if (rng.nextInt(3) == 0) v = v + VALUES[rng.nextInt(VALUES.length)];
                if (v.indexOf('"') >= 0 && v.indexOf('\'') >= 0) v = v.replace('\'', '_');
                pairs.add(p(KEYS[rng.nextInt(KEYS.length)], v));
            }
            record(pairs);
        }
    }
}
