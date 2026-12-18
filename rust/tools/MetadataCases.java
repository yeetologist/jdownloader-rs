import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class MetadataCases {
    private static final String[] SAMPLES = {
        "", "<input>", "<input name=x value=y>", "<INPUT NAME='A' VALUE='2' TYPE='Text'>",
        "<input type=checkbox name=c value=on>", "<input type=checkbox name=c value=on checked>",
        "<input type='radio' name='r' value='1'>", "<input type=\"radio\" name=r value=2 checked>",
        "<input type=checkbox name=c>", "<input type=checkbox name=c value=a value=b>",
        "<input type=submit>", "<input type=SUBMIT name=go value=Go>", "<input type=image name=i src=x.png>",
        "<input type=reset name=r>", "<input type=button name=b>", "<input type=weird name=w>",
        "<input type=file name=f>", "<input type=hidden name=h value=1 id=hid class='a b'>",
        "<button>Go</button>", "<button name=go type=submit>", "<button type=reset>", "<button type=Button>",
        "<button type=bogus name=x value=1>", "<BUTTON name=x>", "<textarea name=t rows=3>text</textarea>",
        "<select name=s><option value=1>A<option selected value=2>B<option value='3 3'>C</select>",
        "<select name=s><option>none</option></select>", "<select name=s><option value=only></select>",
        "<select name=s><option value=a><option value=a></select>",
        "<input name=a name=b type=text type=hidden value=1 data-x=y>", "<input name=x disabled value=1>",
        "<input id=a&b name='q r' value='x y' placeholder=\"Type here\">",
        "<input name=x value=1 onclick=\"go('a=b')\">", "<input type=password name=p autocomplete=off>",
        "<input name=u value=http://example.invalid/a?b=c>", "<input type=email required name=e>",
        "<select name=s disabled><option value=1></select>", "<input type = 'checkbox' name=c value=1 CHECKED>"
    };

    private static List<Object> field(InputField f) {
        var t = f.getElementType();
        List<Object> props = new ArrayList<>();
        for (var k : new String[] {"<INPUTFIELD:TYPEVALUE>", "<INPUTFIELD:CHECKED>", "<INPUTFIELD:DISABLED>"}) {
            props.add(f.getProperty(k, null));
        }
        List<Object> select = new ArrayList<>();
        for (int i = 0; f.containsProperty("<SELECT:VALUE:" + i + ">"); i++) {
            select.add(f.getProperty("<SELECT:VALUE:" + i + ">", null));
        }
        List<Object> attrs = new ArrayList<>();
        for (var k : new String[] {"name", "type", "value", "id", "class", "src", "rows", "data-x", "placeholder", "onclick", "required", "selected"}) {
            attrs.add(f.getProperty(k, null));
        }
        return Arrays.asList(f.getKey(), f.getValue(), f.isDisabled(), String.valueOf(t.getElementType()),
            t.element(), t.type(), f.isSubmitType(), props, select, attrs);
    }

    private static void record(String html) {
        var fields = Form.parseInputFields(html).stream().map(MetadataCases::field).toList();
        System.out.println(RustAnythingJson.write(Arrays.asList(html, field(InputField.parse(html)), fields)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String sample : SAMPLES) record(sample);
        }
        var rng = new Random(args.length == 0 ? 47713 : Long.parseLong(args[0]));
        String[] elements = {"input", "button", "select", "textarea", "INPUT"};
        String[] types = {"text", "checkbox", "radio", "submit", "hidden", "file", "image", "reset", "button", "Submit", "bogus"};
        String[] values = {"", "a b", "汉字", "abc", "é", "a+b", "1&amp;2", "😀", "x=y"};
        for (int i = 0; i < 256; i++) {
            String q = rng.nextBoolean() ? "\"" : "'";
            String el = elements[rng.nextInt(elements.length)];
            String tag = "<" + el;
            if (rng.nextInt(4) > 0) tag += " type=" + q + types[rng.nextInt(types.length)] + q;
            if (rng.nextBoolean()) tag += " name=" + q + values[rng.nextInt(values.length)] + q;
            if (rng.nextBoolean()) tag += " value=" + q + values[rng.nextInt(values.length)] + q;
            if (rng.nextBoolean()) tag += " id=" + q + "i" + i + q;
            if (rng.nextBoolean()) tag += " checked";
            if (rng.nextBoolean()) tag += " disabled";
            tag += ">";
            if (el.equalsIgnoreCase("select")) {
                int n = rng.nextInt(4);
                for (int j = 0; j < n; j++) tag += "<option value=" + q + values[rng.nextInt(values.length)] + q + ">o";
                tag += "</select>";
            } else if (!el.equalsIgnoreCase("input")) {
                tag += "x</" + el + ">";
            }
            record(tag);
        }
    }
}
