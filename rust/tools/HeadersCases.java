import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.http.RequestHeader;
import org.appwork.utils.net.HTTPHeader;
import rustanything.RustAnythingJson;

public final class HeadersCases {
    private static final String[] KEYS = {
        "Accept", "accept", "ACCEPT", "User-Agent", "user-agent", "X-Test", "x-test", "X-Tëst", "X-TËST",
        "Kelvin", "\u212Aelvin", "kelvin", "\u0130d", "id", "ID", "\u0131d", "\u00df", "SS", "\ud801\udc00", "\ud801\udc28",
        "", " Accept", "Accept ", "X-Ab", "X-Synthetic", "Accept-Language", "Referer", "Host", "\u01c5", "\u01c4", "\u01c6"
    };
    private static final String[] VALUES = {
        "", "text/html", "a b", "1", "é", "synthetic.invalid", "http://host.invalid/p?q=1", " padded ", "汉字", "😀", "x;y=z"
    };
    private static final String[][][] SAMPLES = {
        {{"put", "Accept", "a"}, {"put", "accept", "b"}, {"get", "ACCEPT", ""}, {"contains", "AcCePt", ""}},
        {{"put", "A", "1"}, {"put", "B", "2"}, {"put", "C", "3"}, {"put", "b", "x"}, {"remove", "A", ""}, {"get", "B", ""}},
        {{"put", "Kelvin", "1"}, {"get", "\u212Aelvin", ""}, {"put", "\u212Aelvin", "2"}, {"remove", "kelvin", ""}},
        {{"put", "\u0130d", "1"}, {"get", "id", ""}, {"get", "ID", ""}, {"get", "\u0131d", ""}, {"put", "\u0131d", "2"}},
        {{"put", "\u00df", "1"}, {"get", "SS", ""}, {"get", "\u1e9e", ""}, {"put", "\ud801\udc00", "2"}, {"get", "\ud801\udc28", ""}},
        {{"put", "\u01c5", "1"}, {"get", "\u01c4", ""}, {"get", "\u01c6", ""}, {"contains", "\u01c4", ""}},
        {{"put", "X", "1"}, {"clone", "", ""}, {"put", "Y", "2"}, {"clear", "", ""}, {"get", "X", ""}, {"remove", "X", ""}},
        {{"get", "missing", ""}, {"remove", "missing", ""}, {"put", "", "e"}, {"get", "", ""}, {"put", " ", "s"}, {"get", "", ""}},
        {{"put", "Host", "host.invalid"}, {"put", "Referer", "http://a.invalid/"}, {"put", "HOST", "b.invalid"}, {"clone", "", ""}, {"remove", "host", ""}}
    };

    private static List<Object> snapshot(RequestHeader headers) {
        var out = new ArrayList<Object>();
        for (HTTPHeader header : headers) out.add(Arrays.asList(header.getKey(), header.getValue()));
        return out;
    }

    private static Object pair(HTTPHeader header) {
        return header == null ? null : Arrays.asList(header.getKey(), header.getValue());
    }

    private static void record(String[][] ops) {
        var headers = new RequestHeader();
        var results = new ArrayList<Object>();
        for (String[] op : ops) {
            Object result = null;
            switch (op[0]) {
                case "put": headers.put(op[1], op[2]); break;
                case "get": result = headers.getValue(op[1]); break;
                case "contains": result = headers.contains(op[1]); break;
                case "remove": result = pair(headers.remove(op[1])); break;
                case "clear": headers.clear(); break;
                case "clone": {
                    var copy = headers.clone();
                    copy.put("X-Clone", "1");
                    if (copy.size() > 1) copy.remove(copy.iterator().next().getKey());
                    result = snapshot(copy);
                    break;
                }
                default: throw new IllegalArgumentException(op[0]);
            }
            results.add(Arrays.asList(result, headers.size(), snapshot(headers)));
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(Arrays.asList((Object[]) ops), results)));
    }

    public static void main(String[] args) {
        if (args.length == 0) for (String[][] sample : SAMPLES) record(sample);
        var rng = new Random(args.length == 0 ? 40213 : Long.parseLong(args[0]));
        String[] names = {"put", "put", "put", "get", "get", "contains", "remove", "remove", "clone", "clear"};
        for (int i = 0; i < 256; i++) {
            var ops = new String[1 + rng.nextInt(12)][];
            for (int j = 0; j < ops.length; j++) {
                String name = names[rng.nextInt(rng.nextInt(20) == 0 ? names.length : names.length - 1)];
                String key = KEYS[rng.nextInt(KEYS.length)];
                String value = name.equals("put") ? VALUES[rng.nextInt(VALUES.length)] : "";
                ops[j] = new String[] {name, name.equals("clone") || name.equals("clear") ? "" : key, value};
            }
            record(ops);
        }
    }
}
