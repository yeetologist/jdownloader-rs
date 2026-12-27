# R–S crawler references

The entry point is `rust/crates/jd-download/src/dec_pack_13.rs::crawl`. Each row below traces a class under `svn_trunk/src/jd/plugins/decrypter/`, its `@DecrypterPlugin` or `getAnnotationUrls` and its `decryptIt` path. The source headers credit JD-Team, copyright 2008, 2009, 2012 and 2013, support@jdownloader.org. The Java references are distributed under the GNU General Public License version 3 or later, without warranty. See [GPL v3](https://www.gnu.org/licenses/gpl-3.0.html). The sources also credit raztoki.

## Routing and transport

`routes.rs` contains 40 distinct host patterns. `site_host` returns the matched input domain. The explicit video.rutube.ru and wallpaper.skins.be routes precede any broader suffix match. `canonical` and `link_id` drop fragments, preserve queries and use HTTPS except on Skins' HTTP-only route. Rust rejects credentials, custom ports, malformed host boundaries and unrelated redirects even where Java's regular expressions or browser are more permissive. URLs using Java's directhttp or media plugin protocols become HTTP(S) entries. The caller handles downloads and manifest processing. Registration and queue integration are outside this pack.

`Crawler::request` keeps cookies per crawl and follows at most five redirects within the current site or its API and alias hosts. `JD_DEC_PACK_13_BASE_URL` takes a decimal loopback port. `Options.max_pages` bounds repeated part and mirror requests. Fixed lookup chains use their own endpoints. `Entry` and `Output::finish` sanitize names and subdirectories and deduplicate by URL. Later errors preserve earlier results with `partial`. Cancellation discards results. Missing pages map to `NotFound`, empty containers to `Empty`. Account sessions, interactive challenges, retries with user input, Java hoster properties, custom plugin settings, URL refresh and media quality expansion are unavailable here.

| Java class and domains | Rust method and behavior |
| --- | --- |
| RlCtCm · urlcut.com | links::short checks the first redirect and one further short link. Abuse maps to NotFound. Password gates return PasswordRequired without submitting credentials. |
| RmzCr · rapidmoviez.me, rapidmoviez.com, rapidmoviez.cr, rapidmoviez.lat, rmz.watch, rmz.cr, rapidmoviez.click, rapidmoviez.website, rapidmoviez.online, rmz.lat | canonical drops v2. links::movies reads release titles and SSE links, then uses cover images only when links are absent. Screencaps default off. |
| RokfinCom · rokfin.com | media::rokfin reads the public v2 post or stream API, checks premium status and returns named MP4 or the playlist. |
| RomHustlerCrawler · romhustler.org, romhustler.net | albums::rom checks offline notices, loads part pages, and emits guest URLs with name, size and part referrer. Without guest links it emits the overview. Java's RomHustler hoster stores the overview and part position to refresh downloads. |
| RozhlasCz · rozhlas.cz | media::radio reads player IDs, numbered tracks, data-player playlists and Dvojka MP3s. It omits MPD links and names HLS audio as m4a. No global request interval is installed. |
| RsHrbchn · hoerbuch.in, hoerbuch.us | canonical migrates to .us. links::books primes /wp/, resolves folders and follows protected links individually. CaptchaRequired replaces interactive form submission. No randomized user agent or retry sleeps. |
| RtlBe · rtl.be | media::rtl reads contentUrl or the getinfos XML fields for audio, video and manifests. |
| RuTubeRuDecrypter · rutube.ru, video.rutube.ru | media::rutube follows crawlSingleVideo's play/options endpoint with the private p value. Missing, blocked and live-only results return NotFound, Restricted and Unsupported. The output is a stream URL without RuTubeRu variant state, duration, expiry or size estimation. |
| RumbleCom · rumble.com | media::rumble resolves embedJS and reads ua lists, maps and single variants. RumbleComConfig defaults to ALL and MP4. It emits all MP4 heights if present, otherwise WebM and TAR/HLS links. Identical URLs collapse and Java archive extraction flags are unavailable. |
| SafegoCc · safego.cc | dispatch reads findFinalLink's Proceed to video button. Image and reCAPTCHA forms return CaptchaRequired. |
| SatdlCom · satdl.com | links::sat follows location.replace, the download page and window.location.href. Java's self-hosted fallback defaults off. |
| SaveTvDecrypter · save.tv | dispatch returns AccountRequired before api_decrypt_All or site_decrypt_All. No account logins, archive pagination, grouping changes or persistent telecast history. |
| ScnlogEu · scnlog.me, scnlog.eu, scnlog.life | canonical maps retired domains to .me. links::release checks feed, short-page and removal markers, extracts download links or music entries and applies the release title. |
| SeedrCcCrawler · seedr.cc | dispatch returns AccountRequired before SeedrCc.login and folder enumeration. No authenticated files, folder recursion or hashes. |
| Sex3ComCrawler · sex3.com | links::short emits the first redirect. Missing Location maps to NotFound. |
| SexComShortsCrawler · shorts.sex.com | dispatch rewrites the relative video path into the www.sex.com English shorts URL locally. |
| SextbNet · sextb.net | links::mirrors checks slug and regional restrictions, deduplicates mirror IDs, posts episode, filmId and pt, and reads player or player_enc using xorDecrypt's Base64 and UTF-16 key sequence. The response rotates pt and pk. VIP-only empty results return AccountRequired. |
| ShaHidMbcNetDecrypter · shahid.mbc.net, bluefishtv.com | dispatch checks unavailable products and paid access. Shahid needs an account. Public BlueFish legacy signed player requests and RTMPE require an external runtime and return Unsupported. |
| ShooshtimeComCrawler · shooshtime.com | links::short emits external redirects or the corrected hyphenated hoster URL. It can equal the input and requires hoster dispatch. |
| ShotzonCom · shotzon.com, enagato.com | links::shot decodes percent-encoded Base64 destinations. Short codes require the cut-urls.com AdLinkFly template and return Unsupported. |
| Sketchfab · sketchfab.com | albums::model requests embed data by hash and emits the osgjs/bin pair and allowed prefetched assets. |
| SkinsBe · wallpaper.skins.be | albums::wallpapers builds the wallpaper package and JPEG names for the same author and image ID. |
| SlidesliveCom · slideslive.com | albums::slides uses the player token and returns YouTube or Yoda HLS plus original PNGs from slide XML or JSON. Metadata requests are limited to slideslive.com and slideslivecdn.com. |
| SlusheComCrawler · slushe.com | albums::gallery deduplicates download button URLs and names the package from the slug. No Java package key. |

## Offline checks

A temporary Java Pattern harness read the annotation strings and expanded the domain lists and relative patterns from the Java sources. Case-insensitive full matches accepted all 40 positive inputs in tests.rs CASES across the 24 classes. All eight alternate forms also matched. Of eleven negative Rust cases, Java rejected ten and matched evilurlcut.com because its prefix can run into the domain name. Rust requires a domain boundary. The Rust java_patterns test checks these cases, aliases and idempotent link IDs. This is a custom URL comparison. Java decryptIt and the full application were not replayed.

The local and loopback tests call the public crawl function with synthetic inputs. They check account and challenge errors, redirects, typed limits and cancellation, link decoding, the rotating two-mirror POST sequence, package names, ROM parts, radio and RTL alternatives, Rumble defaults, RuTube private query forwarding, model assets, wallpaper resolutions, slide JSON fallback and gallery deduplication. No live traffic or personal state was used.
