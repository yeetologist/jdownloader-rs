import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.Browser;
import jd.http.Request;
import jd.http.RequestHeader;
import jd.http.requests.GetRequest;
import org.appwork.utils.net.HTTPHeader;
import rustanything.RustAnythingJson;

public final class InheritCases {
    private static final String[] KEYS = {
        "Accept", "accept", "ACCEPT", "User-Agent", "user-agent", "X-Test", "x-test", "X-Tëst", "X-TËST",
        "Kelvin", "\u212Aelvin", "kelvin", "\u0130d", "id", "\u0131d", "\u00df", "SS", "\u01c5", "\u01c4",
        "", " Accept", "Accept-Language", "Referer", "Host", "X-Synthetic", "X-Requested-With"
    };
    private static final String[] VALUES = {
        "", "text/html", "a b", "1", "é", "synthetic.invalid", "http://host.invalid/p?q=1", " padded ", "汉字", "😀"
    };
    private static final Object[][] SAMPLES = {
        {new String[][] {{"Accept", "a"}, {"X-A", "1"}}, new String[][] {{"accept", "b"}, {"X-B", "2"}}, false},
        {new String[][] {{"Accept", "a"}, {"X-A", "1"}}, new String[][] {{"accept", "b"}, {"X-B", "2"}}, true},
        {new String[][] {{"Accept", "a"}}, null, false},
        {new String[][] {{"Accept", "a"}}, null, true},
        {new String[][] {{"Accept", "a"}}, new String[][] {}, true},
        {new String[][] {{"Accept", "a"}}, new String[][] {}, false},
        {new String[][] {}, new String[][] {{"B", "1"}, {"A", "2"}, {"b", "3"}}, false},
        {new String[][] {{"C", "0"}, {"B", "0"}, {"A", "0"}}, new String[][] {{"a", "1"}, {"D", "2"}, {"c", "3"}}, false},
        {new String[][] {{"Kelvin", "1"}, {"\u0130d", "2"}}, new String[][] {{"\u212Aelvin", "3"}, {"id", "4"}}, false},
        {new String[][] {{"\u00df", "1"}, {"\u01c4", "2"}}, new String[][] {{"SS", "3"}, {"\u01c6", "4"}}, false},
        {new String[][] {{"", "e"}}, new String[][] {{"", "f"}, {" ", "g"}}, false}
    };

    private static final class Probe extends Browser {
        void merge(Request request) {
            this.mergeHeaders(request);
        }
    }

    private static RequestHeader build(String[][] pairs) {
        var headers = new RequestHeader();
        for (String[] pair : pairs) headers.put(pair[0], pair[1]);
        return headers;
    }

    private static List<Object> snapshot(RequestHeader headers) {
        var out = new ArrayList<Object>();
        for (HTTPHeader header : headers) out.add(Arrays.asList(header.getKey(), header.getValue()));
        return out;
    }

    private static List<Object> pairs(String[][] pairs) {
        if (pairs == null) return null;
        var out = new ArrayList<Object>();
        for (String[] pair : pairs) out.add(Arrays.asList(pair[0], pair[1]));
        return out;
    }

    private static void record(String[][] request, String[][] browser, boolean dominant) {
        Object result;
        try {
            var probe = new Probe();
            if (browser == null) {
                probe.setHeaders(null);
            } else {
                var headers = build(browser);
                headers.setDominant(dominant);
                probe.setHeaders(headers);
            }
            Request next = new GetRequest("http://host.invalid/");
            next.setHeaders(build(request));
            probe.merge(next);
            result = Arrays.asList("ok", snapshot(next.getHeaders()));
        } catch (Exception e) {
            result = Arrays.asList("error", e.getClass().getName());
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(pairs(request), pairs(browser), dominant, result)));
    }

    private static String[][] random(Random rng) {
        var out = new String[rng.nextInt(6)][];
        for (int i = 0; i < out.length; i++) {
            out[i] = new String[] {KEYS[rng.nextInt(KEYS.length)], VALUES[rng.nextInt(VALUES.length)]};
        }
        return out;
    }

    public static void main(String[] args) {
        if (args.length == 0) for (Object[] s : SAMPLES) record((String[][]) s[0], (String[][]) s[1], (Boolean) s[2]);
        var rng = new Random(args.length == 0 ? 51207 : Long.parseLong(args[0]));
        for (int i = 0; i < 256; i++) {
            String[][] request = random(rng);
            String[][] browser = rng.nextInt(8) == 0 ? null : random(rng);
            record(request, browser, rng.nextBoolean());
        }
    }
}
