import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;
import jd.controlling.linkcrawler.CrawledLink;
import jd.controlling.linkcrawler.PackageInfo;
import jd.plugins.DownloadLink;
import org.jdownloader.controlling.Priority;
import org.jdownloader.controlling.filter.CompiledRegexFilter;
import org.jdownloader.controlling.filter.FilesizeFilter;
import org.jdownloader.controlling.filter.FiletypeFilter;
import org.jdownloader.controlling.filter.LinkFilterController;
import org.jdownloader.controlling.filter.LinkgrabberFilterRule;
import org.jdownloader.controlling.filter.RegexFilter;
import org.jdownloader.controlling.filter.RuleWrapper;
import org.jdownloader.controlling.packagizer.PackagizerController;
import org.jdownloader.controlling.packagizer.PackagizerRule;
import org.jdownloader.myjdownloader.client.json.AvailableLinkState;

public class DailyCollectionCases {
    private static String esc(String s) {
        if (s == null) {
            return "null";
        }
        StringBuilder sb = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '\\') {
                sb.append("\\\\");
            } else if (c == '"') {
                sb.append("\\\"");
            } else if (c == '\n') {
                sb.append("\\n");
            } else if (c == '\r') {
                sb.append("\\r");
            } else {
                sb.append(c);
            }
        }
        sb.append("\"");
        return sb.toString();
    }

    private static void emit(String json) {
        System.out.println("CASE " + json);
    }

    private static CrawledLink makeLink(
            String url,
            String host,
            String name,
            long size,
            AvailableLinkState state,
            String initialPkg,
            String initialFolder,
            String comment) {
        DownloadLink dl = new DownloadLink(null, name, host, url, true);
        if (size >= 0) {
            dl.setVerifiedFileSize(size);
        }
        if (state == AvailableLinkState.ONLINE) {
            dl.setAvailableStatus(DownloadLink.AvailableStatus.TRUE);
        } else if (state == AvailableLinkState.OFFLINE) {
            dl.setAvailableStatus(DownloadLink.AvailableStatus.FALSE);
        } else {
            dl.setAvailableStatus(DownloadLink.AvailableStatus.UNCHECKED);
        }
        if (comment != null) {
            dl.setComment(comment);
        }
        CrawledLink cl = new CrawledLink(dl);
        cl.setName(name);
        if (initialPkg != null || initialFolder != null) {
            PackageInfo pi = new PackageInfo();
            if (initialPkg != null) {
                pi.setName(initialPkg);
            }
            if (initialFolder != null) {
                pi.setDestinationFolder(initialFolder);
            }
            cl.setDesiredPackageInfo(pi);
        }
        return cl;
    }

    private static void testPatterns() {
        Object[][] cases = {
            {"*.mp4", false, RegexFilter.MatchType.CONTAINS, "clip.MP4"},
            {"*.mp4", false, RegexFilter.MatchType.CONTAINS, "clip.mkv"},
            {"file?.zip", false, RegexFilter.MatchType.EQUALS, "file1.zip"},
            {"file?.zip", false, RegexFilter.MatchType.EQUALS, "file12.zip"},
            {"sample*", false, RegexFilter.MatchType.CONTAINS, "Sample_01.mkv"},
            {"^ep(\\d+)\\.mkv$", true, RegexFilter.MatchType.CONTAINS, "EP04.mkv"},
            {"promo", false, RegexFilter.MatchType.CONTAINS_NOT, "video_promo.mp4"},
            {"promo", false, RegexFilter.MatchType.CONTAINS_NOT, "video_main.mp4"},
            {"exact.bin", false, RegexFilter.MatchType.EQUALS, "EXACT.BIN"},
            {"exact.bin", false, RegexFilter.MatchType.EQUALS_NOT, "other.bin"}
        };
        for (int i = 0; i < cases.length; i++) {
            String pat = (String) cases[i][0];
            boolean useRegex = (Boolean) cases[i][1];
            RegexFilter.MatchType mt = (RegexFilter.MatchType) cases[i][2];
            String input = (String) cases[i][3];
            RegexFilter rf = new RegexFilter(true, mt, pat, useRegex);
            CompiledRegexFilter crf = new CompiledRegexFilter(rf);
            boolean matched = crf.matches(input);
            emit("{\"kind\":\"pattern\",\"id\":" + i
                + ",\"pattern\":" + esc(pat)
                + ",\"use_regex\":" + useRegex
                + ",\"match_type\":" + esc(mt.name())
                + ",\"input\":" + esc(input)
                + ",\"matched\":" + matched + "}");
        }
    }

    private static void testPackagizerOrderAndSubstitutions() {
        PackagizerController pc = PackagizerController.createEmptyTestInstance();
        List<PackagizerRule> rules = new ArrayList<>();

        PackagizerRule r1 = new PackagizerRule();
        r1.setId("r1");
        r1.setName("Archive package");
        r1.setEnabled(true);
        r1.setFilenameFilter(new RegexFilter(true, RegexFilter.MatchType.CONTAINS, "(.*)\\.zip$", true));
        r1.setPackageName("Archives-<jd:orgfilename:1>");
        r1.setDownloadDestination("/downloads/<jd:packagename>");
        r1.setPriority(Priority.HIGH);
        r1.setAutoExtractionEnabled(Boolean.TRUE);
        r1.setComment("matched-r1");
        rules.add(r1);

        PackagizerRule r2 = new PackagizerRule();
        r2.setId("r2");
        r2.setName("Override package and append comment");
        r2.setEnabled(true);
        r2.setFilenameFilter(new RegexFilter(true, RegexFilter.MatchType.CONTAINS, "special", false));
        r2.setPackageName("Special-<jd:orgpackagename>");
        r2.setComment("<jd:append>+r2");
        r2.setFilename("<jd:orgfilenamewithoutext>_clean.<jd:orgfiletype>");
        r2.setPriority(Priority.HIGHEST);
        rules.add(r2);

        PackagizerRule r3 = new PackagizerRule();
        r3.setId("r3");
        r3.setName("Stop rule");
        r3.setEnabled(true);
        r3.setFilenameFilter(new RegexFilter(true, RegexFilter.MatchType.CONTAINS, "stopme", false));
        r3.setPackageName("Stopped");
        r3.setStopAfterThisRule(true);
        rules.add(r3);

        PackagizerRule r4 = new PackagizerRule();
        r4.setId("r4");
        r4.setName("After stop rule");
        r4.setEnabled(true);
        r4.setFilenameFilter(new RegexFilter(true, RegexFilter.MatchType.CONTAINS, "stopme", false));
        r4.setPackageName("ShouldNotApply");
        rules.add(r4);

        pc.setList(rules);

        CrawledLink c1 = makeLink(
            "https://files.example.test/special_pack.zip",
            "files.example.test",
            "special_pack.zip",
            4096,
            AvailableLinkState.ONLINE,
            "InitialPkg",
            null,
            null);
        pc.runByFile(c1);
        emit("{\"kind\":\"packagizer\",\"case\":\"multi_rule_override\""
            + ",\"filename\":" + esc(c1.getName())
            + ",\"package\":" + esc(c1.getDesiredPackageInfo() != null ? c1.getDesiredPackageInfo().getName() : null)
            + ",\"folder\":" + esc(c1.getDesiredPackageInfo() != null ? c1.getDesiredPackageInfo().getDestinationFolder() : null)
            + ",\"priority\":" + esc(c1.getPriority().name())
            + ",\"comment\":" + esc(c1.getComment())
            + ",\"auto_extract\":" + esc(c1.getArchiveInfo().getAutoExtract().name())
            + "}");

        CrawledLink c2 = makeLink(
            "https://files.example.test/stopme.bin",
            "files.example.test",
            "stopme.bin",
            512,
            AvailableLinkState.ONLINE,
            null,
            null,
            null);
        pc.runByFile(c2);
        emit("{\"kind\":\"packagizer\",\"case\":\"stop_after_rule\""
            + ",\"filename\":" + esc(c2.getName())
            + ",\"package\":" + esc(c2.getDesiredPackageInfo() != null ? c2.getDesiredPackageInfo().getName() : null)
            + ",\"priority\":" + esc(c2.getPriority().name())
            + "}");
    }

    private static void testDenyFiltersAndRestore() {
        LinkFilterController lfc = LinkFilterController.createEmptyTestInstance();
        List<LinkgrabberFilterRule> rules = new ArrayList<>();

        LinkgrabberFilterRule f1 = new LinkgrabberFilterRule();
        f1.setId("deny-small");
        f1.setName("Deny small files");
        f1.setEnabled(true);
        f1.setAccept(false);
        f1.setFilesizeFilter(new FilesizeFilter(0, 1024, true, FilesizeFilter.SizeMatchType.BETWEEN));
        rules.add(f1);

        LinkgrabberFilterRule f2 = new LinkgrabberFilterRule();
        f2.setId("deny-thumb");
        f2.setName("Deny thumbnails");
        f2.setEnabled(true);
        f2.setAccept(false);
        f2.setFilenameFilter(new RegexFilter(true, RegexFilter.MatchType.CONTAINS, "*thumb*", false));
        rules.add(f2);

        lfc.addAll(rules);

        CrawledLink unknownSize = makeLink(
            "https://files.example.test/unknown.bin",
            "files.example.test",
            "unknown.bin",
            -1,
            AvailableLinkState.UNKNOWN,
            null,
            null,
            null);
        boolean dropUnknownBefore = lfc.dropByUrl(unknownSize);
        boolean dropUnknownAfter = lfc.dropByFileProperties(unknownSize);
        emit("{\"kind\":\"filter\",\"case\":\"unknown_size\""
            + ",\"drop_by_url\":" + dropUnknownBefore
            + ",\"drop_by_file\":" + dropUnknownAfter + "}");

        CrawledLink small = makeLink(
            "https://files.example.test/tiny.bin",
            "files.example.test",
            "tiny.bin",
            512,
            AvailableLinkState.ONLINE,
            null,
            null,
            null);
        boolean dropSmall = lfc.dropByFileProperties(small);
        String matchedId = small.getMatchingFilter() != null ? small.getMatchingFilter().getId() : null;
        boolean dropAfterRestore = lfc.dropByFileProperties(small);
        emit("{\"kind\":\"filter\",\"case\":\"small_and_restore\""
            + ",\"dropped\":" + dropSmall
            + ",\"matched_id\":" + esc(matchedId)
            + ",\"dropped_after_restore\":" + dropAfterRestore + "}");

        CrawledLink thumb = makeLink(
            "https://files.example.test/preview_thumb.jpg",
            "files.example.test",
            "preview_thumb.jpg",
            50000,
            AvailableLinkState.ONLINE,
            null,
            null,
            null);
        boolean dropThumb = lfc.dropByFileProperties(thumb);
        String thumbId = thumb.getMatchingFilter() != null ? thumb.getMatchingFilter().getId() : null;
        emit("{\"kind\":\"filter\",\"case\":\"thumb_filename\""
            + ",\"dropped\":" + dropThumb
            + ",\"matched_id\":" + esc(thumbId) + "}");
    }

    public static void main(String[] args) {
        testPatterns();
        testPackagizerOrderAndSubstitutions();
        testDenyFiltersAndRestore();
    }
}
