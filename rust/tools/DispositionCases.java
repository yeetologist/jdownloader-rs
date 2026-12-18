import java.util.Arrays;
import java.util.Random;
import org.appwork.utils.net.httpconnection.HTTPConnectionUtils;
import rustanything.RustAnythingJson;

public final class DispositionCases {
    private static java.io.PrintStream output;
    private static final String[] FIXED = {
        "", " ", "attachment", "inline;", " Attachment ; ", "attachment; filename=", "attachment;filename =  ",
        "attachment; filename=foo.html", "attachment; filename=\"foo.html\"", "attachment; filename='foo.html'",
        "attachment; filename=\"foo bar.html\"; size=3", "attachment; filename=foo.html;", "attachment; filename=foo;bar.html",
        "attachment; filename=\"a\\\"b.html\"", "attachment; filename=\"unterminated", "attachment; filename = \" x.txt \" ",
        "attachment; FILENAME=Up.txt", "attachment; file_name=fn.txt", "form-data; name=\"field\"", "attachment; xfilename=x.txt",
        "attachment; filename=\\\\\\lead.txt", "attachment; filename*=UTF-8''foo-%c3%a4.html",
        "attachment; filename*=utf-8''%E2%82%AC%20rates.txt", "attachment; filename*=UTF-8'en'a+b.txt",
        "attachment; filename*=ISO-8859-1''%E4.txt", "attachment; filename*=latin1''%E4.txt", "attachment; filename*=US-ASCII''%E4x.txt",
        "attachment; filename*=UTF-8''%", "attachment; filename*=UTF-8''%zz.txt", "attachment; filename*=UTF-8''%+1x", "attachment; filename*=UTF-8''%-1x",
        "attachment; filename*=UTF-8''%-0x", "attachment; filename*=UTF-8''%FF.txt", "attachment; filename*=UTF-8''%C3.txt",
        "attachment; filename*=''x.txt", "attachment; filename*=bogus''x.txt", "attachment; filename*=UTF-8''%5C%5Cy.txt",
        "attachment; filename*=UTF-8''%20", "attachment; filename*=UTF-8''a.txt; filename=b.txt", "attachment; filename=b.txt; filename*=UTF-8''a.txt",
        "attachment; filename*=\"UTF-8''q%C3%A4.txt\"", "attachment; filename*=\"plain.txt\"", "attachment; filename*=plain.txt",
        "attachment; filename*= ; x", "attachment; filename*=\"a.txt\"; size=1", "attachment;filename*=UTF-8''x.txt;",
        "filename=bare.txt", "attachment filename=space.txt", "attachment; afilename=x", "attachment; size=1", "garbage",
    };
    private static final String[] TYPES = {"attachment", "inline", "Attachment", "form-data", "", "attachment ", "x"};
    private static final String[] KEYS = {"filename", "FileName", "filename*", "FILENAME*", "file_name", "name", "xfilename", "size", "afilename", "filename "};
    private static final String[] CHARSETS = {"UTF-8", "utf-8", "utf8", "ISO-8859-1", "iso-8859-1", "latin1", "US-ASCII", "ascii", ""};
    private static final String[] LANGS = {"", "en", "de-DE"};
    private static final String[] PARTS = {"a", "b.txt", " ", "+", "%20", "%c3%a4", "%E2%82%AC", "%FF", "%C3", "%", "%2", "%zz", "%5C", "\\", ";", "'", "\"", "=", "x y", "\u00e4", "..", "/", "%2F", "%+1", "%-1", "%41"};

    private static void record(String header) {
        output.println(RustAnythingJson.write(Arrays.asList(header, HTTPConnectionUtils.getFileNameFromDispositionHeader(header))));
    }

    private static String pick(Random rng, String[] values) {
        return values[rng.nextInt(values.length)];
    }

    private static String value(Random rng, boolean extended) {
        var text = new StringBuilder();
        if (extended && rng.nextInt(4) != 0) text.append(pick(rng, CHARSETS)).append('\'').append(pick(rng, LANGS)).append('\'');
        int count = rng.nextInt(5);
        for (int i = 0; i < count; i++) text.append(pick(rng, PARTS));
        switch (rng.nextInt(4)) {
            case 0: return "\"" + text + "\"";
            case 1: return rng.nextBoolean() ? "'" + text + "'" : "\"" + text;
            default: return text.toString();
        }
    }

    public static void main(String[] args) {
        output = System.out;
        System.setOut(System.err);
        if (args.length == 0) for (String c : FIXED) record(c);
        var rng = new Random(args.length == 0 ? 61216 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var header = new StringBuilder(pick(rng, TYPES));
            int count = rng.nextInt(4);
            for (int j = 0; j < count; j++) {
                String key = pick(rng, KEYS);
                header.append(rng.nextBoolean() ? "; " : ";").append(key).append(pick(rng, new String[] {"=", " = ", "= ", "="})).append(value(rng, key.endsWith("*")));
            }
            if (rng.nextInt(6) == 0) header.append(';');
            record(header.toString());
        }
    }
}
