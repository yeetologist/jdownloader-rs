# Wave 9 F

Behavioral references under `svn_trunk/src/jd/plugins/hoster/` and `svn_trunk/src/jd/plugins/decrypter/`, copyright (C) 2009, 2010, 2012, 2013, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty.

## Java behavior and Rust coverage

`HostPlugin`, `buildAnnotationUrls`, `correctDownloadLink` and `getLinkID` guide `links.rs`. The default ID is the corrected URL. The table maps `requestFileInformation` and `handleFree` to `pages.rs` and `media.rs`. Unless stated otherwise, progressive media allows resuming up to the direct HTTP chunk cap.

| Java class | Domains | Standalone resolution and differences |
|---|---|---|
| TwentyOneMembersCom | 21members.com | Dummy file ID requires member credentials and crawler variant data. Returns AccountRequired. |
| TwitterCom | x.com, twitter.com, twimg.com | Direct images prefer :orig and retry without it on 404. Amplify VMAP uses the first MP4. One chunk. Status URLs without explicit video metadata return Unsupported. No tweet text writer, authenticated API or crawler refresh. |
| UdemyCom | udemy.com | Legacy dtcode page, Open Graph title, embed and 720p file. Lecture IDs return AccountRequired even on checks where Java can retain an unchecked placeholder. |
| UnknownPornScript1 | pornsteep.com, vidxporn.com | Numeric ID, title or slug, deleted markers, clip URL, file, source and same-site embed. |
| Up2imgCom | up2img.com | Encoded album and position ID, styled image and decoded numeric name prefix. Single chunk without resume. Checks the 106684-byte JPEG placeholder for a 584 by 387 frame header instead of decoding the whole image. |
| VKontakteRuHoster | vk.ru, vk.com, vkontakte.com, vkontakte.ru, vkvideo.ru, userapi.com, vk.me, vkuservideo.net, vkuseraudio.net | Owner and item IDs with selected video quality or noneYet. Docs.initDoc docUrl, direct files, explicit MP3, photo and video links. Non-video links use one chunk. Documents and photos suppress ranges. No session refresh, obfuscated audio, API crawl or private content. |
| VidearnCom | pornxs.com | Numeric and legacy embed links, og:title, config-final-url, file or source. Arbitrary crawler paths outside the recognized video forms are excluded. |
| VideoWoodTv | videowood.tv | Video ID normalized to embed, title or ID fallback. Deleted items are offline. Processing requests wait 1800 seconds. Plain file links only. Packed JavaScript is unsupported. |
| VivaTv | mtv.com | Legacy MGID wrapper becomes an MTV path. MTV RSS title and widest HTTP MediaGen source. Country blocks are Restricted. Other network-specific feed maps, RTMP and HLS are unsupported. |
| VscoCo | vsco.co | The host annotation is empty. VscoCoCrawler single-item state selects medias/byId for the requested ID, then videoUrl or responsiveUrl. Direct media is accepted. HLS returns Unsupported. No profile crawl. |
| WesenditCom | wesendit.com, w-si.link | The host annotation is empty. WesenditComCrawler public details supplies the filename, size and file ID. The viewer address and optional recipient enter the download POST. Multiple files return Unsupported because a share URL alone cannot select a file. The share URL remains the ID. |
| WorldStarHipHopCom | worldstarhiphop.com, worldstar.com | WorldStarHipHopComDecrypter page forms, heading or title, playFLV, CDN and addVariable links. External player handoff is unsupported. |
| XArtCom | x-art.com | Member galleries, videos and direct archives require an account. No credential or expiring-link refresh. |
| XChinaCo | xchina.co | Hexadecimal video ID and og:title metadata. HLS-only download returns Unsupported. |
| XHamsterCom | xhamster.com, xhamster.xxx, xhamster.desi, xhamster.one, xhamster1.desi, xhamster2.desi, xhamster3.desi, xhamster46.desi, openxh.com, openxh1.com, openxh2.com, megaxh.com, xhvid.com, xhbranch5.com, xhamster.tv, airportxh.life, xhsay.life, xhaccess.com, xhopen.com, zbnu.live, faphouse.com, faphouse2.com, ter.onl | Explicit aliases from XHamsterGallery, corrected language, embed and dead domain URLs. Highest clear progressive quality from videoModel or xplayerSettings. No arbitrary numbered domains, player host rewrites, encrypted sources or preferences. Premium aliases require an account. |
| XxxBunkerCom | xxxbunker.com | Crawler exclusions, embed or player ID, canonical page, internal ID and player source. One chunk. No automatic age confirmation. |
| ZdfDeMediathek | zdf.de | Corrects decryptedmediathek URLs, uses the media leaf without crawler directName. Direct XML and VTT use one chunk without resume. No subtitle conversion, HLS or DASH. FSK notice URLs return Restricted. |

## Verification boundary

A temporary Java Pattern harness matched one example per row with CASE_INSENSITIVE and matches(). For generated expressions the harness substituted the example domain and used the applicable branch. It used the single-media, share and video crawler patterns for VSCO, WeSendIt and WorldStar. Inputs correspond to tests.rs CASES and routes with the original HTTP dummy, viacommgid, udemydecrypted, x-artdecrypted and decryptedmediathek forms. All 17 matched. This checks routing only.

The Rust loopback tests run the public API with an isolated hostweb port. They exercise successful and 404 responses, full and ranged bodies, cancellation, blocked targets, wait and challenge markers. They use synthetic data without real sessions. HTTPS and per-site host lists apply to requests and redirects. Legacy HTTP-only servers and unlisted CDNs may fail. Size probes use bounded GET reads and Content-Length when the API supplies no size. Captchas, login prompts, access restrictions and throttling produce typed errors. Java network replay, live services and application dispatch remain unverified. Unified registration is outside this pack.
