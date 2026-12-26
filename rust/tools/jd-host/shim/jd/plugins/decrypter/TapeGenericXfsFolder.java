package jd.plugins.decrypter;

import jd.PluginWrapper;
import jd.http.Browser;
import jd.plugins.LinkStatus;
import jd.plugins.PluginException;
import jd.plugins.PluginForHost;
import jdhost.TapeHooks;

public final class TapeGenericXfsFolder extends GenericXFileShareProFolder {
    public TapeGenericXfsFolder(PluginWrapper wrapper) {
        super(wrapper);
    }

    public String envName() {
        return getPluginEnvironment().name();
    }

    @Override
    public Browser createNewBrowserInstance() {
        return TapeHooks.newBrowser(this);
    }

    @Override
    protected PluginForHost getNewPluginForHostInstance(String host) throws PluginException {
        try {
            if ("katfile.com".equalsIgnoreCase(host) && TapeHooks.hostFactory != null) {
                return TapeHooks.hostFactory.create("katfile.com");
            }
        } catch (Exception e) {
            throw new PluginException(LinkStatus.ERROR_PLUGIN_DEFECT, e.getMessage());
        }
        return super.getNewPluginForHostInstance(host);
    }
}
