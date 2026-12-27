# H–J crawler references

The Java references are the 26 classes below in `svn_trunk/src/jd/plugins/decrypter/`. Each row traces `decryptIt` and its annotation or `getAnnotationUrls` to a method under `rust/crates/jd-download/src/dec_pack_07/`. The Rust entry point is `../dec_pack_07.rs::crawl`. Registration, queue changes, account storage, hoster downloads and media processing are outside this pack.

The original source headers credit JD-Team, copyright 2008, 2009, 2011, 2012 and 2015, support@jdownloader.org. The references use the GNU General Public License version 3 or later, without warranty. See [GPL v3](https://www.gnu.org/licenses/gpl-3.0.html).

## Input and output contracts

`routes.rs` contains the 45 accepted domains. Canonical URLs also serve as link IDs. HTTP becomes HTTPS except for ImageCurl's HTTP-only annotation. ImageShack US maps to COM. The iCloud album token and Jianguoyun folder fragment remain part of identity. Java's HornOxe index and ImageFap search exclusions apply at routing time. URLs with credentials and nondefault ports are rejected. The Java URL match for GirlsWithMuscle uses an unescaped dot after www. Rust requires the domain boundary.

| Java class and domains | Rust method and reference behavior |
| --- | --- |
| HooktubeCom · hooktube.com, cinemaphile.com | dispatch uses TbCmV2.isValidVideoID (11 characters) and YoutubeHelper.generateSingleVideoContentURL. |
| HornOxeComCrawler · hornoxe.com | html::hornoxe handles redirects, YouTube embeds, video referrers and numbered GIF and picture pages. It filters thumbnails and fliege.gif. It does not enforce the Java HTML byte threshold or MIME check. |
| HotfilEs · hotfil.es, hotfiles.eu | files::hotfiles reads data-host mirrors, uses the final numeric ID and emits external Location values. |
| HotpornfileOrg · hotpornfile.org | dispatch checks the page, then returns CaptchaRequired. The unlock_links request needs Turnstile state. No token reuse or challenge solving. |
| HqMatureTubeCom · hqmaturetube.com | html::short handles go links. media::hq extracts direct FLV and video IDs. External legacy Flash feed and player fetches return Unsupported. |
| HuabanComDecrypter · huaban.com | albums::huaban reads serverSidePins and the 40-pin max cursor. getDirectlinkFromJson and hoster HuabanCom.default_extension supply the CDN URL and pin ID filename. Missing keys fall back to pin URLs. |
| HypemCom · hypem.com | media::hypem parses displayList-data and the serve/source JSON. SoundCloud retains its own naming. html::short implements the intended go redirect even though the Java HTTP regex follows an HTTPS rewrite. |
| IcerBoxCom · icerbox.com | files::icer reads the folder API, file names and byte sizes, then child folders. |
| IcloudCom · icloud.com | albums::icloud posts webstream, honors one Apple host change within icloud.com, selects the largest derivative and posts webasseturls. Uses hoster IcloudCom.getDirectlink and getFilenameFromDirectlink semantics. |
| IgnCom · ign.com | media::ign handles JSON-LD VideoObject, NEXT assets and legacy MP4 configuration. html::short hands off embed redirects. External configuration servers and RuTube variants are unsupported. |
| ImageFapCrawler · imagefap.com | html::imagefap and gallery enumerate organizers, favorites, user folders, individual photos and view=2 pages. Uses common forms of hoster ImageFap.getUserName and getGalleryName, the default getFormattedFilename template and duplicate filename suffixes. Custom templates and some old title forms are omitted. |
| ImageHosterDecrypter · imagecurl.com, girlswithmuscle.com | html::image emits CDN images and full-size links with numeric ID and title. |
| ImagenetzDeCrawler · imagenetz.de | files::imagenetz reads hoster ImageNetzDe.parseFileInfo fields and file group links with paired name and size rows. |
| ImagesHackComCrawler · imageshack.com, imageshack.us | albums::shack handles usage and album probes, 200-image offsets, one supplied password after 401 and hoster ImagesHackCom owner, album and filename fields. Cookies stay in the crawl. |
| ImaglrComCrawler · imaglr.com | albums::imaglr decodes the Inertia data-page attribute and packages post media by username and post ID. |
| ImcontentMe · player.imcontent.me | media::imcontent reverses an exposed code, posts getVideo, applies decodeData and returns the HLS URL. Packed Hunter JavaScript requires an external script runtime and returns Unsupported. |
| In91vipWin · in91vip.win, lnk2.cc | dispatch checks the landing path and alternate ID path, then reports CaptchaRequired before the reCAPTCHA form. |
| InfidriveNetCrawler · infidrive.net | files::infidrive emits GoogleDriveCrawler.generateFileURL links and exposed direct links. A gated second stage with userEmail returns CaptchaRequired, preserving available entries. |
| Invidious · invidious.snopyta.org, invidious.kavin.rocks, invidious.zapashcanon.fr, invidious.fdn.fr, yewtu.be, invidious.tube, invidious.xyz, invidiou.site, invidious.site, invidious.mservice.ru.com, tube.connect.cafe, vid.mint.lgbt | dispatch maps watch IDs to YouTube without Hooktube's length check. |
| IsGd · is.gd | html::short reads Location or the destination preview. |
| IwaraTvCrawler · iwara.tv, trollvids.com, iwara.ai | media::iwara follows crawlChannel, crawlPlaylist, crawlItemsPagination and crawlSingleVideo. Uses hoster IwaraTv.WEBAPI_BASE, parseFileInfo and default filename order. Description scanning and skipping external links default to false. Private videos return AccountRequired. The shared transport allowlist excludes x-site on iwara.ai and X-Request on Huaban. Requests omit those headers, so live tenant selection and later board pages remain unverified. |
| JavCL · javcl.com | media::javcl applies decodejav, retains the referrer and maps javclName to the entry name. |
| JavfreeSh · javfree.sh | media::javfree follows the player ID and extracts stream page links using the shared HTML and plaintext parsers. |
| JavhdComCrawler · javhd.com | media::javhd emits decoded image sources and the original hoster page for the video. |
| JavhdToday · javhd.today, javhdz.today | media::today and embeds parse main and mirror players, playEmbed, window.open and iframe URLs. External players are returned to the caller. |
| JianguoyunComCrawler · jianguoyun.com | files::jianguoyun parses PageInfo and pubDIRBrowse. It resolves file URLs with hoster JianguoyunCom pubDIRLink or pubFileLink and emits encoded subfolders. Password gates return PasswordRequired. |

Java synthetic protocols, plugin properties and availability flags have no direct equivalent in Entry. The pack emits HTTP(S) media URLs or public hoster page URLs for downstream handling, including ImageFap, Imagenetz, ImageShack, Iwara and Javhd. Signed links can expire. There is no URL refresh, hoster binding, login or recursive handoff in this module. The caller must distinguish those hoster entries from new container work. Shared Output and Entry methods deduplicate and sanitize names and folders. Partial errors retain earlier entries except on cancellation. HTTP requests are restricted to each site or its listed aliases and API hosts. The loopback override JD_DEC_PACK_07_BASE_URL accepts the decimal port used by hostweb::Net.

## Offline evidence

The positive inputs in tests.rs CASES and alternate_java_routes were checked with a temporary Java harness using the original annotation URL literals, getPluginDomains, getAnnotationUrls, buildAnnotationUrls, PATTERN fields and Plugin.buildHostsPatternPart. Java Pattern compiled with CASE_INSENSITIVE and Matcher.matches produced `65 URLs matched across 26 Java plugins`. Rust java_patterns checks those inputs, canonical identities and exclusion cases. This comparison covers URL acceptance. Extraction was checked separately with synthetic Rust fixtures and source inspection. No full JVM decrypter replay, live site, provider registration, media download or application queue was tested for this pack.

Run `cargo test --manifest-path rust/Cargo.toml -p jd-download --lib dec_pack_07` for the public API tests. The loopback test runs its network cases in an isolated child process with an ephemeral port. Fixtures include 420-byte iCloud selection, ImageShack password retry, two ImageFap pages, a partial Hotfiles rate limit, two Iwara pages, Jianguoyun nested paths, JavCL and Imcontent decoding, redirects and gated pages.
