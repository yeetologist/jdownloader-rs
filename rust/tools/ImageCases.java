import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.requests.FormData;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class ImageCases {
    private static final String[] TAGS = {
        "<input type=image name=a x=1 y=2>", "<input type='image' name='a' y='7' x='3'>",
        "<input type=IMAGE name=A X=4 y=5>", "<input type=image name=a>", "<input type=image x=1 y=2>",
        "<input type=image name=b x=0>", "<input type=image name=b y=9>", "<input type=image name=a x=1 y=2 disabled>",
        "<input type=image name='i j' x='10' y='20'>", "<input type=image name=a x=\"\" y=\"\">",
        "<input type=image name=a.x x=1 y=2>", "<input type=image name=\u00df x=1 y=2>",
        "<input name=a.x value=1>", "<input name=A.Y value=2 disabled>", "<input name=b.X>",
        "<input name=a.x.y>", "<input type=text name=a x=1 y=2>", "<button name=a x=1 y=2>",
        "<input type=submit name=go x=1 y=2>", "<input type=submit name=a.y>", "<input name=\u00df.x>",
        "<input name=\u1e9e.X>", "<input name=a.x.x>", "<select name=b.y><option value=1></select>",
        "<input type=hidden name=i j.x>", "<input type=image name=a x=1 y=2 x=8>"
    };

    private static List<Object> pairs(List<FormData> data) {
        List<Object> out = new ArrayList<>();
        for (FormData d : data) out.add(Arrays.asList(d.getName(), d.getValue()));
        return out;
    }

    private static void record(String html) {
        List<Object> results = new ArrayList<>();
        int n = Form.parseInputFields(html).size();
        for (int i = 0; i < n; i++) {
            Form form = new Form();
            List<InputField> fields = Form.parseInputFields(html);
            fields.forEach(form::addInputField);
            boolean image = fields.get(i).isType(InputField.InputType.IMAGE);
            for (int j = 0; j < n; j++) if (j != i) fields.get(j).setDisabled(true);
            results.add(List.of(image, pairs(form.getFormData())));
        }
        System.out.println(RustAnythingJson.write(List.of(html, results)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            record("");
            for (String tag : TAGS) record(tag);
            for (int a = 0; a < TAGS.length; a++) {
                for (int b = 0; b < TAGS.length; b++) {
                    if (a < 12 || b < 12) record(TAGS[a] + TAGS[b]);
                }
            }
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        for (int c = 0; c < 256; c++) {
            StringBuilder html = new StringBuilder();
            int count = rng.nextInt(7);
            for (int j = 0; j < count; j++) html.append(TAGS[rng.nextInt(TAGS.length)]);
            record(html.toString());
        }
    }
}
