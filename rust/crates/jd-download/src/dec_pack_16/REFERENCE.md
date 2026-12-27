# V–W crawler reference

Reference sources are in `svn_trunk/src/jd/plugins/decrypter`, Copyright (C) 2009 JD-Team support@jdownloader.org, GPL version 3 or later, without warranty. Source class names below refer to the annotation or buildAnnotationUrls and decryptIt unless specified.

| Java | Observable behavior |
|---|---|
| VDiskCn | ALLFILES pagination, hidden rows, names and sizes |
| VeohComDecrypter | videos to watch, YouTube movie or Veoh hoster |
| VepornNet | mobile to www, iframe and HLS, comment AJAX mirrors |
| VidEarnDecrypter | playlist currentVideoId and watch next, optional Filearn |
| VidbasicTop | JSON map then encrypted player fallback |
| VidcloudStreameeeeee | v2 debug or v3 key, getSources and captions |
| VideaCesky | og:video or file and labelled SRT |
| VideoBoxComDecrypter | authenticated details and download options |
| VideoFc2ComProfileCrawler | account content pages and member titles |
| VideofloppyCom | iframe path normalization, HTTP 500 offline |
| VidsrcCrawler | data-api, CFG, TV index or CONFIG, subtitles and backdrop |
| Viet69Net | ignore category paths, movieLoader POST per mirror |
| VimmNetCrawler | Turnstile before 404, media IDs, base64 titles and KiB sizes |
| VineCoDecrypter | timeline records, description or ID |
| VipergirlsTo | expired link or coordinate CAPTCHA |
| VipergirlsToBoard | post/page targeting and per-post packages |
| VivaTvDecrypt | website player feeds, legacy Vevo and MGID |
| VizComCrawler | geographic checks, zero-based reader pages in pairs |
| VolaFileOrg | io to org, Socket.IO room files and password |
| VscoCoCrawler | preloaded state, image/video fields, cursor pages |
| VvvvidIt | hash route, anonymous connection, season and episode selection |
| WCOForever | categories, embed or slow-video fallback |
| WCOStream | episode list, encoded sources, embed service and quality URLs |
| WiadomosciPlessPl | lista JPEGs and page title |

## Annotation hosts and offline cases

- VDiskCn · vdisk.cn · `/abcd/`
- VeohComDecrypter · veoh.com · `/videos/XYZ`
- VepornNet · titfap.com, veporno.net, veporn.net, veporns.com · `/video/example`
- VidEarnDecrypter · pornxs.com · `/embed/13`
- VidbasicTop · vidbasic.top · `/embed/abcdefgh`
- VidcloudStreameeeeee · streameeeeee.site, rapid-cloud.co · `/embed-2/v2/e-1/xyz?z=1`
- VideaCesky · videacesky.cz · `/video/cesky`
- VideoBoxComDecrypter · videobox.com · `/movie-details?contentId=1`
- VideoFc2ComProfileCrawler · video.fc2.com, video.laxd.com · `/account/2`
- VideofloppyCom · videofloppy.com · `/Video/abc-3`
- VidsrcCrawler · vidsrc.sh, vidsrc.net, vidsrcme.ru, vidsrcme.su, vsrc.su, vidsrc-embed.ru, vidsrc-embed.su, vsdash.net · `/embed/tv/tt1`
- Viet69Net · viet69.be, viet69.mu, viet69.moi, viet69.gg, viet69.in, viet69.net, viet69.co, viet69.love, viet69.page, viet69.vc, viet69.tube, viet69.zip, viet69.ec · `/sample/`
- VimmNetCrawler · vimm.net · `/vault/?p=play&id=4`
- VineCoDecrypter · vine.co · `/user`
- VipergirlsTo · vipergirls.to, viper.to · `/secure/AB12`
- VipergirlsToBoard · vipergirls.to, viper.to · `/threads/1-demo`
- VivaTvDecrypt · mtv.de, mtviggy.com, mtvdesi.com, mtvk.com, southpark.de, southpark.cc.com, southparkstudios.com, mtv.com.au, mtv.co.uk, mtv.com, cc.com, de.funnyclips.cc, comedycentral.tv, nick.de, tvland.com, spike.com, thedailyshow.cc.com, tosh.cc.com, mtvu.com · `/episode`
- VizComCrawler · viz.com · `/read/a/b/chapter/7`
- VolaFileOrg · volafile.org, volafile.io · `/r/room`
- VscoCoCrawler · vsco.co · `/artist`
- VvvvidIt · vvvvid.it · `/#!show/21/demo/3/4`
- WCOForever · wcoforever.tv, wcoforever.net, wcoforever.com · `/anime/demo`
- WCOStream · wcostream.com · `/show`
- WiadomosciPlessPl · pless.pl · `/galeria/1/2`

## Implementation and verification

