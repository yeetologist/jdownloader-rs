package jd.plugins.hoster;

import jd.PluginWrapper;
import jd.http.Browser;
import jd.parser.html.Form;
import jd.plugins.DownloadLink;
import jd.plugins.PluginException;
import jdhost.TapeHooks;

public final class TapeKatfileCom extends KatfileCom {
    public TapeKatfileCom(PluginWrapper wrapper) {
        super(wrapper);
    }

    public String envName() {
        return getPluginEnvironment().name();
    }

    @Override
    protected boolean checkShowFreeDialog(String host) {
        return false;
    }

    @Override
    public Browser createNewBrowserInstance() {
        return TapeHooks.newBrowser(this);
    }

    @Override
    protected void sleep(long i, DownloadLink downloadLink, String message) throws PluginException {
        TapeHooks.recordWait(i);
    }

    @Override
    public String getUserInput(String title, String message, DownloadLink link) throws PluginException {
        throw new TapeHooks.Signal("password", message != null ? message : "password required");
    }

    @Override
    protected boolean handleRecaptchaV2(DownloadLink link, Browser br, Form captchaForm) throws Exception {
        throw new TapeHooks.Signal("captcha", "recaptcha_v2");
    }

    @Override
    protected boolean handleHCaptcha(DownloadLink link, Browser br, Form captchaForm) throws Exception {
        throw new TapeHooks.Signal("captcha", "hcaptcha");
    }

    @Override
    protected boolean handleCloudflareTurnstileCaptcha(DownloadLink link, Browser br, Form captchaForm) throws Exception {
        throw new TapeHooks.Signal("captcha", "turnstile");
    }

    @Override
    protected String getCaptchaCode(String method, String captchaAddress, DownloadLink downloadLink) throws Exception {
        throw new TapeHooks.Signal("captcha", "image:" + method);
    }
}
