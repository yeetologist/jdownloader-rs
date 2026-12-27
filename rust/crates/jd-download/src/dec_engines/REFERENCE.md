# Directory, paste, redirect and board crawlers

Reference sources under svn_trunk/src/jd/plugins/decrypter, copyright (C) 2009, 2012 JD-Team support@jdownloader.org, GPL-3.0-or-later. See also hoster/GoogleDriveDirectoryIndex.getPluginDomains and EightChanMoeConfig.

* GenericHTTPDirectoryIndexCrawler.parseEntry reads Apache, nginx, Caddy and lighttpd rows, ignoring parents. HighWayMeFolder adjusts root paths. GoogleDriveDirectoryIndexCrawler.decryptIt probes via GET then posts page_index and page_token, falling back to form data on 500. Folders end in a slash.
* AbstractPastebinCrawler.decryptIt extracts links and passwords from each subclass's crawlMetadata content. Standalone paste plugins select their own content blocks. PastebinComCrawler requests the normal ID first and PastehillCom posts the slug and CSRF token.
* GenericRedirectors.decryptIt checks Location, iframe, refresh and script targets. DlcOvhRedirector and KatfileDlcOvhRedirector use refresh, RedirectKhsmIo extracts download URLs.
* AbstractChan.decryptIt starts numbered boards at index.html, follows Next and prefixes original names with upload IDs. EightChanMoe.crawlSingleThreadAPI reads opening and reply files from JSON. Defaults select the entire thread and original names.

## Offline checks and limits

The custom Java check compiled the original 26 classes, read DecrypterPlugin.urls or getAnnotationUrls and matched the 26 inputs in tests.rs::annotations in order. All 26 matched. SizeFormatter.getSize("1.5Kb") returned 1500, the value checked in tests.rs::indexes. The directory template base org.jdownloader.plugins.components.abstractGenericHTTPDirectoryIndexCrawler declares parseHTTPDirectory. Its Rust entry point is crawl_http_directory_index. The 134 domain strings include both GenericRedirectors annotation names and literal route hosts such as rb.gy. The numbered ymlp hosts use a pattern.

Rust fixture checks call crawl_with_api through hostweb::fixture. They exercise paste content blocks, a cookie-bound Pastehill POST, IvPaste navigation, redirects, listing formats, HighWay filtering, Drive pagination, board metadata, partial failure and cancellation. No live service, full Java response replay, application registration or transfer was tested.

The API returns HTTP entries, including child directory URLs. Generic indexes require explicit invocation or the Java directory wrapper. Only advertised paste downloads are emitted. Entry holds one extracted password. Interactive challenges, account login, automatic disclaimer acceptance, and most protected paste forms are outside the anonymous path. The crawler reports restrictions instead. Requests reject URL credentials and custom ports and do not follow cross-host redirects. Redirect routes accept both HTTP and HTTPS even for legacy HTTP-only annotations.
