# Wave 8 D standalone anonymous transfers

Baseline from `svn_trunk/src/jd/plugins/hoster/<class>.java`, annotations, getAnnotationUrls, correctDownloadLink, getLinkID, requestFileInformation and handleFree. PluginForHost.getLinkID falls back to the plugin URL. SizeFormatter.getSize uses decimal units unless binary units are explicit. JD-Team copyright 2009, 2012, 2013, 2016, 2017, support@jdownloader.org, GPL v3 or later, without warranty. VideoGoogle has no individual header. See original sources for notices.

| Java class | Domains | Observable behavior |
|---|---|---|
| GfileRo | gfile.ro | 32 hex digits, Romanian minute wait, password form, file.php |
| VideopressCom | videopress.com | WordPress v1.1 original, 401 private, MP4 or FLV |
| YouramateurpornCom | youramateurporn.com | Numeric embed lookup via dummy slug, OG title and MP4 |
| RTLCms | rtl.de, vox.de, frauenzimmer.de, vip.de, wetter.de, sport.de, kochbar.de | Inline config or playerlayer AJAX, paired headlines and mp4url, single chunk |
| FilesonicMe | filesonic.me | 21 hex digits, s1_download, no resume |
| AnonymNinja | anonym.ninja | 500 offline, request endpoint, no resume |
| VivudCom | vivud.com | Highest numbered progressive urls_CDN, fallback sources |
| PandoraTV | pandora.tv | my.user to channel URL, prgid ID, nextVodInfo.flvInfo and trans-idx, single chunk |
| VideoGoogle | video.google.com, video.google.de, googlevideo.com, googleusercontent.com, drive.google.com | Legacy docid and feed fallback, direct video or image, exclude translate |
| VipissyCom | vipissy.com | members updates only, uncheckable without an account, premium only |
| JizzbunkerCom | jizzbunker.com | Language prefix, slug title, highest progressive label |
| UnknownPornScript4 | luxuretv.com, homemoviestube.com | Two slug orders, playerConfig or relative source, second host disables resume |
| RGhostNet | rghost.net, rghost.ru, rgho.st | Path ID, abuse marker, deletion, maintenance and password states |
| BoyzTubeCom | boyztube.com | Warning cookie, watch slug and typed source |
| BoxCaCom | boxca.com | Detail table, CSRF cookie, random 12-character dw_id, create_dw_link |
| IronfilesNet | ironfiles.net | Numeric ID including optional key, fileInfo size in KiB, private or premium |

## Offline checks

A temporary Java harness compiled all 16 unmodified hosters and read their HostPlugin annotations or getAnnotationUrls. All 27 positive inputs matched the same plugin as links.rs. Inputs were the 19 CASES URLs in tests.rs, the members-only Vipissy URL, the four additional RTL pages, Drive and googleusercontent examples and the rgho.st direct file. Java correctDownloadLink and getLinkID agreed on 17 of 19 CASES immediately. PandoraTV and IronfilesNet assign their final IDs during requestFileInformation. Rust returns those final values from link_id immediately.

A second custom harness redirected Java Browser requests to a disposable loopback HTTP server with the tests.rs page fixtures. The following requestFileInformation results agreed with Rust info on availability, final ID, name and size. Unknown length in Java is shown as a dash.

| Input | Name | Bytes |
|---|---|---|
| GfileRo 0123456789abcdef0123456789abcdef | note.txt | — |
| VideopressCom A2 | Film & Co.flv | 4 |
| YouramateurpornCom embed/3 | Sample.mp4 | 4 |
| RTLCms news.rtl.de/cms/story.html | News - Day.mp4 | 4 |
| FilesonicMe 0123456789abcdef01234 | doc.zip | 4 |
| AnonymNinja ABC | image.png | 4 |
| VivudCom 7 | Best.mp4 | 4 |
| PandoraTV my.abcd/8 | Hello.flv | 4 |
| VideoGoogle docid=-9 | Demo.flv | 4 |
| VideoGoogle id=abc, itag=22 | contentongoogle_abc_22.mp4 | 4 |
| JizzbunkerCom de/11/a-test.html | a test.mp4 | 4 |
| RGhostNet abc.view | example.zip | 4 |
| BoyzTubeCom test-one | test one.mp4 | — |
| BoxCaCom abcdefghijkl | my doc.txt | 4 |
| IronfilesNet 16/key/ab | file.bin | 4096 |

Run `cargo test -p jd-download --lib hosts_wave8_d` from the Rust workspace. The Rust loopback test exercises info, open, download and open_range including status and body checks for all 14 free plugins. It also covers both script sites, three RTL variants, rejection of foreign media and redirects, account and password boundaries, challenge detection, server errors, retry delays and cancellation. The Java checks above are custom comparisons. Java free transfers, additional RTL and script metadata, authenticated paths and the integrated application have no replay here. No live traffic was used.

## Scope and differences

- This standalone module has no provider registration, account store, password prompt, CAPTCHA solver, direct-link cache or queue policy. Password gates return Restricted. Vipissy returns AccountRequired without fetching private pages. Ironfiles exposes public metadata only. AnonymNinja advertises CAPTCHA in hasCaptcha but its anonymous Java doFree tries the request endpoint. Rust reports an explicit challenge.
- The Wave 7 transport policy upgrades HTTP to HTTPS, accepts HTTPS for legacy Google and Pandora inputs, checks site-specific destinations and limits redirects. Plain HTTP-only origins and unknown external CDNs may fail. Page and media requests share scoped cookies. Only BoxCa's exact create_dw_link POST uses a separate bounded client for X-Csrftoken, which the shared header policy excludes.
- Metadata probes read a prefix with GET where the shared API lacks HEAD. Most transfers defer media validation until download. This can change request counts, size availability at open and when a server error surfaces. Server waits use RateLimited. RGhost digest fields and per-host scheduling are outside the Wave 7 Info contract.
- Only progressive media is returned. HLS and DASH yield Unsupported. No Google decrypter refresh callback or browser engine is available. Pandora uses a native translation of the immediate player request with zero elapsed seconds. The loopback check verifies path, cookies and query structure without a live player validating the random values.
