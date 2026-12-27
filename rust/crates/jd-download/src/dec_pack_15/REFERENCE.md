# T–U crawler reference

Behavioral sources under `svn_trunk/src/jd/plugins/decrypter/`, each class's annotation or buildAnnotationUrls and decryptIt. JDownloader, Copyright (C) 2009 and 2014 JD-Team support@jdownloader.org, GNU GPL v3 or later, without warranty. See original headers and https://www.gnu.org/licenses/.

| Java class | Reference behavior and Rust entry point | Domains |
|---|---| --- |
| ThinfiCom | thinfi submits password or follows meta refresh | thinfi.com |
| ThingiverseCom | thing uses search cards, copies or zip_data files then images | thingiverse.com |
| ThirteenDlNet | short follows matching redirects up to five times | 13dl.net, 13dl.link, 13dl.to |
| ThreeCatCat | cat uses media.jsp, skips DASH, adds subtitles and thumbnail | 3cat.cat |
| ThreeQVideo | three_q uses config progressive sources and ThreeQVideoConfig default best only | playout.3qsdn.com |
| ThumbzillaCom | dispatch converts ph ID to German Pornhub watch URL | thumbzilla.com |
| Ti1caComDecrypter | html requires 500 characters and bottom-aligned file anchors | ti1ca.com |
| TinyCc | short rejects reserved paths and reads Location | tiny.cc |
| TistoryCom | html extracts image blocks and post title | tistory.com |
| TmExchangeCom | dispatch rewrites trackshow to trackgbx | tm-exchange.com |
| TopDocumentaryFilmsCom | html uses embedUrl and title | topdocumentaryfilms.com |
| TopkySk | topky groups player, social, image, HLS and audio links by slug | topky.sk, zoznam.sk |
| TortugacloudCom | dispatch resolves tg-c.cc via shorter API | tortugacloud.com, tg-c.cc |
| TrLink | short follows internal redirects, tr_link uses go2 and destination fallback | tr.link, ay.link, aylink.co |
| TrnTblMe | tumblr requests 50 audio posts per JSONP page | trntbl.me |
| TrnmxznCm | forum extracts external links, hoster TrinimixzoneCom.login is optional | trinimixzone.com |
| TubePerverzijaCom | tube prefers XtremestreamCo player links with referer, then iframes | tube.perverzija.com, pervtube.net |
| TvAdbCm | adobe reads watch embed and bridge sources | tv.adobe.com |
| TvShowsClub | shows decodes script and nested Base64 links before season anchors | tvshows.club, tvshows.show, tvshows.me, tvshows.ac |
| TvnowDe | tvnow uses hoster TvnowDe v3 format lookup and pages of 100 movies | tvnow.de, tvnow.at, tvnow.ch |
| TwntnMmbrsCm | TwentyOneMembersCom.login precedes video and photo variants | 21members.com |
| TwoRe | html extracts download-link | two.re |
| UbUniKoelnDe | library checks rights and numbers compound pages | ub.uni-koeln.de |
| UdemyComDecrypter | UdemyCom.login precedes subscriber curriculum and supplementary assets | udemy.com |

## Offline checks

A custom OpenJDK 21 check used the annotations and generated URL templates from the 24 source files above. The generated expressions used the quoted domain alternatives from each getPluginDomains list. Pattern.CASE_INSENSITIVE with Matcher.matches accepted all 35 URLs in tests.rs CASES and rejected all 14 negative cases in java_patterns across 26 expressions. This checks URL classification only. The Java plugins did not execute against the HTTP fixtures.

The Rust tests call dec_pack_15::crawl directly. The loopback child points JD_DEC_PACK_15_BASE_URL at an ephemeral local port. Its synthetic responses cover short links, form encoding, gated and offline pages, Thingiverse webpack discovery and POST search, albums, players, compound scans, JSONP, nested Base64, source quality, subtitles and TVNow seasons. The 100-episode fixture tests page and item limits and a failed second page. No live or application registry replay was performed.

## Scope and differences

- routes.rs implements site_host, canonical and link_id. The 36 names include TortugacloudCom's declared tortugacloud.com API host. Only tg-c.cc routes to it. The list uses base domains for variable or optional subdomains. Canonical IDs use HTTPS and omit fragments. The HTTP-only TrnTblMe pattern also accepts its HTTPS canonical form. Inputs with credentials or nondefault ports are rejected. Requests use HTTPS within the selected family or its named API, with bounded redirects and the hostweb body limit of 4 MiB. The library plugin used 8 MiB.
- Entry holds HTTP links and sanitized package, subdirectory, filename and referer fields. Java hoster schemes, comments, availability flags, variant selection and plugin-specific properties are unavailable. Tumblr audio uses the direct media URL instead of a synthetic post. Xtremestream titles use package metadata. The shared output deduplicates URLs.
- Udemy and 21members return AccountRequired before their login-dependent calls. Public Trinimixzone posts can return external links. Gated posts report AccountRequired without submitting a thank action or running Java's downstream hoster filter. Thinfi uses one supplied password and reports PasswordRequired on failure. Turnstile and recognized CAPTCHA forms report CaptchaRequired. Restricted library pages return Restricted and missing pages return NotFound.
- network.rs restricts bearer GETs to numeric things and copies paths on www.thingiverse.com with redirects disabled, following the hosts_wave4_a network adapter because transport::validate_provider_headers excludes Authorization. Thingiverse uses the site's public client bundle per crawl with a bounded chunk search and Java's fallback chunk. It keeps the bearer header on the API request only. Search POSTs stay on the page origin. No cached login or browser challenge handling is provided.
- ThreeQVideo selects the first maximum progressive quality. Live streams return Unsupported. TVNow returns ordinary HTTPS episode and movie URLs from listings. Deep links, single-episode inputs, missing format information and links needing the tvnowdecrypted hoster fallback return Unsupported. A single usable listing item uses its episode URL to avoid returning the container itself. Playback, DRM and media processing are outside this pack.
