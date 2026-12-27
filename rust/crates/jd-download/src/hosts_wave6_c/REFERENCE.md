# Wave 6C standalone hosters

Source comparison for svn_trunk/src/jd/plugins/hoster/*.java, annotations, getFID/getLinkID, requestFileInformation and handleFree. Rust links.rs handles routing, pages.rs and video.rs handle extraction, File handles transfers.

| Java class | Reference behavior |
| --- | --- |
| JavhdCom | JavhdComCrawler supplies URLs. Resolve trailer ID and highest labeled progressive source, reject black_cap. |
| GettrCom | POST live/join with anonymous headers, date and title, reject removed and live broadcasts. |
| CspanOrg | Use upload date and OG title, program ID and Android AJAX qualities. |
| CrackedCom | OG name and video src, single non-resumable stream. |
| LulacloudCom | Read name and size, empty POST to final page. |
| DrTuberCom | Normalize mobile URLs, player_config_json HQ then LQ. |
| DbreeOrg | Preserve dbree.me alias, check redirected ID and follow /d/. |
| ImgSrcRu | Rewrite decryptedimgsrc.ru, prefer GIF then default JPEG then WebP. |
| ThotpornTv | First capture (username) is the Java ID. Photo uses actor-detail-image. Video is unavailable. |
| EmpflixCom | Embedded and regular URLs use www AJAX player, highest pixel height. |
| RtbfBe | Crawler supplies directfilename, directlink and link ID. Bare synthetic URLs are offline. |
| YuvutuCom | Load modules.php by numeric ID, reject private or deleted pages. |
| OtakuAttitudeNet | Direct GET with site root referrer, 403 waits five minutes. |
| FlyFilesNet | Guest wait, premium and captcha checks before getDownLink and human POST. |
| SwiftloadIo | Normalize to /d/, parse byte count, Java downloads master HLS. |
| WallhavenCc | Short URL to /w/, thumbnail to full image, fallback to page, use ID and extension. |

Java references are JDownloader, Copyright (C) 2009, 2010, 2012, 2013, 2015 and 2017 JD-Team support@jdownloader.org, GPL-3.0-or-later. See each original for the full notice. Link IDs without an override follow PluginForHost.getLinkID. The crawler sources are JavhdComCrawler and RtbfBeDecrypter in the adjacent decrypter directory.

## Offline checks and differences

The tests.rs CASES and LANDINGS tables pair inputs with expected IDs, filenames and requests. The loopback test uses the production transport and checks the four bytes of each progressive response. It also checks the normal Swiftload HLS rejection and a synthetic progressive downloadNow link, which has not been observed on the site. RTBF requires File::from_rtbf with crawler properties. File::check and File::resolve return NotFound for a bare synthetic URL. Only the Java source and Rust synthetic fixtures were compared. JVM replay, live behavior, provider registration and application integration remain unverified.

Network requests use HTTPS and host-specific domain lists. External CDNs are excluded. Synthetic crawler domains are input-only. Hostweb uses a one-byte range probe in place of a HEAD request. FlyFiles and Yuvutu use HTTPS despite legacy HTTP in Java. Gettr uses UTC for dates and sends Origin and Referer. The shared transport rejects the Java ver and x-app-auth headers. Site acceptance is unknown. Media manifests, live broadcasts and Thotporn video are unsupported. No account sessions, interactive challenges, password entry, warning acknowledgements or legacy DrTuber Flash player execution are implemented.
