import java.util.Random;

public final class RelativeCases {
    static final String[] LOCATIONS = {"next", "../next", "/foo", "//other.invalid/foo", "?q=1", "&more", "#frag", "a b", "../../x", "/a/../b", "./", ""};
    public static void main(String[] args) {
        if (args.length == 0) {
            for (String location : LOCATIONS) for (int code : new int[]{301,302,303,307,308}) RedirectCases.record(code,"POST",location);
        } else {
            var rng = new Random(Long.parseLong(args[0]));
            for (int i=0;i<256;i++) RedirectCases.record(rng.nextBoolean()?302:307,"POST",LOCATIONS[rng.nextInt(LOCATIONS.length)]+rng.nextInt(1000));
        }
    }
}
