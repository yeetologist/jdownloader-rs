import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class SelectionCases {
    private static final String[] TAGS = {
        "<input type=submit>", "<input name=go type='submit' value='ok'>",
        "<button name='x'>Go</button>", "<button disabled name='x'>Go</button>",
        "<input type='image' name='i'>", "<input type=submit disabled>",
        "<button type=reset name=no>", "<input type=checkbox checked name=c>",
        "<select name=x><option value=1></select>", "<button type=button>",
        "<!--<button name=no>-->", "<button type=invalid name=next>",
        "<input name=go type=SUBMIT value='a b'>", "<input type=text>"
    };

    private static int selected(String html) {
        var form = new Form();
        var fields = Form.parseInputFields(html);
        fields.forEach(form::addInputField);
        var preferred = form.getPreferredSubmit();
        for (int i = 0; i < fields.size(); i++) {
            if (fields.get(i) == preferred) return i;
        }
        if (preferred != null) throw new AssertionError();
        return -1;
    }

    public static void main(String[] args) {
        if (args[0].equals("bench")) {
            String html = "<input name=q><button disabled><input type=submit><button name=go value=Go>";
            for (int run = 0; run < 6; run++) {
                long checksum = 0;
                long start = System.nanoTime();
                for (int i = 0; i < 2000; i++) checksum += selected(html);
                System.out.println(checksum + " " + (System.nanoTime() - start) / 2000);
            }
            return;
        }
        var rng = new Random(Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var html = new StringBuilder();
            int count = rng.nextInt(9);
            for (int j = 0; j < count; j++) html.append(TAGS[rng.nextInt(TAGS.length)]);
            var input = html.toString();
            System.out.println(RustAnythingJson.write(List.of(input, selected(input))));
        }
    }
}
