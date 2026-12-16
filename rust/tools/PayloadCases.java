import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class PayloadCases {
    private static final String[] TAGS = {
        "<input type=submit>", "<input name=go type='submit' value='ok'>",
        "<button name='x'>Go</button>", "<button disabled name='x'>Go</button>",
        "<input type=submit disabled>", "<input name=q value=1>", "<input name=q value=2>",
        "<button type=reset name=no>", "<input type=checkbox checked name=c>",
        "<select name=x><option value=1></select>", "<button type=button name=b>",
        "<!--<button name=no>-->", "<button type=invalid name=next>",
        "<input name=go type=SUBMIT value='a b'>", "<input type=text>", "<input name=n>",
        "<input name=d disabled value=z>", "<textarea name=t>hi</textarea>",
        "<input type=hidden name=h value=''>", "<input type=submit name=s2 value=two>"
    };

    private static List<Object> run(String html, int choice) {
        var form = new Form();
        var fields = Form.parseInputFields(html);
        fields.forEach(form::addInputField);
        if (choice >= 0 && choice < fields.size()) form.setPreferredSubmit(fields.get(choice));
        var payload = new ArrayList<Object>();
        for (var data : form.getFormData()) payload.add(Arrays.asList(data.getName(), data.getValue()));
        return Arrays.asList(html, choice, payload);
    }

    private static void emit(Random rng) {
        for (int i = 0; i < 256; i++) {
            var html = new StringBuilder();
            int count = rng.nextInt(9);
            for (int j = 0; j < count; j++) html.append(TAGS[rng.nextInt(TAGS.length)]);
            int choice = rng.nextInt(count + 2) - 1;
            System.out.println(RustAnythingJson.write(run(html.toString(), choice)));
        }
    }

    public static void main(String[] args) {
        emit(new Random(args.length == 0 ? 20261216L : Long.parseLong(args[0])));
    }
}
