import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Random;
import jd.nutils.encoding.HTMLEntities;
import rustanything.RustAnythingJson;

public final class EntitiesCases {
    private static final String[] FIXED = {
        "", " ", "plain", "  padded\t\n", "\uFEFF x", " \uFEFFx ", "\uFEFF\uFEFFx", "\u3000a\u00A0", "\u0085\u180E\u2028a\u205F",
        "&", "a&", "&#", "&#x", "& ", "&;", "&#;", "&#x;", "&#X41;", "&#65;", "&#x41;", "&#x41", "&#65", "&amp", "&amp;",
        "&AMP;", "&lt;&gt;&quot;&apos;", "&comma;&period;", "a & b", "a &amp b", "&nbsp;x&nbsp;", "&#160;x", "&#32;x&#32;",
        "&#65279;x", "x&#65279;", "&#xfeff;&#xfeff;x", "&#55357;&#56832;", "&#xd83d;", "&#56832;", "&#128512;", "&#x1F600;",
        "&#x10FFFF;", "&#x110000;", "&#1114112;", "&#9999999;", "&#-1;", "&#-65;", "&#+65;", "&#x-41;", "&#x+41;", "&#0;",
        "&#00065;", "&#000000065;", "&#x0000041;", "&#٦٥;", "&#x４１;", "&#１２;", "&#xＡ;", "&#xg;", "&#6a;", "&# 65;",
        "&#128512", "&#x1F600", "&#99999999999", "&#x", "&#-", "&#x41 &#x42;", "a&b&c;d", "&a&b;", "&verylongname;",
        "&123456789;", "&12345678;", "&#1234567;", "&#12345678;", "&#x123456;", "&#x1234567;", "&eacute;&Eacute;&EACUTE;",
        "&euro &euro;", "&;&;", "&&amp;", "&amp;amp;", "q?a=1&amp;b=2", "/p?x=1&y=2", "汉字&copy;😀&reg;", "😀&#x1F600;😀",
        "&#x1F600;&", "&#65;&", "&zwnj;", "&lrm;&rlm;", "&shy;", "&#13;&#10;x&#9;", "x&#x2000;", "&#x200B;x"
    };

    private static void record(String input) {
        Object out;
        String error = null;
        try {
            out = HTMLEntities.unhtmlentities(input);
        } catch (RuntimeException e) {
            out = null;
            error = e.getClass().getSimpleName();
        }
        System.out.println(RustAnythingJson.write(Arrays.asList(input, out, error)));
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            for (String input : FIXED) record(input);
            for (Object[] entry : HTMLEntities.getEntitiesTable()) {
                String name = (String) entry[0];
                record(name);
                record(" a" + name + "b ");
                record(name.substring(0, name.length() - 1));
                record(name.toUpperCase());
            }
            return;
        }
        var rng = new Random(Long.parseLong(args[0]));
        Object[][] table = HTMLEntities.getEntitiesTable();
        String[] bits = {"&", ";", "#", "x", "X", "-", "+", " ", "\t", "\uFEFF", "\u00A0", "a", "Z", "汉", "😀", "0", "9", "f",
            "٣", "４", "&amp;", "&#", "&#x", "\u3000"};
        for (int i = 0; i < 256; i++) {
            StringBuilder s = new StringBuilder();
            int n = rng.nextInt(12);
            for (int j = 0; j < n; j++) {
                switch (rng.nextInt(5)) {
                    case 0 -> s.append((String) table[rng.nextInt(table.length)][0]);
                    case 1 -> s.append("&#").append(rng.nextBoolean() ? Integer.toString(rng.nextInt(0x120000) - 10)
                        : "x" + Integer.toHexString(rng.nextInt(0x120000))).append(rng.nextInt(4) == 0 ? "" : ";");
                    default -> s.append(bits[rng.nextInt(bits.length)]);
                }
            }
            record(s.toString());
        }
    }
}
