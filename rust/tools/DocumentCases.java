import java.net.URL;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class DocumentCases {
    private static final String[] ACTIONS = {"", " action=''", " action='/save?a=1&amp;b=2'",
        " ACTION=next", " action='../submit'", " action='?x=2'", " action='//cdn.example.invalid/a'",
        " action='http://example.invalid/u'", " action='  /a&#32;b  '", " action=first action='second'"};
    private static final String[] SETTINGS = {"", " method=post", " METHOD='get' method=post",
        " method='other' enctype='text/plain'", " method='post' ENCTYPE=multipart/form-data"};
    private static final String[] CONTENT = {"", "<input name=q value='a b'><button name=go>",
        "<input name=a disabled><input name=a value=1>", "<select name=x><option value=1></select>"};

    private static void record(String html, URL base) {
        var forms = new ArrayList<Object>();
        for (var form : Form.getForms(html)) {
            var fields = form.getInputFields().stream().map(f -> Arrays.asList(f.getKey(), f.getValue(), f.isDisabled())).toList();
            forms.add(Arrays.asList(form.getHtmlCode(), form.getAction(), form.getAction(base),
                form.getMethod().name(), form.getEncoding(), form.getStringProperty("id"), fields));
        }
        System.out.println(RustAnythingJson.write(List.of(html, base.toString(), forms)));
    }

    private static void errors() {
        for (String action : List.of("&#x;", "&#X41;", "&#1114112;", "&#-;", "&#xg;")) {
            String html = "<form action='" + action + "' action='ok'></form>";
            try {
                Form.getForms(html);
                throw new AssertionError(html);
            } catch (IllegalArgumentException error) {
                System.out.println(RustAnythingJson.write(List.of(html, error.getClass().getSimpleName())));
            }
        }
    }

    private static void benchmark() throws Exception {
        String html = "<!--<form></form>--><form action='../send?a=1&amp;b=2' method='post'><input name=q><button name=go></form><form action='?p=1'><input name=x></form>";
        URL base = new URL("https://example.invalid/dir/page");
        for (int round = 0; round < 6; round++) {
            long start = System.nanoTime();
            long sum = 0;
            for (int i = 0; i < 2000; i++) {
                for (var form : Form.getForms(html)) {
                    sum += form.getAction(base).length() + form.getInputFields().size() + form.getEncoding().length();
                }
            }
            System.out.println(sum + " " + (System.nanoTime() - start) / 2000);
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length > 0 && args[0].equals("errors")) {
            errors();
            return;
        }
        if (args.length > 0 && args[0].equals("bench")) {
            benchmark();
            return;
        }
        var rng = new Random(args.length == 0 ? 180375 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            String html = "<!--<form id=ignored></form>-->";
            int count = rng.nextInt(4);
            for (int j = 0; j < count; j++) {
                html += "<form id='f" + j + "'" + ACTIONS[rng.nextInt(ACTIONS.length)] + SETTINGS[rng.nextInt(SETTINGS.length)]
                    + ">" + CONTENT[rng.nextInt(CONTENT.length)] + "</form>";
            }
            record(html, new URL((rng.nextBoolean() ? "http" : "https") + "://example.invalid/dir/page?old=1"));
        }
    }
}
