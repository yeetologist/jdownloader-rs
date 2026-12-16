import jd.parser.html.Form;

public final class ParserWorkload {
    public static void main(String[] args) {
        String html = "<input name='file' value='a+b'><button name=go>Save</button><select name=mode><option value=1></select>";
        for (int run = 0; run < 6; run++) {
            long checksum = 0;
            long start = System.nanoTime();
            for (int i = 0; i < 2000; i++) {
                for (var field : Form.parseInputFields(html)) {
                    checksum += field.getKey().length() + field.getValue().length();
                }
            }
            System.out.println(checksum + " " + (System.nanoTime() - start) / 2000);
        }
    }
}
