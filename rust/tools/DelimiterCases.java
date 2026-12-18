import java.net.URL;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.requests.PostFormDataRequest;
import rustanything.RustAnythingJson;

public final class DelimiterCases {
    private static final String[] VARIANTS = {"string", "url", "clone"};
    private static final String[] URLS = {
        "http://delimiter.invalid/upload", "https://delimiter.invalid/a?b=c", "http://sub.delimiter.invalid:8080/",
        "ftp://delimiter.invalid/x", "http://[::1]/delimiter.invalid", "not a url", ""
    };

    private static String generate(String variant, String url) throws Exception {
        switch (variant) {
            case "string": return new PostFormDataRequest(url).getBoundary();
            case "url": return new PostFormDataRequest(new URL(url)).getBoundary();
            default: return new PostFormDataRequest(url).cloneRequest().getBoundary();
        }
    }

    private static boolean digits(String text) {
        if (text.isEmpty()) return false;
        for (char c : text.toCharArray()) if (c < '0' || c > '9') return false;
        return true;
    }

    private static List<Object> shape(String boundary) {
        boolean ascii = boundary.chars().allMatch(c -> c >= 0x21 && c < 0x7f);
        int dashes = 0;
        while (dashes < boundary.length() && boundary.charAt(dashes) == '-') dashes++;
        String rest = boundary.substring(dashes);
        boolean numeric = digits(rest);
        boolean millis = numeric && rest.length() >= 29;
        boolean random = false;
        if (millis) {
            long value = Long.parseLong(rest.substring(13, 28));
            random = value >= 100000000000000L && value < 999999999999999L;
        }
        int excluded = boundary.length() - 2;
        return Arrays.asList(dashes, ascii, numeric, millis, random, excluded >= 48 && excluded <= 70);
    }

    private static void record(String variant, String url) {
        Object result;
        String error = null;
        try {
            result = shape(generate(variant, url));
        } catch (Exception e) {
            result = null;
            error = e.getClass().getName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(variant, url, result, error)));
    }

    public static void main(String[] args) throws Exception {
        if (args.length == 0) {
            for (int round = 0; round < 4; round++) for (String variant : VARIANTS) for (String url : URLS) record(variant, url);
            return;
        }
        var rng = new Random(Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) record(VARIANTS[rng.nextInt(VARIANTS.length)], URLS[rng.nextInt(URLS.length)]);
    }
}
