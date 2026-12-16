import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import java.util.TreeMap;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class FormCases {
    private static final String[] KEYS = {null, "", "file", "FILE", "fiLe", "files", "foo", "boo", "a.b", "a+b", "a\\Eb", "[id]", "é", "É", "é", "😀", "😃", "k", "K", "ı", "I", "id\n", "汉字", "a\0b"};
    private static final String[] VALUES = {null, "", " foo ", "a=b&c", "😀", "\ttrim\n", " keep ", "x+y", "é"};

    private static String pick(Random rng, String[] values) {
        return values[rng.nextInt(values.length)];
    }

    private static List<Object> snapshot(Form form, String query, String name) {
        var fields = new ArrayList<Object>();
        for (InputField input : form.getInputFields()) {
            fields.add(Arrays.asList(input.getKey(), input.getValue(), input.isDisabled()));
        }
        var first = form.getInputFieldByName(name);
        int index = -1;
        for (int i = 0; i < form.getInputFields().size(); i++) {
            if (form.getInputFields().get(i) == first) {
                index = i;
                break;
            }
        }
        return Arrays.asList(fields, form.getBestVariable(query), index, form.hasInputFieldByName(name),
            form.getPropertyString(), new TreeMap<>(form.getVarsMap()));
    }

    public static void main(String[] args) {
        var rng = new Random(args.length == 0 ? 83167 : Long.parseLong(args[0]));
        for (int n = 0; n < 256; n++) {
            var form = new Form();
            var inputs = new ArrayList<Object>();
            int count = n % 10;
            for (int i = 0; i < count; i++) {
                String key = pick(rng, KEYS);
                String value = pick(rng, VALUES);
                boolean disabled = rng.nextBoolean();
                int index = rng.nextInt(count + 3) - 1;
                var field = new InputField(key, value);
                field.setDisabled(disabled);
                inputs.add(Arrays.asList(key, value, disabled, index));
                form.addInputFieldAt(field, index);
            }
            String query = KEYS[n % KEYS.length];
            String name = KEYS[1 + rng.nextInt(KEYS.length - 1)];
            String value = pick(rng, VALUES);
            var before = snapshot(form, query, name);
            form.put(name, value);
            var after = snapshot(form, query, name);
            System.out.println(RustAnythingJson.write(Arrays.asList(inputs, query, name, value, before, after)));
        }
    }
}
