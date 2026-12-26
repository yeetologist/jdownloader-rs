package jdhost;

import java.util.function.Predicate;
import jd.http.Browser;
import jd.plugins.Plugin;
import jd.plugins.PluginForHost;

public final class TapeHooks {
    public static volatile int port;
    public static volatile Predicate<String> allowedHost = h -> false;
    public static volatile HostFactory hostFactory;

    public interface HostFactory {
        PluginForHost create(String host) throws Exception;
    }

    public static final class Signal extends RuntimeException {
        public final String kind;
        public final String detail;

        public Signal(String kind, String detail) {
            super(kind + ": " + detail);
            this.kind = kind;
            this.detail = detail;
        }
    }

    public static Browser newBrowser(Plugin plugin) {
        TapeBrowser b = new TapeBrowser(plugin, port, allowedHost);
        b.setFollowRedirects(true);
        return b;
    }

    public static void recordWait(long ms) {
        HttpTape tape = HttpTape.current();
        if (tape != null) {
            tape.addWait(ms);
        }
    }
}
