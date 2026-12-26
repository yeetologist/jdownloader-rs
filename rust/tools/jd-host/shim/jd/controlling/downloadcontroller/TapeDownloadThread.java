package jd.controlling.downloadcontroller;

import jd.plugins.DownloadLink;
import jd.plugins.PluginForHost;
import org.jdownloader.plugins.controller.PluginClassLoader;

public final class TapeDownloadThread extends SingleDownloadController {
    private final Runnable task;
    private final PluginClassLoader.PluginClassLoaderChild loader;
    private volatile Throwable failure;

    private TapeDownloadThread(
        DownloadLink link,
        PluginForHost plugin,
        PluginClassLoader.PluginClassLoaderChild loader,
        Runnable task
    ) {
        super(
            new DownloadLinkCandidate(
                link,
                false,
                new AccountCache.CachedAccount(plugin.getHost(), null, plugin),
                null,
                false
            ),
            DownloadWatchDog.getInstance()
        );
        this.task = task;
        this.loader = loader;
    }

    @Override
    public void run() {
        PluginClassLoader.setThreadPluginClassLoaderChild(loader, loader);
        try {
            task.run();
        } catch (Throwable t) {
            this.failure = t;
        }
    }

    public static void runInDownloadEnv(
        DownloadLink link,
        PluginForHost plugin,
        PluginClassLoader.PluginClassLoaderChild loader,
        Runnable task
    ) throws Exception {
        TapeDownloadThread t = new TapeDownloadThread(link, plugin, loader, task);
        t.start();
        t.join();
        if (t.failure != null) {
            if (t.failure instanceof Exception) {
                throw (Exception) t.failure;
            }
            if (t.failure instanceof Error) {
                throw (Error) t.failure;
            }
            throw new RuntimeException(t.failure);
        }
    }
}
