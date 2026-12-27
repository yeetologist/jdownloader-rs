# D–F crawler references

The 26 classes below live in `svn_trunk/src/jd/plugins/decrypter/`. Their annotations and `buildAnnotationUrls` feed the patterns in `routes.rs`. The pack lists 86 unique declared domains, including both FEmbed groups. Dynamic eBay country suffixes and Exposure subdomains are matched separately.

Java references carry JD-Team copyright © 2009, 2012, 2013 (support@jdownloader.org), GPL version 3 or later, without warranty. EmuParadise credits raztoki. The original notices remain in the mirror.

| Java entry points (`decryptIt` unless indicated) | Rust implementation and behavior |
| --- | --- |
| DwCom, EightMusesComDecrypter, EbibliotecaOrg, EmulatorgamesNet, FestivalOhneBandsDe | `pages.rs` uses HLS before player sources, single-page forums by default, unload links, the ROM prompt and nonce-bearing grid requests. DW's fallback uses Java's capture index 1, the media kind. |
| DwnldNet, FcLc, EfuktComDecrypter | `Pack::short` returns redirect targets and surfaces CAPTCHA gates. `html.rs` handles inline galleries. |
| Ebay, Etsy, EliteBabesCom, ExposureCo, EpubbooksComCrawler, ErtkiOg, FakkuNet, FbjavNet | `html.rs` selects maximum-height eBay images, listing media, numbered assets, book formats, encoded targets, public thumbnails and cover images. |
| EmuParadiseMe, EmuParadiseMeCrawler | `Pack::roms` uses the current hoster's TYPE_ROM, TYPE_ROM_OLD and TYPE_DOWNLOAD, then category and direct links. |
| EightTracksCom, EmbedyCc, FEmbedDecrypter | `pages.rs` and `api.rs` read play sessions, track listings, response/1/files and source labels. FEmbedComConfig defaults to BEST. |
| EroScriptsCom, EroScriptsComCrawler | `Pack::topic` uses the current post stream, missing IDs in batches of 20 and first-post images. HTML fallback shares the link filter. |
| FexNet, FexNetCrawler, hoster/FexNet.getFreshAuthToken | `Pack::fex` uses a per-crawl anonymous token, optional share authentication, 500-child pages and fragment subfolders. |
| FantasymassageCom.getUserLogin | `Pack::collect` reports AccountRequired because Options supplies no account. |

## Offline comparison

A temporary Java harness compiled the original plugins and matched all 25 positive inputs from `tests.rs::routes_and_guards` with the annotation regexes of 24 classes. The older EmuParadiseMe and EroScriptsCom classes failed compilation against removed host APIs including TYPE_SEMICOLON_DOWNLOAD and FETCH_IMAGES. Their Crawler replacements compiled.

A second custom check passed the 12 synthetic `listing_extractors` bodies to Java's original decryptIt through a loopback Browser. Eleven produced the same single URL path after stripping DirectHTTP and loopback prefixes. EightTracksCom instead emitted a random 8tracksdecrypted host handle. FakkuNet rejected the titleless variant as ERROR_PLUGIN_DEFECT, mapped to Protocol in `fakku_title_required`. The remaining request sequences and errors have Rust fixture coverage only. No live tests, provider registration, full application replay or rust-anything parity gate.

## Remaining differences

The shared Entry cannot carry JVM host properties or an authenticated session. The pack returns ordinary URLs, including public track pages or available streams, and the existing Fex host URLs. Protected and nested Fex downloads still depend on downstream support for the password, token and parent path. Subscription pages require an account. No arbitrary remote JavaScript runs for Fbjav's dtl decoder, which returns Unsupported alongside any thumbnail. FC countdown and interactive forms, FEmbed's secondary form fallback, custom quality preferences, legacy EroScripts smart grouping and 8tracks host playback state are incomplete. HTTPS and bounded traversal use the shared Rust transport. No code outside this pack registers its routes.
