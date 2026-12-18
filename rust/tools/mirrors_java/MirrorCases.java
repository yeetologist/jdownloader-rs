import java.io.File;
import java.lang.reflect.Method;
import java.util.Arrays;
import jd.controlling.downloadcontroller.DownloadWatchDog;
import jd.plugins.DownloadLink;
import jd.plugins.DownloadLink.AvailableStatus;
import jd.plugins.FilePackage;
import jd.plugins.PluginForHost;
import jd.plugins.download.HashInfo;
import org.jdownloader.controlling.DownloadLinkAggregator;
import org.jdownloader.controlling.MirrorPackage;
import org.jdownloader.controlling.MirrorPackageSetup;
import org.jdownloader.plugins.FinalLinkState;
import org.jdownloader.plugins.MirrorLoading;
import org.jdownloader.plugins.controller.PluginClassLoader;
import org.jdownloader.plugins.controller.host.HostPluginController;
import org.jdownloader.settings.MirrorDetectionDecision;

public class MirrorCases {
    private static DownloadLink makeLink(
            PluginForHost plugin,
            FilePackage fp,
            String name,
            long verifiedSize,
            long unverifiedSize,
            HashInfo hash,
            AvailableStatus status) {
        DownloadLink link = new DownloadLink(plugin, name, "DirectHTTP", "http://127.0.0.1/" + name, true);
        if (verifiedSize >= 0) {
            link.setVerifiedFileSize(verifiedSize);
        } else if (unverifiedSize >= 0) {
            link.setDownloadSize(unverifiedSize);
        }
        if (hash != null) {
            link.setHashInfo(hash);
        }
        link.setAvailableStatus(status);
        if (fp != null) {
            fp.add(link);
        }
        return link;
    }

    private static void emit(String name, String value) {
        System.out.println("RESULT " + name + " " + value);
    }

