# Video profile crawler references

Reference sources are under `svn_trunk/src/jd/plugins/decrypter/` unless marked hoster. JD-Team, support@jdownloader.org, copyright 2009, 2012 (MotherLessComCrawler) and 2013 (XHamsterGallery), GPL version 3 or later, without warranty. Rule34VideoPlaylist has no separate file header. The Rust crate retains GPL-3.0-or-later.

| Java entry points and behavior | Rust implementation |
| --- | --- |
| PornHubComVideoCrawler.decryptIt, crawlModelOrPornstar, crawlAllVideosOfAUser, crawlAllVideosOfAPlaylist and PornHubComGallery.decryptIt select sections, view keys, GIFs, albums, photo IDs and next pages | listing.rs listing, pornhub_next and title, media.rs hub and sources |
| XHamsterGallery.crawlPagination, crawlProfileViaMoreVideosLink and crawlPhotoGallery read initials, page counts, uploader and numbered photos. XhamsterShorturls.decryptIt returns the first redirect | media.rs hamster, listing.rs more_videos and gallery_title, dec_video_profiles.rs short |
| XvideosComProfile posts quickies and channel pages. SpankBangComCrawler.findQualities reads stream data or posts a stream key. PornflipComCrawler uses hoster PornflipCom.getQualities | api.rs video_pages, media.rs spankbang and sources |
| EPornerComGallery uses photo pages by default. MotherLessComCrawler.crawlPage sets favorites folders. PorntrexComCrawler and Rule34VideoPlaylist.crawlPlaylist use distinct async block identifiers | media.rs eporner, motherless and extract, listing.rs block |
| PornboxComCrawler reads contents and the highest bitrate trailer. ManyvidsComCrawler paginates store data and reads public video metadata and available previews | api.rs pornbox, manyvids and many_video |
| MissavComCrawler emits the English watch URL and external links. FilemoonSxCrawler and VoeSxCrawler retain host links and collect captions. VOE also enumerates folder IDs | media.rs extract, tracks and unpack_tracks |

## Offline comparison

Custom temporary Java harness with unmodified plugin classes. The annotation URL patterns accepted the corresponding synthetic input from tests.rs for each of the 16 classes, including the Filemoon four-letter prefix and VOE folder. The distinct Java domain count was 217, including delegated lists from hoster EPornerCom, PorntrexCom, PornboxCom and Rule34videoCom. domains.rs and links.rs also recognize the variable numbered XHamster pattern outside the finite list.

Two original decryptIt calls used an isolated loopback Browser. XhamsterShorturls on `xh.video/a/Xy` returned `https://xhamster.com/videos/test` without following it. Rule34VideoPlaylist on `rule34video.com/playlists/7/show/` with `from:02` emitted `/video/1/one` then `/video/2/two` under Test. The Rust fixture tests exercise the same redirect and playlist paths. Entry requires absolute URLs, so relative items are resolved against the page. Other extraction cases are synthetic Rust checks only.

## Limits

Anonymous sessions only. No Java account store, purchase flow, password prompts, configured quality filters, player execution or audio probing. Host-bound videos and captions use HTTP entries in place of Java plugin properties. The caller must dispatch those entries to the appropriate host handler. AJAX cache timestamps are omitted. Requests and unique results are bounded by Options, and a later failure preserves earlier items with a partial error. No live tests, full application replay, provider registration or CLI changes. Exact parity for additional URL suffixes, page layouts, signed streams and authenticated responses remains unverified.
