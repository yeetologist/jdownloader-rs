import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class ExtractCases {
    private static final String[] TOKENS = {
        "<form>", "<FORM>", "<form action=\"a\">", "< form method='post' >", "<Form\tid=x>", "<form\n>", "<form/>",
        "<form />", "<form a=1/>", "<form a=1 / >", "<formx>", "<form", "form", "</form>", "</FORM>", "< / form >",
        "</form\n>", "</ form>", "</formx>", "<!--", "-->", "<!-- <form> -->", "<!---->", "<input name=a>", "x", " ",
        "\n", "\t", "\u000b", "\f", "\r", "\u00a0", "\u2003", ">", "<", "/", "ß", "\u212a", "😀", "<FoRm\r\nx>",
        "<\u00a0form>", "<form\u00a0x>", "</form\u2003>", "<ſorm>", "<select><option>1</option></select>"
    };

    private static void record(String html) {
        List<Object> out = new ArrayList<>();
        try {
            for (Form form : Form.getForms(html)) out.add(form.getHtmlCode());
            System.out.println(RustAnythingJson.write(Arrays.asList(html, out)));
        } catch (RuntimeException e) {
            System.out.println(RustAnythingJson.write(Arrays.asList(html, "error")));
        }
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            String[] fixed = {
                "", "no forms here", "<form></form>", "<form a=1>x</form><form b=2>y</form>",
                "<form>a</form>b<form>c</form>d<FORM>e</FORM>", "<form>unclosed <input name=a>",
                "<form>one<form>two</form>three</form>", "<form a=1/>", "<form a=1 / ><form b=2/>tail",
                "<form/>", "<form />", "< form\t>x< / form >", "<form\n\r>x</form\n>", "<FORM ACTION=x>y</fOrM>",
                "<!-- <form>hidden</form> --><form>shown</form>", "<form>a<!-- </form> -->b</form>",
                "<!-- unterminated <form>x</form>", "<form><!--x-->--></form>", "<!----><form>z</form><!---->",
                "<formx>no</formx>", "<form>\u00a0</form\u00a0>", "<\u00a0form>x</form>", "<form\u2003a>x</form>",
                "<ſorm>x</form>", "<form a=\">\">x</form>", "<form>", "<form>\n", "<form>a</form><form>b",
                "<form>a</ form>", "<form a=1/>x</form>", "<form>ß😀\u212a</form>"
            };
            for (String html : fixed) record(html);
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        for (int c = 0; c < 256; c++) {
            StringBuilder html = new StringBuilder();
            int n = rng.nextInt(16);
            for (int i = 0; i < n; i++) html.append(TOKENS[rng.nextInt(TOKENS.length)]);
            record(html.toString());
        }
    }
}
