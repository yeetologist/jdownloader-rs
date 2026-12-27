# W–Z crawler reference

JDownloader – Downloadmanager, Copyright (C) 2008, 2009, 2013, 2026 JD-Team support@jdownloader.org. GPL version 3 or later, without warranty, including merchantability or fitness for a particular purpose. See https://www.gnu.org/licenses/gpl-3.0.html and the original notices in svn_trunk/src/jd/plugins/decrypter.

Source baseline before extraction implementation, from each class’s decryptIt and annotation builder. Routes are in routes.rs. Shared Net requests enforce scoped destinations and use the hostweb loopback port. Java offline results map to NotFound. Entry cannot encode hoster identity, availability, comments, arbitrary properties or multiple passwords.

| Java class | Input and expected behavior | Rust entry point |
|---|---|---|
| WikifeetCom | wikifeet.com, wikifeetx.com gallery tdata, pid selection or all, model_pid.jpg | wiki |
| WittytvIt | wittytv.it currentGUID to Mediaset, legacy source | html |
| WnacgOrg | wnacg.org photos to download, down_btn and fixed name | html |
| WolfstreamTvCrawler | wolfstream.tv, aparat.cam, wolfstream.top from hoster/WolfstreamTv.getPluginDomains, id form action | html |
| WorldStarHipHopComDecrypter | worldstarhiphop.com, worldstar.com YouTube through iframe priority then hoster/WorldStarHipHopCom | world |
| Wrdprss | hoerbuch.in, hi10anime.com, scene-rls.com, scene-rls.net href with password/size, cgpersia.com pre only | wordpress |
| WunschgutscheinCouponCrawler | app on wunschgutschein.de and wunschgutschein.at, v2 redeem lookup and empty-list POST, shop_value_token | voucher |
| XArt | x-art.com member path, direct files before account requirement | art |
| XChinaCoCrawler | xchina.co img fullsize or torrent/download then self-hosted video, hoster/XChinaCo.scanFileInfo | china |
| XPornTo | xporn.to hoster/XtremestreamCo player with referer before iframe | player |
| XXXAPornComDecrypter | xxxaporn.com HTTP redirect or external embed then hoster | html |
| Xa | ex.ua HTTP get redirect, root is offline, view outside annotation | html |
| XiaoshenkeNetCrawler | xiaoshenke.net h, videotr and x rewrite, SxyprnComCrawler.getContentURL | xiao |
| YandeRe | yande.re p IDs, continue at 14, distribute show URLs | tags |
| YoukuCom | youku.com, video.tudou.com, tudou.com redirect, accessVideoJson then all HLS and HTTP segments per hoster/YoukuCom defaults | youku |
| YounowComChannel | younow.com userId then createdBefore, collection only, hoster/YounowCom.getbroadcastTitle or date | channel |
| YoutvDeCrawler | youtv.de per hoster/YoutvDe, account required before recs.json | dispatch |
| YumpuCom | yumpu.com old and new issue IDs, yn_caT connect then large signed images | issue |
| ZaycevNetCrawler and ZyvNt | zaycev.net identical artist routes, MusicGroup and track-link, newer revision handles 0 tracks | artist |
| ZeroscansCom | zscans.com, zeroscans.com series data.data, chapter good_quality and storage paths | comic |
| ZopharNetCrawler | zophar.net download_file and Filesize, annotation name roms.zophar.net does not match input | html |
| ZovoInk | go.zovo.ink, zovo2.top challenge redirect or two forms with counter and ab cookie | short |
| ZzupComCrawler | zzup.com restart index, max page and hoster/ZzupCom viewimage pattern | album |

## Verification and limits

WnacgOrg.java carries no separate license header. Other listed classes carry JD-Team GPL-3.0-or-later notices. The Rust workspace license applies here.

The custom offline Java check extracted the literal annotation strings and concatenated the builders' prefix, noncapturing quoted domain alternatives and suffix, including Yumpu TYPE_OLD and TYPE_NEW. Java Pattern.CASE_INSENSITIVE with matches() on tests.rs CASES and INVALID accepted 36 and rejected 18, with all 24 classes matching at least once. This checks URL patterns only. Rust tests invoke crawl with synthetic responses on a fresh loopback port. No Java plugin runtime, LinkGrabber integration or live traffic was exercised.

* HTTPS normalization except the HTTP-only Xa and XXXAPorn annotations. Canonical URLs double as IDs. Query and meaningful Wikifeet pid selection survive normalization. Common Youku .html and old Tudou trailing slash forms are accepted. Plain HTTP input is confined to the two legacy redirects. Cross-origin redirects are never followed. Credentials and custom ports are rejected on requests.
* Authenticated XArt listings and YouTV require AccountRequired. Direct XArt files, single YouNow items, Witty legacy links and XChina streams retain real HTTP URLs in place of Java hoster-specific references. These require downstream handling to avoid recrawling. WorldStar uses recognizable direct sources without Java's file check. Unresolved WorldStar and XXXAPorn hoster or XML paths return Unsupported. CAPTCHA, password and login challenges stop with typed errors. Zovo supports ordinary named inputs, caps waits over 60 seconds with RateLimited and does not solve challenges.
* Gutschein lookup can open a voucher via POST when merchantCodes is empty, as in Java. PDF and external links are returned directly. Text-only code and PIN material cannot be represented and yields Unsupported, partial when other links exist. Only synthetic tokens were used.
* Default Wikifeet package names and Youku quality settings only. Removed images retain their addresses without Java's availability flag. WordPress emits HTTP(S) links only and preserves one detected password. The cgpersia pre branch returns before Java attaches password metadata. YouNow uses UTC dates and respects hasMore=false. Zero Scans follows next_page_url directly, avoiding Java's redundant first-page request. Item and page limits, duplicate checks and partial errors apply to paginated results.

The shared transport rejects Authorization headers. Yumpu alone uses a bounded reqwest client for the two guest bearer calls, fixed to api.yumpu.news or the same loopback port, with no redirects, retries or proxy. Guest failure returns AccountRequired. The initial document and cookie still use hostweb.