    public static void main(String[] args) throws Exception {
        org.appwork.utils.Application.setApplication(".jd_home");
        File dir = new File(args[0]);
        PluginForHost plugin = HostPluginController.getInstance().get("DirectHTTP").newInstance(PluginClassLoader.getInstance().getChild());

        FilePackage fp = FilePackage.getInstance();
        fp.setName("pkg");
        fp.setDownloadDirectory(dir.getAbsolutePath());

        HashInfo shaA = HashInfo.parse("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", HashInfo.TYPE.SHA256);
        HashInfo shaB = HashInfo.parse("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", HashInfo.TYPE.SHA256);
        HashInfo md5A = HashInfo.parse("0123456789abcdef0123456789abcdef", HashInfo.TYPE.MD5);

        MirrorPackageSetup setup = () -> false;
        MirrorPackage mp = new MirrorPackage(new File(dir, "file.bin").getAbsolutePath(), setup);
        DownloadLink l1 = makeLink(plugin, fp, "file.bin", 1024, -1, shaA, AvailableStatus.TRUE);
        DownloadLink l2 = makeLink(plugin, fp, "file.bin", 1024, -1, shaA, AvailableStatus.FALSE);
        DownloadLink lDiffSize = makeLink(plugin, fp, "file.bin", 2048, -1, shaA, AvailableStatus.TRUE);
        DownloadLink lDiffHash = makeLink(plugin, fp, "file.bin", 1024, -1, shaB, AvailableStatus.TRUE);

        emit("mirror_package_add_first", String.valueOf(mp.add(l1)));
        emit("mirror_package_add_same", String.valueOf(mp.add(l2)));
        String sizeSplit = mp.add(lDiffSize);
        emit("mirror_package_split_size", String.valueOf(sizeSplit != null && sizeSplit.endsWith("/2048")));
        String hashSplit = mp.add(lDiffHash);
        emit("mirror_package_split_hash", String.valueOf(hashSplit != null && hashSplit.endsWith("/" + shaB.getHash())));
        emit("mirror_package_state", "online=" + mp.isOnline() + ",offline=" + mp.isOffline() + ",total=" + mp.getTotalBytes() + ",finished=" + mp.isFinished());

        DownloadLinkAggregator agg = new DownloadLinkAggregator();
        agg.update(Arrays.asList(l1, l2, lDiffSize, lDiffHash));
        emit("aggregator_mirror_groups", "total=" + agg.getTotalCount() + ",bytes=" + agg.getTotalBytes() + ",online=" + agg.getOnlineStatusOnlineCount());

        DownloadWatchDog wd = DownloadWatchDog.getInstance();
        Method isMirror = DownloadWatchDog.class.getDeclaredMethod(
                "isMirrorCandidate", DownloadLink.class, String.class, DownloadLink.class, MirrorDetectionDecision.class);
        isMirror.setAccessible(true);

        DownloadLink sameNameSameSizeNoHashA = makeLink(plugin, fp, "same.bin", 1000, -1, null, AvailableStatus.TRUE);
        DownloadLink sameNameSameSizeNoHashB = makeLink(plugin, fp, "same.bin", 1000, -1, null, AvailableStatus.TRUE);
        DownloadLink sameNameUnverifiedSize = makeLink(plugin, fp, "same.bin", -1, 1000, null, AvailableStatus.TRUE);
        DownloadLink sameNameDiffCase = makeLink(plugin, fp, "SAME.BIN", 1000, -1, null, AvailableStatus.TRUE);
        DownloadLink sameNameUnknownSize = makeLink(plugin, fp, "same.bin", -1, -1, null, AvailableStatus.TRUE);
        DownloadLink sameNameDiffSize = makeLink(plugin, fp, "same.bin", 2000, -1, null, AvailableStatus.TRUE);
        DownloadLink diffNameSameHash = makeLink(plugin, fp, "other.bin", 1024, -1, shaA, AvailableStatus.TRUE);
        DownloadLink diffNameSameMd5 = makeLink(plugin, fp, "other.bin", 1024, -1, md5A, AvailableStatus.TRUE);

        for (MirrorDetectionDecision d : MirrorDetectionDecision.values()) {
            emit("wd_same_name_size_nohash_" + d.name(), String.valueOf(isMirror.invoke(wd, sameNameSameSizeNoHashA, null, sameNameSameSizeNoHashB, d)));
            emit("wd_same_name_unverifiedsize_" + d.name(), String.valueOf(isMirror.invoke(wd, sameNameSameSizeNoHashA, null, sameNameUnverifiedSize, d)));
            emit("wd_same_name_diffcase_" + d.name(), String.valueOf(isMirror.invoke(wd, sameNameSameSizeNoHashA, null, sameNameDiffCase, d)));
            emit("wd_same_name_unknownsize_" + d.name(), String.valueOf(isMirror.invoke(wd, sameNameSameSizeNoHashA, null, sameNameUnknownSize, d)));
            emit("wd_same_name_diffsize_" + d.name(), String.valueOf(isMirror.invoke(wd, sameNameSameSizeNoHashA, null, sameNameDiffSize, d)));
            emit("wd_same_name_diffhash_" + d.name(), String.valueOf(isMirror.invoke(wd, l1, null, lDiffHash, d)));
            emit("wd_diff_name_samehash_" + d.name(), String.valueOf(isMirror.invoke(wd, l1, null, diffNameSameHash, d)));
            emit("wd_diff_name_diffhashtype_" + d.name(), String.valueOf(isMirror.invoke(wd, l1, null, diffNameSameMd5, d)));
        }

        DownloadLink winner = makeLink(plugin, fp, "win.bin", 512, -1, shaA, AvailableStatus.TRUE);
        DownloadLink sibling = makeLink(plugin, fp, "win.bin", 512, -1, shaA, AvailableStatus.TRUE);
        MirrorLoading ml = new MirrorLoading(winner);
        winner.setFinalLinkState(FinalLinkState.FAILED);
        ml.finalize(sibling);
        emit("mirror_loading_after_failed", String.valueOf(sibling.getFinalLinkState()));

        winner.setFinalLinkState(FinalLinkState.FINISHED_SHA256);
        winner.setFinishedDate(123456789L);
        winner.setDownloadCurrent(512);
        ml.finalize(sibling);
        emit("mirror_loading_after_finished",
                sibling.getFinalLinkState() + ",date=" + sibling.getFinishedDate() + ",loaded=" + sibling.getView().getBytesLoaded());
        emit("final_link_state_finished_mirror",
                "finished=" + FinalLinkState.CheckFinished(FinalLinkState.FINISHED_MIRROR)
                        + ",failed=" + FinalLinkState.CheckFailed(FinalLinkState.FINISHED_MIRROR));
        System.exit(0);
    }
}
