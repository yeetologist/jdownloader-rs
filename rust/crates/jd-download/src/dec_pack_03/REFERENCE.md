# C–D crawler references

JDownloader, copyright 2008, 2009, 2013, 2015 JD-Team support@jdownloader.org. GPL v3 or later, without warranty. The source notices remain in svn_trunk/src/jd/plugins/decrypter/.

Reference behavior recorded from the annotations, getPluginDomains, buildAnnotationUrls and decryptIt of CoreNewsMe, CouchTuner, CrackHub, CrackedCom, CriptTo, CumStCrawler, CutyIo, CyberSansarCom, CzechavComCrawler, DLdr, DatpiffComCrawler, DegooCom, DeluxemusicTvPlaylist, DevideosrcCo, DlPrteCom, DlcryptNet, DncHllArCom, DociPl, DociPlCrawler, DouyinComCrawler, DownmagazNet, DramaCoolVideo, DropdenCom, DropmeafileCom, DummyCNL, DummyDirect.

- CoreNewsMe through CrackedCom select article links, ordered player fallbacks, a download section and YouTube embeds respectively. CyberSansarCom numbers full images. DatpiffComCrawler estimates 160 Kibit/s and returns the ZIP too. DeluxemusicTvPlaylist supplies the page referer. DncHllArCom filters social links. DramaCoolVideo checks the main group’s HTML suffix and falls back to the cover.
- Both Doci classes share a pattern. Prefer DociPlCrawler HTTPS output and hoster/DociPl.getDocumentID and setDownloadlinkInformation. Douyin uses hoster/DouyinCom video routes. DownmagazNet combines computed mirror URLs with encoded or plain links.
- CumStCrawler.crawlProfileAPI uses 50 posts per offset and CumStConfig defaults to profile grouping, storage-key deduplication and no caption URL extraction. DegooCom sends a 100-item shared request with NextToken. DropdenCom uses a 401 password challenge. DropmeafileCom uses the fragment and JS-discovered API.
- CriptTo, CutyIo, DlPrteCom and DlcryptNet submit forms and resolve destinations. DevideosrcCo requires Turnstile and CzechavComCrawler requires a valid account before extraction.
- DLdr handles jdlist and container schemes. DummyCNL and DummyDirect read hex JSON. Their internal hosts and jdloader are excluded from ALL_DOMAINS.

## Offline checks and limits

A temporary Java harness loaded 25 unmodified classes, compiled their declared patterns case-insensitively and matched the 25 sample routes and eight negative cases represented in tests.rs. Legacy DociPl.java:76 fails javac because correctOrApplyFileNameExtension now expects FILENAME_SOURCE. Its annotation was compared in source.

Custom loopback checks of Java decryptIt against pages.rs, forms.rs, api.rs and helpers.rs used the synthetic examples in tests.rs. Relative URLs were compared after accounting for the loopback origin and DirectHTTP prefix.

- CoreNewsMe, CouchTuner, CrackedCom, CyberSansarCom, DeluxemusicTvPlaylist, DncHllArCom, DownmagazNet and DramaCoolVideo selected x, chosen, embed/abc, graphics/x.jpg, config/aa-bb, file, f=abc&down=12 and embed/12345678 respectively. DatpiffComCrawler produced A - Album - Track.mp3 and a ZIP, each estimated at 1,269,760 bytes.
- DlPrteCom rejected a standalone proceed button and returned /file after unlock. DlcryptNet returned /1 from the unlocked view. DegooCom mapped folder 2 to app and file 3 to cloud with size 123. DropdenCom produced a.bin at 3 bytes. Rust additionally tests pagination and password submission.
- DLdr and DummyDirect returned /a. Original DummyCNL.decrypt and the existing Rust AES routine both decoded the supplied-key fixture to /a and /b. Arbitrary JavaScript keys, POST or cookie-dependent DummyDirect downloads, and remote DLC, CCF and RSDF imports return Unsupported. CriptTo uses its popup fallback.

The pack has no account or CAPTCHA token input. Protected paths return typed errors before authenticated extraction. Entry cannot store inline CumSt captions, hoster-specific fields, verified-size flags or adopted parent directories. URLs use HTTPS except the HTTP-only CoreNewsMe pattern. Requests follow same-origin redirects only, with a scoped API allowlist for Dropmeafile. The caller handles rate limits. No live requests, application registration, full Java replay or port gate is claimed.
