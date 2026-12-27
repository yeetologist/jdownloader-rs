# Wave 4 E anonymous hosters

JDownloader – Downloadmanager, Copyright (C) 2009, 2012, 2014, 2017 JD-Team support@jdownloader.org. GPL-3.0-or-later, without warranty. References under svn_trunk/src/jd/plugins/hoster use getAnnotationUrls or HostPlugin, getLinkID, requestFileInformation and handleFree. Tests exercise this standalone Rust API with synthetic responses. No JVM replay or live validation.

* UploadCity normalizes preview to file. ZerofsLink, UploadcafeCom, WrzutaNet and UploadCity require interactive verification. WrzutaNet uses API metadata and a separate anonymous web form.
* FilestoreTo submits two forms with a wait and defaults to unchanged download URLs. NinecloudUs retrieves fetch-buttons. WindfilesCom decodes the shifted name and submits the slow download form.
* NovelcoolCom uses decrypter/NovelcoolComCrawler chapter numbering and page metadata. VidsonicNet and StreamupWs use HLS. BibeltvDe uses a Next action and highest width MP4. VizeyCo uses public JSON. LixstreamCom uses loose or folder resource API and an encrypted asset URL.
* Empty host annotations require decrypter/SlideShareNetDecrypter, StackstorageComCrawler and IdriveComFolder. SlideShareNet offers videos anonymously and gates documents. StackstorageCom requires share session and CSRF headers. IDriveCom requires share properties and EVSID. URL-only IDs fall back to the URL until metadata provides the Java properties.

## Standalone evidence and limits

The links_and_aliases cases cover all 16 sites and 83 domain entries. The loopback test replays CASES through File::check and File::resolve with both HTTP 404 and synthetic successful metadata. File::get exercises the shared fetch path. The fixtures check four payload bytes for Novelcool, Bibel TV, Filestore, SlideShare, 9cloud, Stackstorage, IDrive, Vizey, Windfiles and a synthetic clear HTTPS Lixstream URL. Vizey also returns bytes 1–2. UploadCity, Zerofs and Uploadcafe stop at CAPTCHA, Wrzuta at a missing anonymous form, Vidsonic and Streamup at adaptive playback.

The Java Lixstream encrypted asset response returns Unsupported here. No public AES-CBC dependency is exposed to jd-download in the allowed files. Clear HTTPS is a synthetic compatibility case only. Direct URLs and redirects are limited to HTTPS on scoped hosts, so other CDN domains can fail. Bibel TV uses the Java Next-Action value without the unused authorization-key scan. Stackstorage needs a share URL and handles a single root file or an explicit node on the first listing page. A bare fileid lacks the share context. IDrive accepts a single file or a direct match from shareProperties. Recursive crawling, interactive challenges, account workflows, cached direct URLs and stream assembly are outside this standalone API.
