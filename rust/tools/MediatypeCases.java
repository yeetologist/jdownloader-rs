import java.net.URL;
import java.util.Arrays;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import rustanything.RustAnythingJson;

public final class MediatypeCases {
    private static java.io.PrintStream output;
    private static final String[][] FIXED = {
        {null, null},
        {null, "utf-8"},
        {"", null},
        {"", "x"},
        {"text/html", null},
        {"text/html; charset=UTF-8", null},
        {"text/html; charset=UTF-8", "ISO-8859-1"},
        {"text/html; charset=UTF-8", ""},
        {"text/html;charset=\"utf-8\"", null},
        {"text/html;charset=\"utf-8", null},
        {"text/html;charset=\"utf-8\"; q=\"1\"", null},
        {"text/html;charset=\"\"\"", null},
        {"text/html;charset=\"ab", null},
        {"text/html;charset=\"a\"", null},
        {"text/html;charset=ab", null},
        {"text/html;charset=abc", null},
        {"text/html;charset=  ab  ", null},
        {"text/html;charset=  abc  ", null},
        {"text/html;charset=", null},
        {"charset=utf-8", null},
        {"Charset=utf-8", null},
        {" charset=utf-8", null},
        {"text/html; CHARSET=Windows-1252", null},
        {"text/html; ChArSeT=koi8-r; format=flowed", null},
        {"text/html; charset = utf-8", null},
        {"text/html; charset:utf-8", null},
        {"text/html; xcharset=a; charset=b", null},
        {"text/html; charset=a; charset=b", null},
        {"text/html; charset=\"utf-8\" ", null},
        {"text/html; charset='utf-8'", null},
        {"text/html; charset=\t\"x\"y\"\t", null},
        {"text/html; charset=bogus-charset-name", null},
        {"text/html; charset=\u00fcnicode", null},
        {"\u0130\u0130 text/html; charset=utf-8", null},
        {"text/\u0130; charset=utf-8", null},
        {"text/plain; charset=utf-8\n", null},
        {"unknown", null},
        {"application/octet-stream", "UTF-8"},
        {"\u0130\u0130\u0130\u0130\u0130\u0130\u0130\u0130charset=", null},
        {"\u0130charset=x", null},
        {"\u0130\u0130\u0130charset=abcdefgh", null},
        {"\u0130\u0130\u0130\u0130\u0130\u0130\u0130\u0130charset=", "utf-8"},
        {"text/html; charset=\u03a3\u03a3\u03a3", null},
    };
    private static final String[] TYPES = {"", "text/html", "TEXT/PLAIN", "application/json", "x", "\u0130", " "};
    private static final String[] KEYS = {"charset=", "CHARSET=", "Charset=", "charset =", "charset", "xcharset=", "char set="};
    private static final String[] VALUES = {"", "utf-8", "\"utf-8\"", "\"utf-8", "ab", "\"ab", "\"a\"", " abc ", "\"\"\"", "'x'", "a\"b\"c", "\u00e4\u00f6\u00fc", "\t\"q\" ", "\u0130"};
    private static final String[] SEPARATORS = {";", "; ", " ", "", ";\t", ","};
    private static final String[] CUSTOM = {"utf-8", "", "ISO-8859-1", " x ", "\"q\""};

    private static final class Offline extends HTTPConnectionImpl {
        private final String type;

        Offline(String type) throws Exception {
            super(new URL("http://a.invalid/"));
            this.type = type;
        }

        @Override
        public String getHeaderField(String name) {
            return "Content-Type".equals(name) ? type : null;
        }
    }

    private static void record(String header, String custom) throws Exception {
        Offline connection = new Offline(header);
        if (custom != null) connection.setCharset(custom);
        String charset = null;
        String error = null;
        try {
            charset = connection.getCharset();
        } catch (RuntimeException e) {
            error = e.getClass().getSimpleName();
        }
        output.println(RustAnythingJson.write(Arrays.asList(header, custom, connection.getContentType(), charset, error)));
    }

    private static String pick(Random rng, String[] values) {
        return values[rng.nextInt(values.length)];
    }

    public static void main(String[] args) throws Exception {
        output = System.out;
        System.setOut(System.err);
        if (args.length == 0) for (String[] c : FIXED) record(c[0], c[1]);
        var rng = new Random(args.length == 0 ? 61216 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            String header = null;
            if (rng.nextInt(10) != 0) {
                var text = new StringBuilder(pick(rng, TYPES));
                int count = rng.nextInt(4);
                for (int j = 0; j < count; j++) text.append(pick(rng, SEPARATORS)).append(pick(rng, KEYS)).append(pick(rng, VALUES));
                header = text.toString();
            }
            record(header, rng.nextInt(5) == 0 ? pick(rng, CUSTOM) : null);
        }
    }
}
