import java.util.Arrays;
import java.util.Map;
import java.util.Random;
import java.util.TreeMap;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class HeaderCases {
    private static final String[] SAMPLES = {
        "", "plain", "<form>", "<form >", "<FORM>", "< form action=a>", "<form\naction=x>",
        "<form action=\"/a\" method=\"post\">", "<form ACTION='x' Method=GET Enctype=multipart/form-data>",
        "<form id=a id=b>", "<form id='a' id=\"b\" id=c>", "<form Id=1 id=2 ID=3>",
        "<form a = 'x' b= \"y\" c =z>", "<form a='x b' c=d e>", "<form a=b=c d='e'>",
        "<form a='unterminated b=c>", "<form a=\"x'y\" b='p\"q'>", "<form a='' b=\"\" c=>",
        "<form data-x='1' data-x='1' data-y=2>", "<form a=1\tb=2\nc=3>", "<form a=1 b=2 >",
        "<form a=x/ b=y/>", "<form/>", "<form name=f/>", "<form a='x'b='y'>", "<form a='1' a=2 a='3'>",
        "<form x=1 y='x=1' z=x=1>", "<form a=v1 b=v1 c=v1>", "<form a='v' bb='v' a='v'>",
        "<form class=\"a b\" style='c: d'>", "<form x='é😀' 汉='字'>", "<form a=1\u00a0b=2>",
        "<form action=\"a?b=1&amp;c=2\" method='xx'>", "<form method=\"none\" enctype=''>",
        "<form method=pOsT method=get>", "<form enctype=a enctype=b>", "<form\r\na=1\r\n>",
        "<form a=1\n>", "<form a=\n>", "<form a=1\r\n>", "<form a=\r\n>", "<form a=1\u2028>",
        "<form =x a=1>", "<form a/b=1 c>d=2>", "<form a=\"1\" junk \"loose\" b='2'>", "<form a=b c='d' e=f g>",
        "text<form a=1><form b=2>", "<formation x=1>", "<form a='1'>inner <input name=q></form>",
        "<form\u0001a=1 b\u0001c=2>", "<form a='x\ny' b=\"\r\">", "<form a = = b>", "<form a=='x'>"
    };
    private static final String[] NAMES = {"a", "A", "id", "Id", "action", "METHOD", "enctype", "data-x", "x_y", "é", "n:s"};
    private static final String[] VALUES = {"", "v", "a b", "x=y", "post", "GeT", "汉字", "a&amp;b", "'", "\"", "a>b", "😀", "/p?q=1"};
    private static final String[] SPACES = {" ", "  ", "\t", "\n", "\r\n", ""};

    @SuppressWarnings("unchecked")
    private static void record(String html) throws Exception {
        Form form = new Form(html);
        var field = Form.class.getDeclaredField("keyValueMap");
        field.setAccessible(true);
        var props = new TreeMap<String, String>();
        for (String key : ((Map<String, String>) field.get(form)).keySet()) props.put(key, form.getStringProperty(key));
        System.out.println(RustAnythingJson.write(Arrays.asList(html, props, form.getAction(), form.getMethod().name(), form.getEncoding())));
    }

    private static String attribute(Random rng) {
        String name = NAMES[rng.nextInt(NAMES.length)];
        String value = VALUES[rng.nextInt(VALUES.length)];
        String eq = SPACES[rng.nextInt(SPACES.length)] + "=" + (rng.nextBoolean() ? "" : SPACES[rng.nextInt(SPACES.length)]);
        switch (rng.nextInt(5)) {
            case 0: return name + eq + "'" + value + "'";
            case 1: return name + eq + "\"" + value + "\"";
            case 2: return name + eq + value;
            case 3: return name;
            default: return name + eq + (rng.nextBoolean() ? "'" : "\"") + value;
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) for (String sample : SAMPLES) record(sample);
        var rng = new Random(args.length == 0 ? 60817 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var html = new StringBuilder(rng.nextBoolean() ? "<form" : "< FoRm");
            int count = rng.nextInt(6);
            for (int j = 0; j < count; j++) html.append(SPACES[rng.nextInt(SPACES.length - 1)]).append(attribute(rng));
            html.append(rng.nextInt(4) == 0 ? "/>" : ">");
            if (rng.nextBoolean()) html.append("<input name=x value=1></form>");
            record(html.toString());
        }
    }
}
