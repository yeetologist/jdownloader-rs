import java.net.URL;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Browser;
import org.appwork.utils.net.httpconnection.HTTPConnectionImpl;
import rustanything.RustAnythingJson;

public final class StatusCases {
    private static java.io.PrintStream output;
    private static final int[] CODES = {-2, -1, 0, 1, 99, 100, 101, 199, 200, 201, 204, 206, 299, 300, 301, 302, 304, 307, 308, 399, 400, 401, 403, 404, 405, 410, 416, 429, 499, 500, 502, 503, 504, 599, 600, 999, 1000, 65535, 65536, Integer.MAX_VALUE, Integer.MIN_VALUE};

    private static final class Connection extends HTTPConnectionImpl {
        private final int code;

        Connection(int code) throws Exception {
            super(new URL("http://a.invalid/"));
            this.code = code;
        }

        @Override
        public int getResponseCode() {
            return code;
        }

        boolean allowed(int value) {
            return isResponseCodeAllowed(value);
        }
    }

    private static final class Builder extends Browser {
        static int[] build(int[] existing, int[] add) {
            return buildAllowedResponseCodes(existing, add);
        }
    }

    private static Object outcome(java.util.concurrent.Callable<Object> body) {
        try {
            return body.call();
        } catch (Throwable e) {
            return "error:" + e.getClass().getSimpleName() + ":" + e.getMessage();
        }
    }

    private static List<Integer> list(int[] values) {
        if (values == null) return null;
        List<Integer> result = new ArrayList<>();
        for (int v : values) result.add(v);
        return result;
    }

    private static void record(int code, int[] existing, int[] add) throws Exception {
        Object ok = outcome(() -> { var c = new Connection(code); c.setAllowedResponseCodes(existing); return c.isOK(); });
        Object allowed = outcome(() -> { var c = new Connection(code); c.setAllowedResponseCodes(existing); return c.allowed(code); });
        Object built = outcome(() -> list(Builder.build(existing, add)));
        Object has = outcome(() -> { var b = new Browser(); b.setAllowedResponseCodes(existing); return b.hasAllowedResponseCode(code); });
        Object hasBuilt = outcome(() -> { var b = new Browser(); b.setAllowedResponseCodes(existing); b.addAllowedResponseCodes(add); return b.hasAllowedResponseCode(code); });
        output.println(RustAnythingJson.write(Arrays.asList(code, list(existing), list(add), ok, allowed, built, has, hasBuilt)));
    }

    private static int[] codes(Random rng) {
        int[] result = new int[rng.nextInt(10)];
        for (int i = 0; i < result.length; i++) result[i] = rng.nextInt(4) == 0 ? CODES[rng.nextInt(CODES.length)] : 100 + rng.nextInt(500);
        return result;
    }

    public static void main(String[] args) throws Exception {
        output = System.out;
        System.setOut(System.err);
        if (args.length == 0) {
            int[][] sets = {null, {}, {-1}, {404}, {404, 404}, {403, 404, 416}, {-1, 500}, {0}, {200}, {Integer.MIN_VALUE, Integer.MAX_VALUE}, {17, 33, 1, 49, 65}, {600, 1000, 99, 400, 599}};
            for (int code : CODES) for (int[] set : sets) record(code, set, new int[] {404, -1, 16});
            for (int[] set : sets) for (int[] add : sets) if (add != null) record(404, set, add);
            int[] many = new int[24];
            for (int i = 0; i < many.length; i++) many[i] = i * 32;
            record(64, many, new int[] {1, 2, 3, 96, 2000, -5});
            record(64, new int[] {16, 0, 32, 48, 64, 80, 96, 112, 128, 144, 160}, new int[] {1, 17});
            record(64, new int[] {65536, 1, 131072, 65537, -65536}, new int[0]);
        }
        var rng = new Random(args.length == 0 ? 61216 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            int code = rng.nextInt(3) == 0 ? CODES[rng.nextInt(CODES.length)] : 100 + rng.nextInt(500);
            record(code, rng.nextInt(12) == 0 ? null : codes(rng), codes(rng));
        }
    }
}
