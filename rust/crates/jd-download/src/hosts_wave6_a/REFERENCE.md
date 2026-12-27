# Wave 6 A standalone hosters

JDownloader, Copyright (C) 2008, 2009, 2012, 2013, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. Original notices remain in the Java sources.

Reference behavior from svn_trunk/src/jd/plugins/hoster, traced before implementation. The annotations, getPluginDomains, getFID and getLinkID map to links.rs. requestFileInformation and handleFree map to File::inspect and Visit. The synthetic inputs and expected results live in tests.rs.

| Java class | Observable free path |
| --- | --- |
| FlashfilesCom | Filename and size, free form, counter, reCAPTCHA |
| GigaPetaCom | English table, registration or numeric captcha |
| TvigleRu | App token, video metadata, cloud playlist, 1080p through 180p |
| PorrfilmerBiz | Slug title and MP4 source |
| PornhexCom | Embed clickUrl or slug, videoSources with h key |
| PornosCc | Three domain groups, title suffix and contentUrl |
| FirefileCc | FirefileLink separates hash and key. Share API returns an AES-CBC encrypted filename and encrypted chunks |
| NonktubeCom | Slug and highest progressive sources entry |
| LusciousNet | Slug without numeric suffix, highest MP4 or srcSet image |
| KsharedCom | Bearer get_download, premium check and mandatory captcha |
| SdilejCz | Internal file_id, FREE anchor, captcha or free/index.php |
| IssuuCom | oEmbed title, document ID, download endpoint and PDF |
| GigabazaRu | ID and Russian ZIP title, form with docx default |
| XunniupanCom | Current file page, down2 and down, mandatory image captcha |
| FiveSixSevenFileCom | down2 and down, signed load_down_addr10 |
| KwikCx | File page, byte size and token POST to /d/ |

## Offline evidence and remaining differences

The custom tests exercise 16 landing cases across 30 recognized domains and 18 primary sites. Each case checks URL identity, metadata and a 404 replay. Eleven complete a full fetch plus a second request with a byte range. Luscious and Gigabaza suppress the range. Four stop at the required captcha on Flashfiles, GigaPeta, Kshared and Xunniupan. Firefile checks the share hash and size without sending the key. Rust uses the hash as a fallback name and returns Unsupported on resolution because the crate has no directly accessible AES-CBC implementation. It cannot publish encrypted bytes as a completed download.

Kwik accepts exposed or escaped token markup. Arbitrary packed JavaScript is unsupported. The URL validator requires HTTPS within the host's domain group, including for redirects. This excludes unverified external CDNs and keeps GigaPeta and Xunniupan on HTTPS even though Java requests HTTP. Xunniupan reports a positive countdown as a retry delay. Progressive video metadata omits Java's optional HEAD probes. File checks and downloads use the standalone family API. No live traffic, Java execution, registry wiring or application replay was performed.
