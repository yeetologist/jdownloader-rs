import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashMap;
import java.util.HexFormat;
import java.util.List;
import java.util.Random;
import jd.http.Browser;
import jd.parser.html.Form;
import rustanything.RustAnythingJson;

public final class MixedCases {
    private static final String HTML = "<form action='https://example.invalid/send' method=post enctype=multipart/form-data>"
        + "<input name=x value='a b'><input type=file name=f><input name=x value=last></form>";

    static void record(Path dir, String name, byte[] data) throws Exception {
        var path = dir.resolve(name);
        Files.write(path, data);
        var form = Form.getForms(HTML)[0];
        var field = form.getInputField("f");
        field.setDisabled(false);
        field.setFileToPost(path.toFile());
        var headers = new HashMap<String,String>();
        var bytes = PlanCases.capture(new Browser().createFormRequest(form), headers);
        var hex = HexFormat.of();
        System.out.println(RustAnythingJson.write(List.of(HTML, name, hex.formatHex(data), headers.get("Content-Type"),
            headers.get("Content-Length"), hex.formatHex(bytes.toByteArray()))));
    }

    public static void main(String[] args) throws Exception {
        Path dir = Files.createTempDirectory("mixed");
        var names = List.of("empty.bin", "test file.dat", "雪.bin");
        if (args.length == 0) {
            for (var name : names) for (var data : List.of(new byte[0], new byte[]{0,13,10,-1}, new byte[1025])) record(dir,name,data);
        } else {
            var random = new Random(Long.parseLong(args[0]));
            for (int i=0;i<256;i++) {
                var data = new byte[random.nextInt(128)];
                random.nextBytes(data);
                record(dir,names.get(random.nextInt(names.size())),data);
            }
        }
    }
}
