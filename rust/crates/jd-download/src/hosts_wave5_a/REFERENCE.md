# Wave 5 A standalone hosters

JDownloader, Copyright (C) 2009, 2010, 2011, 2012, 2013, 2014, 2017 JD-Team support@jdownloader.org. The Java sources are distributed under the GNU General Public License version 3 or later, without warranty. Original notices remain in each source file.

The references below are classes in `svn_trunk/src/jd/plugins/hoster/`. The Java entry points are `@HostPlugin`, `getAnnotationUrls`, `getLinkID`, `requestFileInformation` and `handleFree`. Rust uses `links.rs::parse`, `File::inspect` and the methods on `Visit` in `pages.rs` and `api.rs`. The inputs, IDs, names and expected errors in `tests.rs::CASES` drive the local HTTP replay. The fixtures cover HTTP 404 and metadata for 16 URL cases including both Bestfile domains. Thirteen cases exercise full and ranged requests, including suppression of ranges on nonresumable hosts. Bdsmlr is tested separately.

| Java class | Rust path and observable behavior |
| --- | --- |
| BdsmlrCom | Empty annotation and no free flow. The domain is listed and file URLs are rejected. |
| BestfileIo | Separate IDs for Bestfile and Zippyshare. The best method sends the CSRF token and cookie to download/create. |
| EdiskCz | Czech canonical URL and heading size. Resolution stops at the required image captcha. |
| NtvDe | The video and html methods handle the headline, publication date and progressive source without the filter query. |
| DropnshareMe | German filename, byte size and slot errors. The DOWNLOAD anchor supplies the transfer URL. |
| GxplayerXyz | Watch subdomain and title. The Java master playlist requires HLS. |
| Tf1Fr | PluginForHost.getLinkID returns the URL. The tf1 method looks up a stream ID and accepts progressive media only. |
| SugarSyncCom | The sugar method accepts a direct response or uses the session cookie and DWR token. |
| EmuParadiseMe | The rom_info and emu methods preserve ROM and variant IDs. Unavailable games remain restricted. No workaround for removed downloads. |
| OldGamesCom | The old method follows getfile and getfree. Waits over 120 seconds return the delay to the caller. |
| PicdropCom | The picdrop method sends the attachment PUT and reads the signed disposition. |
| VexfileCom | The metadata method reads the card. Resolution stops at Turnstile. |
| OpenSubtitlesOrg | The landing method sets the English cookie. Anonymous ZIP downloads use one connection. |
| FileHippoCom | The hippo method follows internal download steps. External and paid items stop. The family Info type has no checksum field. |
| RecurbateCom | The recu method normalizes dead domains, uses a download link or token API and handles the daily limit. |
| WebShareCz | The webshare method sends anonymous file_info and file_link requests. Passwords require user interaction. |

The comparison is against Java source. The tests exercise Rust on synthetic loopback responses. JVM replay, live CDN coverage, account sessions and provider registration are outside this check. Requests require HTTPS and a host allowed for that site. Adaptive media returns Unsupported. Captcha challenges return CaptchaRequired. No credentials or solved challenges are stored.
