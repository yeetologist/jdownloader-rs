import java.io.File;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.requests.FormData;
import jd.parser.html.Form;
import jd.parser.html.InputField;
import rustanything.RustAnythingJson;

public final class UploadCases {
    private static final String[] TAGS = {
        "<input type=file name=f>", "<input type=file>", "<input type=FILE name='doc' value='a.txt'>",
        "<input type=file name=f value=x disabled>", "<input type=text name=f value=a.txt>",
        "<input type=file name='' value='a.txt'>", "<input type=file name=f value=''>",
        "<input type=file name=f value='dir/sub/汉字 😀.bin'>", "<input type=file name='é' value='/abs//p/'>",
        "<input type=file name=f value='a\\b\\c.txt'>", "<input type=file name=f value='/'>",
        "<input type=file name=f value='//'>", "<input type=file name=f value='./x/../y'>",
        "<input type=file name=f value='C:\\Users\\x.txt'>", "<input type=file name=f value=' sp .txt '>",
        "<button type=submit name=f value=a>", "<input type=image name=f value=a>",
        "<input type=hidden name=f value=/a/b>", "<select name=f><option value=a></select>",
        "<input type=file name=f value='trail/'>", "<input type=file name=f value='a///b//c'>"
    };
    private static final String[] PATHS = {
        null, "/", "/a", "/a/b.txt", "//a//b//", "/tmp/汉字/😀 x.bin", "/x/./y/../z", "/a\\b", "/sp /x y ", "/.hidden"
    };

    private static void record(String html, boolean enable, boolean set, String path) {
        InputField field = InputField.parse(html);
        if (enable) field.setDisabled(false);
        if (set && field.isType(InputField.InputType.FILE)) field.setFileToPost(path == null ? null : new File(path));
        Form form = new Form();
        form.addInputField(field);
        List<Object> parts = new ArrayList<>();
        for (FormData data : form.getFormData()) {
            if (data.getType() == FormData.Type.FILE) {
                parts.add(Arrays.asList(data.getName(), data.getValue(), data.getFile().getPath()));
            }
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(html, enable, set, path, parts)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String tag : TAGS) {
                record(tag, false, false, null);
                record(tag, true, false, null);
                for (String path : PATHS) record(tag, true, true, path);
                record(tag, false, true, "/d/e.txt");
            }
            return;
        }
        var rng = new Random(Long.parseLong(args[0]));
        String[] names = {"", "f", "汉字", "é", "a b", "😀", "x=y"};
        String[] segs = {"", "a", "汉字", "😀", "..", ".", "b c", "x\\y", "e.txt", " "};
        String[] types = {"file", "FILE", "File", "text", "submit", "image"};
        for (int i = 0; i < 256; i++) {
            String q = rng.nextBoolean() ? "\"" : "'";
            StringBuilder p = new StringBuilder(rng.nextBoolean() ? "/" : "");
            int n = rng.nextInt(5);
            for (int j = 0; j < n; j++) p.append(segs[rng.nextInt(segs.length)]).append(rng.nextInt(3) == 0 ? "//" : "/");
            if (rng.nextBoolean()) p.append(segs[rng.nextInt(segs.length)]);
            String tag = "<input type=" + types[rng.nextInt(types.length)];
            if (rng.nextInt(5) > 0) tag += " name=" + q + names[rng.nextInt(names.length)] + q;
            if (rng.nextBoolean()) tag += " value=" + q + p + q;
            if (rng.nextInt(4) == 0) tag += " disabled";
            tag += ">";
            boolean set = rng.nextInt(3) == 0;
            String path = set && rng.nextInt(4) > 0 ? "/" + p : null;
            record(tag, rng.nextBoolean(), set, path);
        }
    }
}
