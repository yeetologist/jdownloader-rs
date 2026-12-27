# Decrypter pack 01

The read-only references are the annotations, domain lists and `decryptIt` methods in `svn_trunk/src/jd/plugins/decrypter/`. Copyright (C) 2009, 2013, 2014, 2015 JD-Team support@jdownloader.org. GNU GPL version 3 or later where indicated in source headers. AppFrameIo and BentBoxCoCrawler have no individual license header.

## Source behavior and Rust paths

* `routes.rs` groups the URLs of 26 classes under 24 handlers. Shared hoster lists come from AkwamCc, AnimeUltimeNet, BadoinkvrCom, BangCom, BatoTo and BdsmlrCom. The 133 names include the Bangbros annotation names and literal member hosts. The network allowlist also covers API endpoints.
* `media.rs` follows AbcNtAu audio segments, episodes and video renditions, AlphatvGr year and episode lists, AnimeFrenzy mirror IDs, AppFrameIo shared review assets, AreenaYleFi direct and player metadata, and AudionowDe podcast paging.
* `html.rs` follows AkwamCcCrawler episode and download anchors, AmateurGaloreNet redirects and embeds, AniLinkzCom series pages and encoded sources, AnimeUltimeNetCrawler info paths, ArchivebateComCrawler player priority, AvThNet host links, AventertainmentsComCrawler samples and galleries, and AvxHmeWCrawler releases. AllySh and AvaxHome external redirects are returned without fetching their targets. AbdlSt and AdultdbIo stop at interactive challenges.
* `social.rs` follows AdultempireComCrawler trailer verification and scene previews, BangComCrawler DVD links and video metadata, BangbrosComCrawler guest trailers, BatoToCrawler and BatoToCrawlerV3 image props and chapter links, BatoToCrawlerV2 chapter image lists and BdsmlrComCrawler blog activity, posts and uploads.
* `dec_pack_01.rs::run` maps member-only Bangbros links and BentBoxCoCrawler's guest exit to AccountRequired. BadoinkvrComCrawler uses empty Java extraction patterns. Its account fallback follows the requested guest policy.

## Custom offline checks

A Java harness evaluated the source URL expressions against the 26 positive URLs in `tests::routes_and_rejections`. All matched. Compiling the original classes separately confirmed 25 matches via annotations or `getAnnotationUrls`. BatoToCrawler.java line 139 passes a String to an API requiring URL, so V1 had only the expression check.

Unmodified Java `decryptIt` with a loopback Browser and Rust replay both returned Episode.mp3, 123 bytes, package Episode for the synthetic ABC audio episode. AnimeUltime returned /info-0-1/3/abc and abc.mp4 in both implementations. Other extraction checks use synthetic Rust responses through `run`. Public `crawl` checks cover cancellation and zero limits.

## Limits

No live or full application replay. Registration is outside this pack. Requests use HTTPS. Shared output deduplicates URLs, sanitizes names, uses package titles as subdirectories and retains partial results. The API has no account session or interactive solver. HLS master URLs are passed on for media handling under ADR 0004. Java host-plugin properties, preference-dependent quality selection, obsolete Flash providers, encrypted Bato V2 parameters and authenticated flows are not reproduced. V2 uses the direct list per the Java note dated 2024-04-23. RTL's published script and persisted query may change.
