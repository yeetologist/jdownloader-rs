import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class SubmitCases {
    private static final String[] TYPES = {"is", "bs", "h", "bb", "t", "f"};
    private static final String[] TEXTS = {
        null, "", "Go", "go", "GO", "Send", "send now", "Download", "free download", "Premium",
        "ß", "SS", "\u212a", "k", "İ", "i", "Σ", "ς", "😀", "a😀b", "ǅ", "ǆ"
    };

    private static InputField.ElementType type(String code) {
        return switch (code) {
            case "is" -> InputField.InputType.SUBMIT;
            case "bs" -> InputField.ButtonType.SUBMIT;
            case "bb" -> InputField.ButtonType.BUTTON;
            case "t" -> InputField.InputType.TEXT;
            case "f" -> InputField.InputType.FILE;
            default -> InputField.InputType.HIDDEN;
        };
    }

    private static Object index(Form form, InputField field) {
        if (field == null) return null;
        List<InputField> list = form.getInputFields();
        for (int i = 0; i < list.size(); i++) if (list.get(i) == field) return (long) i;
        return "foreign";
    }

    private static Form build(List<List<Object>> spec) {
        Form form = new Form();
        for (List<Object> s : spec) {
            InputField f = new InputField((String) s.get(0), (String) s.get(1), type((String) s.get(2)));
            if ((Boolean) s.get(3)) f.setDisabled(true);
            form.addInputField(f);
        }
        return form;
    }

    private static void record(List<List<Object>> spec, List<String> queries) {
        Form form = build(spec);
        List<Object> fields = new ArrayList<>();
        for (InputField f : form.getInputFields()) {
            fields.add(Arrays.asList(f.getKey(), f.getValue(), f.isSubmitType(), f.isDisabled()));
        }
        int n = fields.size();
        List<Object> pairs = new ArrayList<>();
        for (int a = -1; a < n; a++) {
            for (int b = -1; b < n; b++) {
                Form g = build(spec);
                List<InputField> l = g.getInputFields();
                g.setPreferredSubmit(a < 0 ? null : l.get(a));
                g.setPreferredSubmit(b < 0 ? null : l.get(b));
                pairs.add(index(g, g.getPreferredSubmit()));
            }
        }
        List<Object> toggles = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            Form g = build(spec);
            InputField f = g.getInputFields().get(i);
            g.setPreferredSubmit(f);
            boolean was = f.isDisabled();
            f.setDisabled(!was);
            Object flipped = index(g, g.getPreferredSubmit());
            f.setDisabled(was);
            toggles.add(Arrays.asList(flipped, index(g, g.getPreferredSubmit())));
        }
        List<Object> named = new ArrayList<>();
        for (String q : queries) {
            Form g = build(spec);
            Object result;
            try {
                g.setPreferredSubmit(q);
                result = Arrays.asList(index(g, g.getPreferredSubmit()));
            } catch (IllegalArgumentException e) {
                result = "missing";
            }
            named.add(Arrays.asList(q, result));
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(spec, fields, index(form, form.getPreferredSubmit()), pairs, toggles, named)));
    }

    private static List<Object> f(String key, String value, String type, boolean disabled) {
        return Arrays.asList(key, value, type, disabled);
    }

    @SafeVarargs
    private static void fixed(List<String> queries, List<Object>... fields) {
        List<List<Object>> spec = new ArrayList<>();
        for (List<Object> x : fields) spec.add(x);
        record(spec, queries);
    }

    public static void main(String[] args) {
        List<String> q = Arrays.asList(TEXTS);
        if (args.length == 0) {
            fixed(q);
            fixed(q, f("a", "1", "h", false), f("b", "x", "t", false));
            fixed(q, f("go", "Go", "is", false));
            fixed(q, f("go", "Go", "is", true));
            fixed(q, f(null, "Go", "is", false), f("send", null, "bs", false));
            fixed(q, f(null, null, "is", false), f(null, "Send", "bs", false), f("k", "Go", "is", false));
            fixed(q, f("a", "Go", "is", false), f("a", "Go", "is", false), f("b", "go", "bs", false));
            fixed(q, f("a", "Go", "is", true), f("b", "GO", "is", false), f("c", "Go now", "bs", false));
            fixed(q, f("a", "Go", "bb", false), f("b", "Go", "h", false), f("c", "Go", "f", false));
            fixed(q, f("x", "free download", "is", false), f("y", "Download", "is", false));
            fixed(q, f("x", "ß", "is", false), f("y", "\u212a", "bs", false), f("z", "İ", "is", false));
            fixed(q, f("x", "ς", "is", false), f("y", "a😀b", "bs", false), f("z", "ǅ", "is", false));
            fixed(q, f(null, null, "bs", true), f(null, null, "is", false), f("n", "", "is", false));
            return;
        }
        Random rng = new Random(Long.parseLong(args[0]));
        int count = args.length > 1 ? Integer.parseInt(args[1]) : 256;
        for (int c = 0; c < count; c++) {
            List<List<Object>> spec = new ArrayList<>();
            int n = rng.nextInt(6);
            for (int i = 0; i < n; i++) {
                spec.add(f(rng.nextInt(3) == 0 ? null : "k" + rng.nextInt(3), TEXTS[rng.nextInt(TEXTS.length)],
                    TYPES[rng.nextInt(TYPES.length)], rng.nextInt(4) == 0));
            }
            List<String> queries = new ArrayList<>();
            for (int i = 0; i < 6; i++) queries.add(TEXTS[rng.nextInt(TEXTS.length)]);
            record(spec, queries);
        }
    }
}
