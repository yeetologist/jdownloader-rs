# Wave 8 F standalone hosters

JDownloader, Copyright (C) 2009, 2010, 2011, 2012, 2015 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. Original notices remain under `svn_trunk/src/jd/plugins/hoster/`. PutIO.java has no separate copyright header.

The Java classes below are in that directory. Their annotations, `getAnnotationUrls`, `correctDownloadLink`, `getFID` and `getLinkID` correspond to `links.rs`. The default in `../PluginForHost.java#getLinkID` is the corrected URL when the crawler supplied no explicit ID. `hosts_wave8_f.rs#File::inspect` calls `pages.rs#Visit::resolve` for the anonymous paths through `requestFileInformation` and `handleFree`. The module does not register providers, execute crawlers or store accounts.

| Java class | Site and accepted aliases | Source behavior and Rust coverage |
|---|---|---|
| PorndigCom | porndig.com | `findDirecturl` and `getOfficialDownloadurlAndSetFilesize` map to `media.rs#video`. Use the URL title, largest official file, then player sources by resolution. No quality preference persistence. |
| ShaHidMbcNet | shahid.mbc.net, crawler scheme on mbcN.csl.delvenetworks.com | Correct the scheme to RTMPE. The URL lacks crawler mainlink and premium properties. Legacy MediaVault signing in `convertRtmpUrlToHttpUrl` is unsupported. |
| VeohCom | veohdecrypted.com → veoh.com | `media.rs#veoh` checks watch/getVideo, error, title and HQ then Regular. No legacy key-dependent XML or piece assembly. |
| UnknownPornScript5 | boyfriendtv.com, ashemaletube.com, pornoxo.com, worldsex.com, bigcamtube.com | `media.rs#video` and `sources` handle title, slug, JWPlayer and HTML media. Account prompts are terminal. Select one source without executing scripts or retrying alternate encodings. |
| HulkShareCom | hulkshare.com, old.hulkshare.com, hu.lk, hulksharedecrypted.com | `flows.rs#hulk` and `hulk_form` handle direct attachments, API and popup redirects, download1 and direct anchors. Anonymous requests suppress ranges. Java sets fileoffline before playlist conversion. No interactive F1 form submission. |
| FreeDiscPl | freedisc.pl, m.freedisc.pl | `flows.rs#disc` and `disc_html` use file_data or embed-to-file HTML and payment_info, then the default stream fallback. The Java uploader capture includes the entire file path component. Normalize hash-bang paths to usable HTTPS paths. No cross-session stream selection or resume history. |
| EHentaiOrg | e-hentai.org, exhentai.org, ehentaiarchive scheme | `media.rs#image` uses gallery and page IDs, original name when available and a single normal image. ExHentai and archives require accounts. MPV needs absent crawler imagekey and mpvkey. No paid originals or persistent broken-image retries. |
| UlozTo | uloz.to, ulozto.sk, ulozto.cz, ulozto.net, zachowajto.pl | Normalize to uloz.to. ACCOUNT_REQUIRED_FOR_LINKCHECK is true, including the check inside doFree. |
| U115Com | u.115.com, 115.com | HTTP file URLs, title or file_name and size in `pages.rs#registered`. Java handleFree stops at the account requirement. |
| FlimmitCom | flimmit.com | Numeric crawler URL. Filename and playlist properties are unavailable. handleFree requires an account. |
| DigitalcomicmuseumCom | digitalcomicmuseum.com | `registered` maps did and dlid to index.php?dlid, checks error images and reads name and size. Registered downloads only. |
| IshareIaskSinaComCn | ishare.iask.sina.com.cn | `registered` checks Chinese offline text, title and hidden fields. Java doFree unconditionally requires an account before the download API. |
| PutIO | put.io and one subdomain | `pages.rs#put` follows requiresAccount. Only HTTPS zipstream can download anonymously. The shared transport uses GET headers instead of HEAD. HTTP 403 triggers a one-hour wait. Ordinary file IDs use put_io://file/. Zipstream uses a token-free numeric ID instead of Java's URL fallback. Info omits the token. The standalone canonical URL retains the input query for reuse and must be treated as sensitive. |
| VizCom | viz.com, vizdecrypted | `media.rs#viz` follows `../decrypter/VizComCrawler.java#accessPage` after cookie setup. Reads a matching page image, blankpage or no_auth. One non-resumable request, no image reconstruction. |
| File2btcCom | file2btc.com | `flows.rs#btc` reads name, size, wait and premium state, posts hash to commands/download.php and waits one second before using the returned suffix. Four chunks maximum. |
| IcerBoxCom | icerbox.com | `pages.rs#icer` matches the API file by ID, active state, size and free_available. Premium files require an account. Java ticketRequest dereferences the account even in the anonymous branch. Free offers report the challenge expected by hasCaptcha, without obtaining a ticket. |

## Offline evidence

A temporary Java 21 harness used the 13 static annotation URL lists and the three original generated URL methods with `Plugin.buildHostsPatternPart`. Java Pattern with case-insensitive full matching accepted 42 of 42 positive inputs from `tests.rs` across the 16 classes, including the five UlozTo domains. It rejected all eight negative cases in the Rust identity test. Corrected Veoh, HulkShare and Shahid forms are additionally accepted for canonical round trips. This custom check covers URL recognition only.

The Rust loopback test exercises public info, download and open_range, verifies six-byte bodies and the two-byte offset on 13 direct cases, checks non-resumable HulkShare and Viz, and exercises HTTP 403 and 404, account-only metadata, API and HTML restrictions, manifest rejection, foreign media rejection, official file size selection and stream fallback. These synthetic responses are based on source inspection. No live checks, Java network replay, application integration or performance claims.

The transport limits redirects and media to approved site domains and selected CDN suffixes, rejects userinfo and custom ports and never solves challenges. External CDNs outside those suffixes, HLS, DASH, authenticated operations, cookies imported from a browser and password entry are outside this standalone API. Names use the shared safe-component rules. No link properties, checksums or cached direct links survive across calls.
