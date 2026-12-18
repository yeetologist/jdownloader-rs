import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Cookie;
import jd.http.Cookies;
import rustanything.RustAnythingJson;

public final class JarCases {
    private static java.io.PrintStream output;
    private static final String[] KEYS = {"k", "K", "SID", "sid", "", "x y", "dummy"};
    private static final String[] VALUES = {null, "", "v", "w", "dummy", "a=b"};
    private static final String[] DOMAINS = {"a.invalid", "www.a.invalid", "A.Invalid", ".a.invalid", "sub.a.invalid"};
    private static final String[] PATHS = {"/", "/p", "/p/q", "/P"};
    private static final String[] SITES = {null, "Lax", "Strict", "None"};

    private static List<Object> describe(Cookie c) {
        return Arrays.asList(c.getKey(), c.getValue(), c.getDomain(), c.getPath(), c.isHostOnly(), c.isSecure(), c.getSetSameSite());
    }

    private static Cookie cookie(String key, String value, String domain, String path, boolean hostOnly, boolean secure, String site) {
        Cookie.ServerCookie c = new Cookie.ServerCookie();
        c.setHost("a.invalid");
        c.setKey(key);
        c.setValue(value);
        c.setDomain(domain);
        c.setPath(path);
        c.setHostOnly(hostOnly);
        c.setSecure(secure);
        c.setSameSite(site);
        return c;
    }

    private static List<Object> apply(Cookies jar, Object[] op) {
        String kind = (String) op[0];
        if (kind.equals("add")) {
            Cookie c = cookie((String) op[1], (String) op[2], (String) op[3], (String) op[4], (Boolean) op[5], (Boolean) op[6], (String) op[7]);
            jar.add(c);
            List<Object> ret = new ArrayList<>();
            ret.add("add");
            ret.add(describe(c));
            return ret;
        } else if (kind.equals("remove")) {
            boolean removed = jar.remove((String) op[1]);
            return Arrays.asList("remove", op[1], removed);
        }
        jar.clear();
        return Arrays.asList("clear");
    }

    private static void record(Object[][] ops) {
        Cookies jar = new Cookies();
        List<Object> applied = new ArrayList<>();
        for (Object[] op : ops) applied.add(apply(jar, op));
        List<Object> result = new ArrayList<>();
        for (Cookie c : jar.getCookies()) result.add(describe(c));
        output.println(RustAnythingJson.write(Arrays.asList(applied, result)));
    }

    private static Object[] add(String key, String value, String domain, String path, boolean hostOnly, boolean secure) {
        return new Object[] {"add", key, value, domain, path, hostOnly, secure, null};
    }

    private static final Object[][][] FIXED = {
        {add("k", "1", "a.invalid", "/", true, false), add("k", "2", "a.invalid", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("j", "2", "a.invalid", "/", true, false), add("k", "3", "a.invalid", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("K", "2", "a.invalid", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("k", "2", "a.invalid", "/p", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("k", "2", "a.invalid", "/", false, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("k", "2", "A.INVALID", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("k", "2", "www.a.invalid", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, true), add("k", "2", "a.invalid", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("k", "2", "a.invalid", "/", true, true)},
        {add("k", "1", "a.invalid", "/", true, true), add("k", "2", "a.invalid", "/", true, true)},
        {add("", "1", "a.invalid", "/", true, true), add("", "2", "a.invalid", "/", true, false)},
        {add("k", null, "a.invalid", "/", true, false), add("k", "", "a.invalid", "/", true, false)},
        {add("a", "1", "a.invalid", "/", true, false), add("b", "1", "a.invalid", "/", true, false), add("c", "1", "a.invalid", "/", true, false), add("b", "2", "a.invalid", "/", true, false)},
        {add("k", "1", "a.invalid", "/", true, false), add("K", "2", "a.invalid", "/", true, false), {"remove", "k"}},
        {add("K", "1", "a.invalid", "/", true, false), add("SID", "2", "a.invalid", "/", true, false), {"remove", "k"}},
        {add("k", "1", "a.invalid", "/", true, false), {"remove", "missing"}},
        {add("k", "1", "a.invalid", "/", true, false), {"remove", ""}},
        {add("", "1", "a.invalid", "/", true, false), {"remove", ""}},
        {add("k", "1", "a.invalid", "/", true, false), add("j", "1", "a.invalid", "/", true, false), {"clear"}},
        {{"clear"}, add("k", "1", "a.invalid", "/", true, false), {"clear"}, add("j", "1", "a.invalid", "/", true, false)},
        {{"remove", "k"}},
        {},
    };

    private static String pick(Random rng, String[] values) {
        return values[rng.nextInt(values.length)];
    }

    private static Object[] randomOp(Random rng) {
        int kind = rng.nextInt(10);
        if (kind < 7) {
            return new Object[] {"add", pick(rng, KEYS), pick(rng, VALUES), pick(rng, DOMAINS), pick(rng, PATHS), rng.nextBoolean(), rng.nextInt(3) == 0, pick(rng, SITES)};
        } else if (kind < 9) {
            return new Object[] {"remove", pick(rng, KEYS)};
        }
        return new Object[] {"clear"};
    }

    public static void main(String[] args) throws Exception {
        output = System.out;
        System.setOut(System.err);
        if (args.length == 0) for (Object[][] ops : FIXED) record(ops);
        Random rng = new Random(args.length == 0 ? 71216 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            int count = rng.nextInt(12);
            Object[][] ops = new Object[count][];
            for (int j = 0; j < count; j++) ops[j] = randomOp(rng);
            record(ops);
        }
    }
}
