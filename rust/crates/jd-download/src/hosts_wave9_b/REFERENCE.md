# Wave 9 B

Behavioral references under svn_trunk/src/jd/plugins/hoster and ../decrypter. Copyright (C) 2008, 2009, 2010, 2012, 2013 JD-Team support@jdownloader.org. GNU GPL v3 or later, without warranty.

HostPlugin, getPluginDomains, buildAnnotationUrls, correctDownloadLink, getLinkID and crawler-created DownloadLink values guide links.rs. requestFileInformation and handleFree guide pages.rs, media.rs and File::transfer. The expected anonymous paths and restrictions follow.

| Java class | Input and behavior |
|---|---|
| ChoMikujPl | ChoMikujPlFolder comma ID, og:title and fileSize. Anonymous single chunk without resume. License and account prompts gate originals. |
| CtDiskCom | CtDiskComFolder aliases, user/file ID, webapi getfile then timed get_file_url, one resumable chunk. |
| CumSt | CumStCrawler post and DM entries need item properties. CDN media use path or SHA256 identity and direct GET. |
| CyberdropMe | CyberdropMeAlbum e/f IDs, correct to cyberdrop.cr, info then auth_url then url. Direct file servers use one resumable chunk. |
| CzechavCom | CzechavComCrawler members gallery and media require an account. |
| EightTracksCom | Real mix paths from the decrypter. Track selection needs crawler state and licensed playback. |
| FaceBookComVideos | Watch, uploader video and photo IDs include type. FaceBookComGallery progressive URLs, one chunk for photos. |
| Fastdownloader42webIo | DirectHTTP query filename, four chunks. Browser cookie challenge is restricted. |
| FileconvoyCom | FileconvoyComFolder gf.php id, header filename and size, single nonresumable request. |
| FreeViewMoviesCom | Embed resolves to matching video, slug title, MP4 source or contentUrl. Sponsor-only pages require login. |
| FunimationCom | StoreFront CDN MP4 and SRT use one chunk. HLS requires streaming. |
| GoProCloud | Premium needs login. Free media download API selects a variation by label. Five chunks. |
| GoogleDriveDirectoryIndex | Crawler file paths on workers.dev, workers.cloudflare.com and cdn.web-dl.eu.org use direct GET, HTTP authentication on 401. |
| HentaiDudeCom | Episode or OVA page, msv-get-sources AJAX POST, numbered CDN index. Up to twenty chunks. |
| HentaiFoundryCom | Picture and story PDF with enterAgree and size, title and ID, single nonresumable download. |
| ImageFap | Video config quality links and ImageFapCrawler photo originals. Only videos resume. |
| ImageNetzDe | ImagenetzDeCrawler shortkey, short path or download hash, metadata, gate and files link. Single nonresumable download. |
| ImagesHackCom | Normalize .us to .com, v2 image result, owner and album filename, KiB size, one resumable chunk. |

## Routing and limits

The 41 entries in links::ALL_DOMAINS cover the following groups. Related media endpoints are checked separately in links::allowed.

- chomikuj.pl, cum.st, czechav.com, 8tracks.com, facebook.com, fastdownloader.42web.io, fileconvoy.com, freeviewmovies.com, gopro.com, hentaidude.com, hentai-foundry.com, imagefap.com and imagenetz.de
- ctfile.com, ctdisk.com, 400gb.com, pipipan.com, t00y.com, bego.cc, 72k.us, tc5.us, 545c.com, sn9.us, 089u.com, u062.com, 474b.com, 590m.com and n802.com
- cyberdrop.cr, cyberdrop.me, cyberdrop.to, cyberdrop.cc and cyberdrop.ch
- funimation.com as the provider name, with StoreFront paths on dlvr1.net and cloudfront.net
- workers.dev, workers.cloudflare.com and cdn.web-dl.eu.org
- imageshack.com and imageshack.us

The pack accepts HTTPS and upgrades HTTP. It rejects credentials, custom ports and redirects outside the provider's allowed hosts. This can exclude legitimate external storage. A bounded GET checks response headers and initial bytes where Java uses HEAD. The standalone File cannot reuse that response, so direct flows can issue another GET. Check and open may have different sizes when only one probes the media. Anonymous transfers have no persistent direct-link cache, account store, global host pacing or interactive password prompts.

- AccountRequired covers CzechAV, premium GoPro, login prompts, HTTP 401 outside ImageShack, paid Chomikuj transfers and FreeViewMovies sponsor gates. Restricted covers passwords, ImageShack 401, ordinary HTTP 403 and Fastdownloader's browser cookie challenge. CaptchaRequired covers detected CAPTCHA pages and Chomikuj's challenge form. RateLimited carries server retry delays, Cyberdrop API 403 and CTFile verifycode waits. Delays above 120 seconds return to the caller. Missing files return NotFound, including CTFile API codes 403, 404, 503 and 504 and ImageShack API 500.
- Unsupported covers manifests, unsupported Funimation formats, 8tracks mix playback, CumSt post or DM pages without a selected CDN item and ImageFap photos needing asynchronous gallery expansion. The URL-only API cannot recover text attachments, crawler-only IDs, stored album context or account settings. No CAPTCHA solver, browser challenge execution, preview fallback, HLS or DASH assembly is provided.
- Chomikuj handles the verification token, DownloadContext, warning and Download forms with a file ID. Additional form fields and account dialogs can prevent completion. CTFile accepts a supplied passcode. Cyberdrop short redirects, random file-server replacement and album crawling are outside this pack. Fileconvoy cannot refresh expired links without a parent folder. Facebook handles single-item progressive fields and photo metadata, without full graph traversal. GoPro handles file numbers, variation labels, numbered labels and sidecars, without crawler-specific naming settings. ImageFap uses the available title and highest listed video quality without gallery filename templates or server retries.

## Offline evidence

A custom Java Pattern check extracted 19 source expressions and matched the synthetic inputs used in tests.rs. These included CTFile f, fs and file paths, CumSt DM, Cyberdrop f, CzechAV gallery, 8tracks mix, Facebook photo and watch, Fastdownloader, FreeViewMovies normal and embed, Funimation StoreFront, GoPro free, HentaiDude, both HentaiFoundry paths, ImageFap video and ImageNetz short path. The remaining routes were compared by source inspection.

The Rust loopback replay uses a temporary directory, subprocess and fresh listener. It covers 19 successful cases across 16 hosters and repeats each against HTTP 404. It checks canonical URLs, link IDs, names, sizes, full payloads and resumed or suppressed ranges. Additional cases cover typed restrictions, cancellation, untrusted redirects and manifest rejection. Java network replay, live hosts, application dispatch and crawler integration remain unverified.
