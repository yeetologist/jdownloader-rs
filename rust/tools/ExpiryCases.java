import java.net.URL;
import java.time.Instant;
import java.time.ZoneOffset;
import java.time.format.DateTimeFormatter;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.Random;
import jd.http.Cookie;
import jd.http.Cookies;
import rustanything.RustAnythingJson;

public final class ExpiryCases {
    private static java.io.PrintStream output;
    private static final String[] FIXED = {
        "k=v",
        "k=v; Max-Age=0",
        "k=v; Max-Age=1",
        "k=v; max-age=3600",
        "k=v; MAX-AGE=-5",
        "k=v; Max-Age=+7",
        "k=v; Max-Age=007",
        "k=v; Max-Age=",
        "k=v; Max-Age",
        "k=v; Max-Age=1.5",
        "k=v; Max-Age=abc",
        "k=v; Max-Age= 42 ",
        "k=v; Max-Age=99999999999999999999",
        "k=v; Max-Age=-99999999999999999999",
        "k=v; Max-Age=100000000000",
        "k=v; Max-Age=10; Max-Age=20",
        "k=v; Max-Age=10; Max-Age=x",
        "k=v; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
        "k=v; expires=Sun, 06 Nov 1994 08:49:37 GMT",
        "k=v; EXPIRES=Thu, 01 Jan 1970 00:00:00 GMT",
        "k=v; Expires=Thu, 01 Jan 1970 00:00:01 GMT",
        "k=v; Expires=Fri, 31 Dec 2038 23:59:59 GMT",
        "k=v; Expires=Sunday, 06-Nov-94 08:49:37 GMT",
        "k=v; Expires=Wednesday, 21-Oct-15 07:28:00 GMT",
        "k=v; Expires=Sun Nov  6 08:49:37 1994",
        "k=v; Expires=Sun Nov 06 08:49:37 1994",
        "k=v; Expires=",
        "k=v; Expires",
        "k=v; Expires=never",
        "k=v; Expires=Wed, 21 Oct 2015 07:28:00 GMT; Max-Age=60",
        "k=v; Max-Age=60; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
        "k=v; Max-Age=bad; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
        "k=v; Expires=Wed, 21 Oct 2015 07:28:00 GMT; Expires=bad",
        "k=v; Expires=bad; Expires=Wed, 21 Oct 2015 07:28:00 GMT",
        "k=v; Expires=Wed, 21 Oct 2015 07:28:00 GMT; Max-Age=bad",
        "k=v; Expires=\"Wed, 21 Oct 2015 07:28:00 GMT\"",
        "k=v; Expires= Wed, 21 Oct 2015 07:28:00 GMT ",
        "k=v; Expires=Wed, 21 Oct 2015 07:28:60 GMT",
        "k=v; Expires=Wed, 32 Oct 2015 07:28:00 GMT",
        "k=v; Expires=Wed, 21 Foo 2015 07:28:00 GMT",
        "=v; Max-Age=60",
        "; Max-Age=60",
    };
    private static final DateTimeFormatter IMF = DateTimeFormatter.ofPattern("EEE, dd MMM yyyy HH:mm:ss 'GMT'", Locale.ENGLISH).withZone(ZoneOffset.UTC);
    private static final DateTimeFormatter RFC850 = DateTimeFormatter.ofPattern("EEEE, dd-MMM-yy HH:mm:ss 'GMT'", Locale.ENGLISH).withZone(ZoneOffset.UTC);
    private static final String[] KEYS = {"Expires", "expires", "Max-Age", "max-age", "Path", "Secure"};
    private static final String[] AGES = {"0", "1", "60", "-1", "+3", "86400", "x", "", "2147483648", "1e3"};
    private static final String[] JUNK = {"", "never", "0", "Wed, 21 Oct 2015", "Thu, 01 Jan 1970 00:00:00 GMT"};

    private static void record(String header) throws Exception {
        List<Cookie> cookies = Cookies.parseCookies(header, new URL("https://a.invalid/"), null, true).getCookies();
        Object result = null;
        if (!cookies.isEmpty()) {
            Cookie c = cookies.get(0);
            long expiry = c.getExpireDate();
            boolean relative = expiry != -1 && c.getCreationTime() == c.getHostTime();
            result = Arrays.asList(expiry == -1 ? "none" : relative ? "max-age" : "expires", expiry == -1 ? 0L : relative ? expiry - c.getCreationTime() : expiry);
        }
        output.println(RustAnythingJson.write(Arrays.asList(header, cookies.size(), result)));
    }

    private static String attribute(Random rng) {
        String key = KEYS[rng.nextInt(KEYS.length)];
        if (key.equalsIgnoreCase("Max-Age")) return key + "=" + AGES[rng.nextInt(AGES.length)];
        if (!key.equalsIgnoreCase("Expires")) return key;
        Instant at = Instant.ofEpochSecond(1 + (long) (rng.nextDouble() * 2366755200L));
        switch (rng.nextInt(4)) {
            case 0: return key + "=" + JUNK[rng.nextInt(JUNK.length)];
            case 1: return key + "=" + RFC850.format(at);
            default: return key + "=" + IMF.format(at);
        }
    }

    public static void main(String[] args) throws Exception {
        output = System.out;
        System.setOut(System.err);
        if (args.length == 0) for (String c : FIXED) record(c);
        var rng = new Random(args.length == 0 ? 51217 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            var header = new StringBuilder("k=v");
            int count = 1 + rng.nextInt(3);
            for (int j = 0; j < count; j++) header.append(rng.nextBoolean() ? "; " : ";").append(attribute(rng));
            record(header.toString());
        }
    }
}
