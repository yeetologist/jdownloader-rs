import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class ParserCases {
    private static final String[] SAMPLES = {
        "", "plain text", "<input>", "<input name=x value=y>", "<INPUT NAME='A' VALUE='2'>",
        "<input name='a b' value='x&amp;y +%~*!😀'>", "<input name=foo value=bar/>",
        "<input type='checkbox' name='x' value='yes'>", "<input type=radio name=a value=b>",
        "<input name='a' value='x' disabled='false'>", "<input type=file name=f>",
        "<input name='x' value='1'><input name='x' value='2'>", "<button name='send'>Go</button>",
        "<textarea name='msg'>ignored?</textarea>", "<input name='' value=''>",
        "<select name='id'><option value='a'>A<option selected value='b'>B</select>",
        "<select name=x><option value=1></select><input name=b value=2>",
        "<!--<input name=comment>--><script><input name=script></script><input name=real>",
        "<input name='a>b' value='a<b'>", "<input name='a' value='x disabled y'>",
        "<input name=first name='second' value=raw value='quoted'>", "<input type='submit'>",
        "<button type=reset>reset</button>", "<button type=invalid>", "<input name='single' value=\"don't\">",
        "<input name='x' value='1\n2'>", "<input name='name' value='a=12&b=3'>",
        "<input name='x' value='a\"b'>", "<input name='x' value='z' disabled>", "<input type=hidden name=x>",
        "<input name=\"hello\" value=\"abc\">", "<input type=\"checkbox\" value=\"abc\">",
        "<input name=leading value=\"a b\">", "<input name=a name=\"b\">", "<input type=\"file\" name=\"upload\">",
        "<INPUT NAME=foo VALUE=bar DISABLED>", "<input value=\"1\" checked type=\"radio\">",
        "<input type=\"submit\" name=go>", "<input name=\"a\"value=\"b\">", "<input name=foo value=bar disabled>"
    };

    private static List<Object> field(InputField f) {
        return Arrays.asList(f.getKey(), f.getValue(), f.isDisabled());
    }

    private static void record(String html) {
        var fields = Form.parseInputFields(html).stream().map(ParserCases::field).toList();
        System.out.println(RustAnythingJson.write(Arrays.asList(html, field(InputField.parse(html)), fields)));
    }

    public static void main(String[] args) {
        if (args.length > 0 && args[0].equals("mixed")) {
            String[] fragments = {
                "<input name='a' value='A'>", "<button name=go>Send</button>",
                "<textarea name=body>text</textarea>", "<input name=foo value='a>b'>",
                "<select name='s'><option value='1'>A<option selected value='2'>B</select>",
                "<script><input name=skip></script>", "<!--<input name=skip>-->",
                "<input type=checkbox name=x value=1>", "<input name='x' disabled>",
                "<input name=\"y\" value=\"it's here\">", "<input name=\"z\" value=\"a>b\">",
                "<input type=file>", "<input name='foo' value='&amp;'>"
            };
            for (var a : fragments) for (var b : fragments) record(a + b);
            for (String html : new String[] {
                "It's <input name=\"test\" value=\"a>b\">",
                "<input name=\"a\" value=\"x\">It's <input name=\"test\" value=\"a>b\">",
                "<input name=x\u00a0disabled>", "<input name=foo\u00a0value=bar>",
                "<input name='a' value='b'><select name=s><option value='one'>first</select>"
            }) record(html);
            return;
        }
        if (args.length == 0) {
            for (String sample : SAMPLES) record(sample);
        }
        var rng = new Random(args.length == 0 ? 93511 : Long.parseLong(args[0]));
        String[] types = {"text", "checkbox", "radio", "submit", "hidden", "file", "unknown"};
        String[] values = {"", "a b", "汉字", "a>b", "abc", "é", "a+b", "1&amp;2", "😀", "~%*._-"};
        for (int i = 0; i < 256; i++) {
            String q = rng.nextBoolean() ? "\"" : "'";
            String type = types[rng.nextInt(types.length)];
            String tag = "<input type=" + q + type + q;
            if (rng.nextBoolean()) tag += " name=" + q + values[rng.nextInt(values.length)] + q;
            if (rng.nextBoolean()) tag += " value=" + q + values[rng.nextInt(values.length)] + q;
            if (rng.nextBoolean()) tag += " checked";
            if (rng.nextBoolean()) tag += " disabled";
            record(tag + ">");
        }
    }
}
