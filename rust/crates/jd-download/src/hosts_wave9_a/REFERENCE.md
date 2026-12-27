# Wave 9 A

Source audit before implementation. References are in svn_trunk/src/jd/plugins/hoster and sibling decrypter classes. JD-Team support@jdownloader.org, copyright 2008, 2009, 2010, 2012 and 2017, GPL version 3 or later without warranty. BentBoxCo has no separate header.

HostPlugin, getAnnotationUrls, correctDownloadLink and getLinkID guide links.rs. requestFileInformation and handleFree guide pages.rs, media.rs and the transfer path. Empty annotations and synthetic schemes depend on crawler output. The standalone interface uses the corresponding public single-item inputs or corrected ARD media URL. It cannot carry Java DownloadLink properties.

| Java class | Domains | Source behavior and scope |
|---|---|---|
| ARDMediathek | ardmediathek.de, daserste.de, sandmann.de, wdr.de, sportschau.de, wdrmaus.de, eurovision.de, sputnik.de, mdr.de, ndr.de, tagesschau.de | Corrected HTTPS media, up to ten chunks, subtitles single without resume. No page crawl, subtitle conversion, SSO or property-based naming. |
| AbbyWintersCom | abbywinters.com | Video uncheckable anonymously, handleFree requires account. |
| AdriveCom | adrive.com | AdriveComDecrypter public single file, public/view and disposition, ten chunks. No folder enumeration or persisted NOCHUNKS retry. |
| AdultempireCom | adultempire.com | AdultempireComCrawler item and player URLs. Host uncheckable, account required. Separate crawler artwork and streams excluded. |
| AmazonCloud | amazon.com, amazon.de, amazon.es, amazon.com.au, amazon.co.uk, amazon.fr, amazon.ca, amazon.it | AmazonCloudDecrypter single FILE nodeInfo and tempLink or legacy share. No folder pagination. |
| AnotepadCom | anotepad.com | AnotepadComCrawler.crawlMetadata, AbstractPastebinHoster and PastebinMetadata.getFilename, title or ID, text without resume. |
| AparatCom | aparat.com | AparatComCrawler.crawlSingleVideo VideoShow file_link_all, highest numeric profile for single input. No playlist or stored quality. |
| ArchivebateCom | archivebate.com, archivebate.cc | Watch title and deleted marker, embed HLS unsupported. |
| BadoinkvrCom | badoinkvr.com, kinkvr.com, babevr.com, vrcosplayx.com, 18vr.com, povr.com | Last trailer MP4 or first legacy MP4, account for full video. |
| BangCom | bang.com, videosz.com, eroticavipclub.com | BangComCrawler.crawlVideo VideoObject preview only. No DVD crawl or paid qualities. |
| BangbrosCom | bangbros.com, bangbrothers.com, bangbrothers.net, mygf.com | BangbrosComCrawler public videoLink or trailerx, members require account. doFree actually opens resumable with premium chunk settings. |
| BaseShareCom | baseshare.com | Embed resolves normal song page, artist and title MP3. |
| BentBoxCo | bentbox.co | BentBoxCoCrawler box URL, account-only host. No box enumeration. |
| BlockfilestoreCom | blockfilestore.com | Down and API IDs, get-public-file result metadata and URL. |
| BooruOrg | tbib.org, booru.org, safebooru.org | BooruOrgCrawler domains, post title, image or source, single without resume. |
| BurningCamelCom | burningcamel.com, camelstyle.net | BurningCamelComCrawler dated and old pages, findDirectUrl player token or media URL. |
| BuzzheavierCom | buzzheavier.com, bzzhr.co, bzzhr.to, fuckingfast.net | BuzzheavierComFolder single file, title and size, download then Hx-Redirect or hx-get. No folder enumeration or SHA-1 field. |
| CamvaultXyz | camvault.xyz, camvault.to | Cloud ID, premium required for check and download. |

## Verification and differences

The custom offline Java regex replay compiled the original TYPE_OLD, TYPE_NEW, PATTERN_API_DOWNLOAD, PATTERN_DOWN, PATTERN_EMBED, PATTERN_NORMAL, PATTERN_FILE_FOLDER, PATTERN_CLOUD, PATTERN_RELATIVE_VIDEO and PATTERN_VIDEO literals with java.util.regex.Pattern. The tests.rs inputs produced some-video, clip, ab-14 twice, 12 twice, abcdefghijkl, ABC+%2F/123==, AbC and 10 respectively. BurningCamelCom.getFID takes the enclosing annotation capture, so the Rust link ID retains the path and filename sanitization replaces slashes with underscores.

tests.rs exercises routing, check, open, download and open_range on synthetic loopback responses. The four-byte file fixtures expect data or at for bytes 1–2, with full bodies for notes, subtitles and Booru. Other fixtures cover missing pages, blocked redirects or targets, challenge and wait responses, cancelled checks, ARD geo markers, account gates and unsupported manifests. No live requests, Java application replay, or unified registry verification.

The pack normalizes HTTP to HTTPS. Host-family allowlists reject unrelated CDN and redirect hosts. The shared transport uses bounded GET probes instead of Java HEAD checks. AccountRequired also represents anonymous UNCHECKABLE on gated hosts. CaptchaRequired, Restricted and RateLimited report challenges, access blocks and retry delays. Unsupported covers HLS, DASH and unsupported collections. There is no login, CAPTCHA solver, media conversion, persisted refresh state or synthetic-domain routing.

ADrive supports direct public/view and single-file iframe links, without the legacy ad-cookie handshake. Amazon uses the public share URL for identity in place of a crawler-generated name and hash key. Its V2 request omits the cache timestamp. Aparat and Bang use the URL video ID before server metadata is available, without a stored Aparat height or Bang content ID. Filename fallbacks use URL IDs when the crawler would supply a name. ARD supports direct files on the listed domains only. Archivebate exposes watch metadata and returns Unsupported after loading the embed.
