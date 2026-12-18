import java.io.File;
import java.io.FileOutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

import jd.controlling.downloadcontroller.DownloadControllerStorable;
import jd.controlling.downloadcontroller.FilePackageStorable;
import jd.controlling.linkcollector.LinkCollectorStorable;
import jd.controlling.linkcollector.LinkOrigin;
import jd.controlling.linkcollector.LinkOriginDetails;
import jd.controlling.linkcrawler.CrawledLink;
import jd.controlling.linkcrawler.CrawledPackage;
import jd.plugins.CrawledLinkStorable;
import jd.plugins.CrawledPackageStorable;
import jd.plugins.DownloadLink;
import jd.plugins.DownloadLink.AvailableStatus;
import jd.plugins.DownloadLinkStorable;
import jd.plugins.FilePackage;
import jd.plugins.download.HashInfo;
import jd.plugins.download.HashInfo.TYPE;

import org.appwork.storage.JSonStorage;
import org.appwork.storage.SimpleMapper;
import org.jdownloader.controlling.Priority;
import org.jdownloader.controlling.UrlProtection;
import org.jdownloader.controlling.filter.LinkgrabberFilterRule;
import org.jdownloader.controlling.filter.RegexFilter;
import org.jdownloader.controlling.filter.RegexFilter.MatchType;
import org.jdownloader.controlling.packagizer.PackagizerRule;
import org.jdownloader.plugins.FinalLinkState;

public class LegacyImportCases {
    private static void writeZipEntry(ZipOutputStream zos, String name, String json) throws Exception {
        ZipEntry entry = new ZipEntry(name);
        entry.setTime(1700000000000L);
        zos.putNextEntry(entry);
        zos.write(json.getBytes(StandardCharsets.UTF_8));
        zos.closeEntry();
    }

