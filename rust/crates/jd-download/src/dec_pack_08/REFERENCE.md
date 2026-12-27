# J–M crawler references

The Java entry points are `svn_trunk/src/jd/plugins/decrypter/<class>.java`, principally `@DecrypterPlugin`, `getPluginDomains`, `getAnnotationUrls` and `decryptIt`. The Rust entry point is `rust/crates/jd-download/src/dec_pack_08.rs::crawl`. The table records the reference behavior and the corresponding standalone implementation. No provider registration, hoster, queue or command line changes are included.

| Java class | Rust path and behavior |
| --- | --- |
| JoyReactor | `pages::joy` collects post images and lazy sources, adds paired WebM/MP4 paths and retains the referer. An image iframe is a fallback. Java also checks whether an installed plugin accepts it. |
| JulesjordanComDecrypter | `run` returns `AccountRequired`. Java hands anonymous URLs back to its hoster and uses a logged-in session for ZIPs, quality selection and device activation. |
| JumpshareComCrawler | `links::short` hands off jmp.sh redirects. `collections::jump` reads folder titles and file metadata, retains the bucket root for child folders, deduplicates IDs and requests more pages at 100 new items. Java's cache timestamp and separate content URL are omitted. Locked folders require a password. |
| KatholischDe | `pages::extract` extracts the page title and HLS master URL. |
| KeepshieldOrg | `links::keep` submits the timer form and reads allLinks JSON or data-check-url links. Password and CAPTCHA forms stop with typed errors. |
| KhinsiderComCrawler | `pages::music` emits track pages, cover art, per-track downloads and size metadata. The official album path requires an account. |
| KinosTo | `kino::crawl` and `mirrors` process the clone sites' season and episode lists and AJAX mirror JSON. Redirect challenges return `CaptchaRequired`. |
| KinoxTo | Same series flow. `kino::movie` parses data-link and download iframes, excludes ads and uses trailers only as fallback. No user-specified host priority or transient AJAX retry. |
| KndGrlsCom | `pages::kind` handles gallery lists, removes the thumbnail path component, pads single-digit filenames and extracts video URLs. |
| LeechpubComCrawler | `run` returns `AccountRequired` before any request, as the Java hoster login is mandatory. Domains come from `hoster/LeechpubCom.getPluginDomains`. |
| LeitupCom | `links::short` follows recognized redirects and emits external destinations or a text input placeholder. |
| LewdWebNet | `collections::forum` collects attachment names and external links by page. Ends on missing or repeated content. No logged-in session. |
| LezlezlezCom | `links::lez` converts the FLV query filename to a vidz MP4 URL and filename without HTTP. |
| Lhtranslation | `collections::manga` posts for chapter URLs and numbers images with chapter-based names and a JPG fallback. |
| LibGenCrawler | `collections::library`, `library_api` and `book` implement series, edition, file, MD5, direct and HTML paths. File metadata follows `hoster/LibGenInfo.parseFileInfoAPI`. No Java hoster binding, internal book ID property or connection filename/size for direct binary responses. |
| LinkCrawlerDeepHelper | Empty annotation URL. Deprecated `decryptIt` always throws. No public domain or catch-all route. The separate deep inspector's authentication, cookies and source-job retries depend on Java crawler state outside this API. |
| LinkinporkCom | `pages::extract` reads the download button or detects a refresh to an offline page. |
| LinkspyCc | `links::short` and `decoded` support a Base64 suffix, redirects and skipButton payloads. Only HTTP(S) results are accepted. |
| LiteapksComCrawler | `pages::lite` follows the download overview, rejects stale placeholders and assigns numbered APK names and matched sizes. |
| LiveMeCom | `run` returns `Unsupported`. Production Java rejects the request before the debug-only API code with placeholder signing and session fields. |
| LiveMixtapesComDecrypter | `links::short` handles the short domain. `media::tape` fetches Next.js data, emits a ZIP and numbered anonymous MP4 tracks, and estimates sizes at 256 and 96 kbit/s respectively. No premium MP3 session. |
| LiveStreamCom | `media::stream` reads the account and event IDs and pages through groups of 50 using the last video ID. Preserves Java's double slash before videos. |
| LnkTNt | `pages::extract` reads iframe destinations and the Spanish offline marker. |
| LockmyLink | `links::lock` polls the AJAX endpoint within the page limit, unescapes links and reports click challenges. |
| MagentamusikDe | `media::magenta` resolves slug or embedded IDs, fetches the player API and reads HLS sources from media packages. VR is a fallback per `MagentamusikDeConfig.isCrawlVR`. External package hosts outside the page scope return `Unsupported`. |
| MajorgeeksComCrawler | `pages::geeks` checks software markers, reads sizes and variants, skips unlabeled first links and keeps one mirror for mirror-only results. |

## Routing and boundaries

`routes.rs::sites!` is the complete domain list. The 166 unique domains include 5 Kinos aliases and 108 Kinox domains generated from kinox, kinoy and kinoz across 37 suffixes after the clone exclusions. The downloads prefix is mandatory on khinsider.com. The forum host is exact. wcps.t-online.de is a Magenta API endpoint only. Canonical IDs use HTTPS, remove fragments and apply the Java dead-domain rewrites to kinox.fast and libgen.li. Full path and query matching avoids taking over child downloads. The network scope permits HTTPS without credentials or custom ports. `JD_DEC_PACK_08_BASE_URL` takes a decimal loopback port as required by `hostweb::Net`.

The standalone API emits HTTP(S) entries and sanitized package and directory names. It cannot express Java plugin properties, verified-size distinctions, inherited parent folders or logged-in hoster sessions. Password challenges are surfaced without submitting passwords. No CAPTCHA solving. HLS master URLs are handed off for media processing per ADR 0004. Network pagination is bounded, cancellation takes precedence, and later errors can accompany partial results.

## Offline comparison

A temporary OpenJDK 21 harness compiled the Java annotation literals and extracted domain and URL builder methods with `Plugin.buildHostsPatternPart`. It used the hoster's domain method for Leechpub. Java case-insensitive full matches accepted all 27 HTTPS inputs in `tests.rs::CASES` and the helper annotation had an empty URL. Substituting the domain list into fixture paths produced a match for each of 166 hosts. All 13 negative fixtures were rejected by Java. `annotations_and_aliases` checks those paths in Rust, canonicalization and all domain entries. `non_containers_and_helper` checks exclusions. This is a custom routing comparison. Extraction uses synthetic `Api` responses and a loopback TCP server exercising the public entry point. No full Java plugin runtime, live provider, downstream download or application replay was exercised.

## Attribution

jDownloader - Downloadmanager
Copyright (C) 2009 JD-Team support@jdownloader.org
Copyright (C) 2013 JD-Team support@jdownloader.org

This program is free software. You can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY, without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details.

You should have received a copy of the GNU General Public License along with this program. If not, see <https://www.gnu.org/licenses/>.
