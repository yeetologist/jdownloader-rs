import jd.parser.html.Form;
import jd.parser.html.InputField;

public final class FormWorkload {
    public static void main(String[] args) {
        String[] keys = {"filename", "file_name", "downloadLink", "download_url", "fileSize", "fileId"};
        String[] queries = {"filenam", "download_url", "link", "id", "fileSize", "file"};
        var form = new Form();
        for (var key : keys) {
            form.addInputField(new InputField(key, ""));
        }
        for (int run = 0; run < 6; run++) {
            long checksum = 0;
            long start = System.nanoTime();
            for (int i = 0; i < 100000; i++) {
                checksum += form.getBestVariable(queries[i % queries.length]).length();
            }
            System.out.println(checksum + " " + (System.nanoTime() - start) / 100000);
        }
    }
}