    public static void main(String[] args) throws Exception {
        File outDir = new File(args[0]);
        File cfgDir = new File(outDir, "cfg");
        cfgDir.mkdirs();

        SimpleMapper mapper = new SimpleMapper();

        FilePackage pkg0 = FilePackage.getInstance();
        pkg0.getUniqueID().setID(1001L);
        pkg0.setName("Synthetic Release Bundle");
        pkg0.setDownloadDirectory("/synthetic/jd-root/downloads/releases");
        pkg0.setPriorityEnum(Priority.HIGH);
        pkg0.setComment("Synthetic package from Java");
        pkg0.setCreated(1700000001000L);
        pkg0.setModified(1700000002000L);

        DownloadLink link0 = new DownloadLink(null, "archive.tar.gz", "example.test", "https://example.test/files/archive.tar.gz", true);
        link0.getUniqueID().setID(2001L);
        link0.setVerifiedFileSize(1024L);
        link0.setAvailableStatus(AvailableStatus.TRUE);
        link0.setPriorityEnum(Priority.HIGHEST);
        link0.setFinalFileName("release-1.0.tar.gz");
        link0.setComment("Verified direct artifact");
        link0.setCreated(1700000003000L);
        link0.setHashInfo(new HashInfo("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", TYPE.SHA256, true, false));

        DownloadLink link1 = new DownloadLink(null, "finished.bin", "example.test", "https://example.test/files/finished.bin", true);
        link1.getUniqueID().setID(2002L);
        link1.setVerifiedFileSize(3L);
        link1.setDownloadCurrent(3L);
        link1.setAvailableStatus(AvailableStatus.TRUE);
        link1.setFinalLinkState(FinalLinkState.FINISHED_SHA256);
        link1.setCreated(1700000004000L);
        link1.setHashInfo(new HashInfo("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", TYPE.SHA256, true, false));

        DownloadLink link2 = new DownloadLink(null, "partial.bin", "example.test", "https://example.test/files/partial.bin", true);
        link2.getUniqueID().setID(2003L);
        link2.setVerifiedFileSize(4096L);
        link2.setDownloadCurrent(1024L);
        link2.setChunksProgress(new long[] { 1023L });
        link2.setAvailableStatus(AvailableStatus.TRUE);
        link2.setCreated(1700000005000L);

        DownloadLink link3 = new DownloadLink(null, "protected.bin", "example.test", "https://example.test/files/protected.bin", true);
        link3.getUniqueID().setID(2004L);
        link3.setUrlProtection(UrlProtection.PROTECTED_CONTAINER);
        link3.setCreated(1700000006000L);

        DownloadLink link4 = new DownloadLink(null, "creds.bin", "example.test", "https://alice:secret@example.test/files/creds.bin", true);
        link4.getUniqueID().setID(2005L);
        link4.setProperty("pass", "hunter2");
        link4.setCreated(1700000007000L);

        DownloadLink link5 = new DownloadLink(null, "signed.mp4", "bunkr.cr", "https://cdn.bunkr.cr/media/signed.mp4?n=abc&expires=1700000999&token=deadbeef", true);
        link5.getUniqueID().setID(2006L);
        link5.setCreated(1700000008000L);

        FilePackage pkg1 = FilePackage.getInstance();
        pkg1.getUniqueID().setID(1002L);
        pkg1.setName("Unsafe Traversal Package");
        pkg1.setDownloadDirectory("/synthetic/jd-root/../../etc/evil");
        pkg1.setCreated(1700000009000L);
        pkg1.setModified(1700000009000L);

        DownloadLink link6 = new DownloadLink(null, "escaped.txt", "example.test", "https://example.test/files/escaped.txt", true);
        link6.getUniqueID().setID(2007L);
        link6.setCreated(1700000010000L);

        DownloadControllerStorable dcs = new DownloadControllerStorable();
        dcs.setRootPath("/synthetic/jd-root");
        dcs.setTimeStamp(1700000011000L);

        File dlZip = new File(cfgDir, "downloadList1.zip");
        try (ZipOutputStream zos = new ZipOutputStream(new FileOutputStream(dlZip))) {
            writeZipEntry(zos, "extraInfo", mapper.objectToString(dcs));
            writeZipEntry(zos, "00", mapper.objectToString(new FilePackageStorable(pkg0, false)));
            writeZipEntry(zos, "00_00", mapper.objectToString(new DownloadLinkStorable(link0)));
            writeZipEntry(zos, "00_01", mapper.objectToString(new DownloadLinkStorable(link1)));
            writeZipEntry(zos, "00_02", mapper.objectToString(new DownloadLinkStorable(link2)));
            writeZipEntry(zos, "00_03", mapper.objectToString(new DownloadLinkStorable(link3)));
            writeZipEntry(zos, "00_04", mapper.objectToString(new DownloadLinkStorable(link4)));
            writeZipEntry(zos, "00_05", mapper.objectToString(new DownloadLinkStorable(link5)));
            writeZipEntry(zos, "01", mapper.objectToString(new FilePackageStorable(pkg1, false)));
            writeZipEntry(zos, "01_00", mapper.objectToString(new DownloadLinkStorable(link6)));
        }

        CrawledPackage cp0 = new CrawledPackage();
        cp0.getUniqueID().setID(3001L);
        cp0.setName("Synthetic Inbox Album");
        cp0.setDownloadFolder("/synthetic/jd-root/downloads/inbox");
        cp0.setPriorityEnum(Priority.HIGHER);
        cp0.setComment("Collected from Java LinkCollector");
        cp0.setCreated(1700000020000L);
        cp0.setModified(1700000021000L);

        DownloadLink clDl0 = new DownloadLink(null, "photo-01.jpg", "example.test", "https://example.test/album/photo-01.jpg", true);
        clDl0.getUniqueID().setID(4001L);
        clDl0.setVerifiedFileSize(2048L);
        clDl0.setAvailableStatus(AvailableStatus.TRUE);
        CrawledLink cl0 = new CrawledLink(clDl0);
        cl0.setName("photo-01.jpg");
        cl0.setEnabled(true);
        cl0.setCreated(1700000022000L);
        cl0.setSourceUrls(new String[] { "https://example.test/album" });
        cl0.setOrigin(LinkOriginDetails.getInstance(LinkOrigin.ADD_LINKS_DIALOG, null));

        DownloadLink clDl1 = new DownloadLink(null, "disabled.jpg", "example.test", "https://example.test/album/disabled.jpg", false);
        clDl1.getUniqueID().setID(4002L);
        CrawledLink cl1 = new CrawledLink(clDl1);
        cl1.setName("disabled.jpg");
        cl1.setEnabled(false);
        cl1.setCreated(1700000023000L);

        LinkCollectorStorable lcs = new LinkCollectorStorable();
        lcs.setRootPath("/synthetic/jd-root");
        lcs.setTimeStamp(1700000024000L);

        File lcZip = new File(cfgDir, "linkcollector1.zip");
        try (ZipOutputStream zos = new ZipOutputStream(new FileOutputStream(lcZip))) {
            writeZipEntry(zos, "extraInfo", mapper.objectToString(lcs));
            writeZipEntry(zos, "00", mapper.objectToString(new CrawledPackageStorable(cp0, false)));
            writeZipEntry(zos, "00_00", mapper.objectToString(new CrawledLinkStorable(cl0)));
            writeZipEntry(zos, "00_01", mapper.objectToString(new CrawledLinkStorable(cl1)));
        }

        ArrayList<PackagizerRule> pRules = new ArrayList<>();
        PackagizerRule pr0 = new PackagizerRule();
        pr0.setId("rule-docs-1");
        pr0.setName("Group PDF Docs");
        pr0.setEnabled(true);
        pr0.setCreated(1700000030000L);
        pr0.setFilenameFilter(new RegexFilter(true, MatchType.CONTAINS, ".pdf", false));
        pr0.setHosterURLFilter(new RegexFilter(true, MatchType.CONTAINS, "example.test", false));
        pr0.setPackageName("Documents");
        pr0.setDownloadDestination("/synthetic/jd-root/downloads/docs");
        pr0.setPriority(Priority.HIGH);
        pRules.add(pr0);

        PackagizerRule pr1 = new PackagizerRule();
        pr1.setId("rule-autostart-2");
        pr1.setName("AutoStart Unsafe Rule");
        pr1.setEnabled(true);
        pr1.setCreated(1700000031000L);
        pr1.setFilenameFilter(new RegexFilter(true, MatchType.CONTAINS, ".iso", false));
        pr1.setAutoStartEnabled(Boolean.TRUE);
        pr1.setAutoForcedStartEnabled(Boolean.TRUE);
        pRules.add(pr1);

        Files.writeString(
            new File(cfgDir, "org.jdownloader.controlling.packagizer.PackagizerSettings.rulelist.json").toPath(),
            JSonStorage.serializeToJson(pRules),
            StandardCharsets.UTF_8
        );

        ArrayList<LinkgrabberFilterRule> fRules = new ArrayList<>();
        LinkgrabberFilterRule fr0 = new LinkgrabberFilterRule();
        fr0.setId("filter-skip-tmp");
        fr0.setName("Skip Temp Files");
        fr0.setEnabled(true);
        fr0.setAccept(false);
        fr0.setCreated(1700000032000L);
        fr0.setFilenameFilter(new RegexFilter(true, MatchType.CONTAINS, ".tmp", false));
        fRules.add(fr0);

        LinkgrabberFilterRule fr1 = new LinkgrabberFilterRule();
        fr1.setId("filter-allow-release");
        fr1.setName("Allow Official Release");
        fr1.setEnabled(true);
        fr1.setAccept(true);
        fr1.setCreated(1700000033000L);
        fr1.setHosterURLFilter(new RegexFilter(true, MatchType.CONTAINS, "example.test", false));
        fRules.add(fr1);

        Files.writeString(
            new File(cfgDir, "org.jdownloader.controlling.filter.LinkFilterSettings.filterlist.json").toPath(),
            JSonStorage.serializeToJson(fRules),
            StandardCharsets.UTF_8
        );

        Map<String, Object> generalSettings = new LinkedHashMap<>();
        generalSettings.put("defaultdownloadfolder", "/synthetic/jd-root/downloads");
        generalSettings.put("maxsimultanedownloads", 4);
        generalSettings.put("maxsimultanedownloadsperhost", 2);
        generalSettings.put("maxdownloadsperhostenabled", true);
        generalSettings.put("maxchunksperfile", 4);
        generalSettings.put("downloadspeedlimit", 5242880);
        generalSettings.put("downloadspeedlimitenabled", true);
        generalSettings.put("hashcheckenabled", true);
        generalSettings.put("autostartdownloadoption", "ALWAYS");
        generalSettings.put("iffileexistsaction", "ASK_FOR_EACH_FILE");

        Files.writeString(
            new File(cfgDir, "org.jdownloader.settings.GeneralSettings.json").toPath(),
            JSonStorage.serializeToJson(generalSettings),
            StandardCharsets.UTF_8
        );

        Files.writeString(
            new File(cfgDir, "org.jdownloader.settings.AccountSettings.json").toPath(),
            "{\"accounts\":{\"example.test\":[{\"user\":\"synthetic\",\"pass\":\"excluded\"}]}}",
            StandardCharsets.UTF_8
        );
        Files.writeString(
            new File(cfgDir, "org.jdownloader.api.myjdownloader.MyJDownloaderSettings.json").toPath(),
            "{\"email\":\"synthetic@example.test\",\"password\":\"excluded\"}",
            StandardCharsets.UTF_8
        );
        Files.writeString(
            new File(cfgDir, "org.jdownloader.extensions.eventscripter.EventScripterExtension.scripts.json").toPath(),
            "[{\"name\":\"synthetic\",\"script\":\"alert(1)\",\"enabled\":true}]",
            StandardCharsets.UTF_8
        );

        System.out.println("LEGACY_IMPORT_RECORDED_OK " + cfgDir.getAbsolutePath());
    }
}
