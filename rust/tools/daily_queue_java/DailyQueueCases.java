import java.lang.reflect.*;
import java.util.*;
import jd.controlling.downloadcontroller.*;
import jd.controlling.downloadcontroller.DownloadSession.STOPMARK;
import jd.plugins.*;
import org.appwork.storage.config.JsonConfig;
import org.jdownloader.controlling.Priority;
import org.jdownloader.plugins.FinalLinkState;
import org.jdownloader.plugins.SkipReason;
import org.jdownloader.settings.GeneralSettings;

public class DailyQueueCases {
  public static void main(String[] args) throws Exception {
    org.appwork.utils.Application.setApplication(".jd_home");
    recordPriorities();
    recordSettings();
    recordStopMarks();
    System.exit(0);
  }

  private static void recordPriorities() throws Exception {
    StringBuilder vals = new StringBuilder();
    for (Priority p : Priority.values()) {
      if (vals.length() > 0) vals.append(",");
      vals.append(p.name()).append("=").append(p.getId());
    }
    System.out.println("RESULT priority_values " + vals);

    StringBuilder clamp = new StringBuilder();
    for (int i = -5; i <= 5; i++) {
      if (clamp.length() > 0) clamp.append(",");
      clamp.append(i).append("->").append(Priority.getPriority(i).getId());
    }
    System.out.println("RESULT priority_clamp " + clamp);

    FilePackage pkgHigh = FilePackage.getInstance();
    pkgHigh.setName("pkgHigh");
    pkgHigh.setPriorityEnum(Priority.HIGH);

    FilePackage pkgLow = FilePackage.getInstance();
    pkgLow.setName("pkgLow");
    pkgLow.setPriorityEnum(Priority.LOW);

    DownloadLink a = new DownloadLink(null, "a", "example.test", "http://example.test/a", true);
    a.setPriorityEnum(Priority.DEFAULT);
    pkgHigh.add(a);

    DownloadLink b = new DownloadLink(null, "b", "example.test", "http://example.test/b", true);
    b.setPriorityEnum(Priority.LOWEST);
    pkgHigh.add(b);

    DownloadLink c = new DownloadLink(null, "c", "example.test", "http://example.test/c", true);
    c.setPriorityEnum(Priority.HIGHEST);
    pkgLow.add(c);

    DownloadLink d = new DownloadLink(null, "d", "example.test", "http://example.test/d", true);
    d.setPriorityEnum(Priority.DEFAULT);
    pkgLow.add(d);

    DownloadLink e = new DownloadLink(null, "e", "example.test", "http://example.test/e", true);
    e.setPriorityEnum(Priority.HIGH);
    pkgLow.add(e);

    Method sort = DownloadWatchDog.class.getDeclaredMethod("sortActivationRequests", Iterable.class);
    sort.setAccessible(true);
    @SuppressWarnings("unchecked")
    List<DownloadLink> sorted = (List<DownloadLink>) sort.invoke(DownloadWatchDog.getInstance(), Arrays.asList(d, b, a, e, c));
    StringBuilder order = new StringBuilder();
    for (DownloadLink l : sorted) {
      if (order.length() > 0) order.append(",");
      order.append(l.getName());
    }
    System.out.println("RESULT priority_sort " + order);
  }

  private static void recordSettings() {
    GeneralSettings cfg = JsonConfig.create(GeneralSettings.class);
    System.out.println("RESULT settings_defaults pause_speed=" + cfg.getPauseSpeed()
        + " max_downloads=" + cfg.getMaxSimultaneDownloads()
        + " max_forced=" + cfg.getMaxForcedDownloads()
        + " max_per_host=" + cfg.getMaxSimultaneDownloadsPerHost()
        + " per_host_enabled=" + cfg.isMaxDownloadsPerHostEnabled()
        + " speed_limit_enabled=" + cfg.isDownloadSpeedLimitEnabled()
        + " speed_limit=" + cfg.getDownloadSpeedLimit());
  }