The module in `rust/crates/jd-download/src/dec_pack_16.rs` exports the pack API. `routes.rs` handles site matching, aliases, canonical URLs and IDs. `Crawler::dispatch` selects the handlers in `pages.rs` (single pages, Vimm, Viz and room data), `lists.rs` (folders, profiles, posts), `media.rs` (mirrors, embeds, playlists and WCOStream) and `shows.rs` (Vidsrc, VVVVID and Viacom). `cursor.rs` restricts the VSCO bearer request to the profile API because the generic transport does not accept Authorization. It disables automatic redirects and uses the same loopback port as the other requests. Credentials are never attached to result URLs.

Custom offline reference check: a temporary Java harness compiled the annotation URL literals or extracted buildAnnotationUrls bodies with java.util.regex.Pattern, case-insensitive prefix matching and a quoted domain alternation. It accepted 71 of 71 HTTP examples above, including both Viper paths on both hosts. Rust `tests::java_patterns` accepted the same examples, checked 69 unique hosts, checked canonical ID stability and rejected unrelated or invalid paths. `tests::identities` checks rewrites and meaningful fragments. No JDownloader runtime or live traffic was used. These checks establish sample URL agreement only.

`tests::loopback` invokes the public crawl function in an isolated child with a fresh localhost port. Synthetic responses exercise all 24 routes including the account and CAPTCHA boundaries. Examples include two VDisk pages with a 2048-byte first file, a two-page FC2 profile, a VSCO cursor page with a video, TV episode enumeration, a three-page Viz preview, Vimm's base64 Game title and KiB conversion, and WCOStream quality order. These fixtures do not establish live service or end-to-end download parity. The pack is standalone and has no provider or CLI registration.

## Boundaries and differences

- Pack requests use HTTPS even for legacy HTTP routes such as VDisk. Canonical IDs are HTTPS URLs. VVVVID fragments, targeted board posts and MTV fragments survive canonicalization. The crawler rejects credentials, custom ports, cross-family requests and insecure redirects. Vidsrc player hosts outside its listed family return Unsupported. Only the Viacom family can also request mtvnservices.com and mtvn.com. External media links can be emitted without fetching them.
- WCOStream also imports WCOForever's domains. The three overlapping sites use WCOForever's dedicated extractor. de.funnyclips.cc is the actual annotated host and Pless accepts a single optional subdomain. Java prefix patterns are narrowed to complete paths on most sites. Empty IDs, WordPress categories and generated Vimm/Viz fragments are excluded.
- Offline pages map to NotFound. Challenge handling stops at CaptchaRequired (including Vimm before HTTP 404 and Viper's coordinate challenge), AccountRequired (VideoBox session, FC2 denial and premium WCO), PasswordRequired or Restricted. Rate limits return RateLimited for the caller to schedule. No interactive challenges, account store or retries inside the pack. Results collected before a later error survive with Output.partial.
- Veoh's own player and VidEarn's primary pseudo-host link require separate hosters. Veoh emits the external YouTube link when available. VidEarn visits the numeric embed target and playlist pages and preserves Filearn/action links with Unsupported for the unavailable main link. Its canonical embed identity uses the routable video.php form. Vidbasic's encrypted fallback, encrypted Vidcloud video without captions, opaque VVVVID embed data, legacy Viacom MGIDs and gated WCOStream players return Unsupported. WCOStream handles a directly available getvidlink service, skips the ad-verification beacon and leaves SD capacity checks and cookie-dependent downloads to the hoster. VolaFile parses available file arrays and password frames. A normal room requiring a Socket.IO connection returns Unsupported.
- Viz follows the free page count through the inclusive last index. Page and paired access numbers are carried in fragments on the reader URL. Vimm carries the alternate format ID in the fragment so URL deduplication preserves both sizes. These are hoster handoffs, not resolved image or archive URLs. Session cookies, Java plugin properties, availability, descriptions, dates and expiry metadata do not fit Entry.
- Vidsrc follows the release path for series, subtitles and backdrop, without executing downloaded WebAssembly. The pack forwards HLS masters for downstream processing. It does not expand variants, perform media transfers or choose bitrates. VivaTvDecrypt supports website JSON VideoPlayer feeds, thumbnails, HLS, VTT, Vevo and manifest feeds. Legacy playlist, MRSS and Drupal hoster flows are incomplete. Java browser defaults, unusual board title markup, optional account settings, VVVVID login cookies and source-provided referers are unverified.


A second temporary Java check ran the original getRegex literals on 12 synthetic responses from `tests.rs` with case-insensitive, dot-all matching. The first captures were VDisk `/a/file.html`, Veoh `http://youtube.com/v/one`, Veporn `https://video.test/1`, VideaCesky `https://cdn.test/a`, FC2 `User`, Videofloppy `https://cdn.test/e//file`, Vidsrc `/source?id=tt1&amp;x=1`, Viet69 `5`, Vimm the single ID 5 array, WCOForever `https://embed.wcostream.com/watch`, WCOStream `Demo` and Pless `https://gal.pless.pl/a.jpg`. The Rust loopback run uses those fields after URL resolution, entity decoding or site-specific normalization. This comparison covers field extraction only.
