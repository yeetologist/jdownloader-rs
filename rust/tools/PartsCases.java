import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.requests.FormData;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class PartsCases {
    private static final String[] TAGS = {
        "<input name=q>", "<input name=q value='a b'>", "<button name=b value=one>",
        "<button name=b value=two>", "<input type=submit>", "<input type=file name=f>",
        "<input type=image name=i x=1 y=2>", "<input name=I.X disabled>",
        "<input name=i.y value=3>", "<input type=file>", "<input type=file name=skip>",
        "<select name=s><option value=1></select>", "<input type=image name=i y=5>"
    };

    private static List<FormData> parts(String html, int choice) {
        var form = new Form();
        var fields = Form.parseInputFields(html);
        for (var field : fields) {
            if (field.isType(InputField.InputType.FILE) && "f".equals(field.getKey())) {
                field.setValue("synthetic/one.txt");
                field.setDisabled(false);
            }
            form.addInputField(field);
        }
        if (choice >= 0) form.setPreferredSubmit(fields.get(choice));
        return form.getFormData();
    }

    public static void main(String[] args) {
        if (args.length > 0 && args[0].equals("bench")) {
            String html = "<input name=q><input type=image name=i x=1 y=2><input type=file name=f><button name=b value=go>";
            for (int round = 0; round < 6; round++) {
                long checksum = 0;
                long start = System.nanoTime();
                for (int i = 0; i < 2000; i++) {
                    for (var part : parts(html, -1)) {
                        checksum += part.getName().length();
                        if (part.getValue() != null) checksum += part.getValue().length();
                    }
                }
                System.out.println(checksum + " " + (System.nanoTime() - start) / 2000);
            }
            return;
        }
        var rng = new Random(args.length == 0 ? 79941 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var html = new StringBuilder();
            int count = rng.nextInt(12);
            for (int j = 0; j < count; j++) html.append(TAGS[rng.nextInt(TAGS.length)]);
            int choice = rng.nextInt(count + 1) - 1;
            var input = html.toString();
            var data = parts(input, choice).stream().map(p -> Arrays.asList(p.getType().name(),
                p.getName(), p.getValue(), p.getFile() == null ? null : p.getFile().getPath())).toList();
            System.out.println(RustAnythingJson.write(List.of(input, choice, data)));
        }
    }
}