  private static void recordStopMarks() throws Exception {
    DownloadSession session = new DownloadSession();
    Method setStopMark = DownloadSession.class.getDeclaredMethod("setStopMark", Object.class);
    setStopMark.setAccessible(true);
    Method isReached = DownloadSession.class.getDeclaredMethod("isStopMarkReached");
    isReached.setAccessible(true);

    System.out.println("RESULT stopmark_none set=" + session.isStopMarkSet() + " reached=" + isReached.invoke(session));

    setStopMark.invoke(session, STOPMARK.HIDDEN);
    System.out.println("RESULT stopmark_hidden set=" + session.isStopMarkSet() + " reached=" + isReached.invoke(session));

    setStopMark.invoke(session, STOPMARK.NONE);
    setStopMark.invoke(session, STOPMARK.RANDOM);
    System.out.println("RESULT stopmark_random_idle mark=" + session.getStopMark() + " reached=" + isReached.invoke(session));

    session.toggleStopMark(STOPMARK.RANDOM);
    System.out.println("RESULT stopmark_toggle_random_off mark=" + session.getStopMark() + " set=" + session.isStopMarkSet());

    FilePackage pkg = FilePackage.getInstance();
    pkg.setName("stopPkg");
    DownloadLink l1 = new DownloadLink(null, "l1", "example.test", "http://example.test/1", true);
    DownloadLink l2 = new DownloadLink(null, "l2", "example.test", "http://example.test/2", true);
    pkg.add(l1);
    pkg.add(l2);
    DownloadController.getInstance().addAll(Collections.singletonList(pkg));
    DownloadController.getInstance().getQueue().addWait(new org.appwork.utils.event.queue.QueueAction<Void, RuntimeException>() {
      @Override protected Void run() { return null; }
    });

    setStopMark.invoke(session, l1);
    System.out.println("RESULT stopmark_link_active is_l1=" + session.isStopMark(l1)
        + " is_l2=" + session.isStopMark(l2)
        + " is_pkg=" + session.isStopMark(pkg)
        + " reached=" + isReached.invoke(session));

    l1.setEnabled(false);
    System.out.println("RESULT stopmark_link_disabled reached=" + isReached.invoke(session));
    l1.setEnabled(true);

    l1.setSkipReason(SkipReason.MANUAL);
    System.out.println("RESULT stopmark_link_skipped reached=" + isReached.invoke(session));
    l1.setSkipReason(null);

    l1.setFinalLinkState(FinalLinkState.FINISHED);
    System.out.println("RESULT stopmark_link_finished reached=" + isReached.invoke(session));
    l1.setFinalLinkState(null);

    DownloadLinkCandidateHistory h = session.buildHistory(l1);
    Method getHist = DownloadLinkCandidateHistory.class.getDeclaredMethod("getHistory");
    getHist.setAccessible(true);
    @SuppressWarnings("unchecked")
    Map<DownloadLinkCandidate, DownloadLinkCandidateResult> hMap = (Map<DownloadLinkCandidate, DownloadLinkCandidateResult>) getHist.invoke(h);
    DownloadLinkCandidate cand = new DownloadLinkCandidate(l1, false);
    DownloadLinkCandidateResult ipFresh = new DownloadLinkCandidateResult(DownloadLinkCandidateResult.RESULT.IP_BLOCKED, null, "example.test");
    hMap.put(cand, ipFresh);
    System.out.println("RESULT stopmark_link_ip_blocked_fresh reached=" + isReached.invoke(session));

    Field tsField = DownloadLinkCandidateResult.class.getDeclaredField("timeStamp");
    tsField.setAccessible(true);
    tsField.setLong(ipFresh, System.currentTimeMillis() - 65_000L);
    System.out.println("RESULT stopmark_link_ip_blocked_stale reached=" + isReached.invoke(session));

    DownloadLinkCandidateResult finished = new DownloadLinkCandidateResult(DownloadLinkCandidateResult.RESULT.FINISHED, null, "example.test");
    hMap.put(cand, finished);
    System.out.println("RESULT stopmark_link_history_finished reached=" + isReached.invoke(session));
    Method remHist = DownloadSession.class.getDeclaredMethod("removeHistory", DownloadLink.class);
    remHist.setAccessible(true);
    remHist.invoke(session, l1);

    setStopMark.invoke(session, pkg);
    System.out.println("RESULT stopmark_pkg_two_open is_pkg=" + session.isStopMark(pkg)
        + " is_l1=" + session.isStopMark(l1)
        + " reached=" + isReached.invoke(session));

    l1.setFinalLinkState(FinalLinkState.FINISHED);
    System.out.println("RESULT stopmark_pkg_one_done reached=" + isReached.invoke(session));
    l2.setSkipReason(SkipReason.MANUAL);
    System.out.println("RESULT stopmark_pkg_all_done reached=" + isReached.invoke(session));

    l1.setFinalLinkState(null);
    l2.setSkipReason(null);
    Constructor<DownloadSession> restartCtor = DownloadSession.class.getDeclaredConstructor(DownloadSession.class);
    restartCtor.setAccessible(true);
    DownloadSession carried = restartCtor.newInstance(session);
    System.out.println("RESULT stopmark_restart_unreached carried=" + (carried.getStopMark() == pkg));

    l1.setFinalLinkState(FinalLinkState.FINISHED);
    l2.setFinalLinkState(FinalLinkState.FINISHED);
    DownloadSession cleared = restartCtor.newInstance(session);
    System.out.println("RESULT stopmark_restart_reached mark=" + cleared.getStopMark());
  }
}
