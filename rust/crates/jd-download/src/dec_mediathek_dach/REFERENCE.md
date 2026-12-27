# Public Mediathek reference

Read-only sources under svn_trunk/src/jd/plugins/decrypter, JDownloader, Copyright (C) 2008–2009 JD-Team support@jdownloader.org, GPL-3.0-or-later where marked. See each Java source for its notice.

* ARDMediathekCrawler and Ardmediathek use documentId, programme teaser, widget gridlist and item mediaCollection. ArdmediathekEmbed converts SWR crid identifiers to unpadded player IDs. ArdMediathekRedirector and ZDFMediathekShorturls, ZDFMediathekShorturlsKurzZdf and ZDFMediathekShorturlsMaithinkx return the first Location.
* ArdaudiothekDe.crawlShow and buildEpisodeLink request 24 nodes per cursor and prefer download audio before bitrate. BrDeMediathekCrawler.decryptIt starts at page 1 with 24 episodes or reads og:audio.
* ArteMediathekV3.crawlProgram and crawlVideo use OPA availability and mainVideo, player v2 streams and EMAC season playlists. GermanTVChannelMediathek reads JSON-LD contentUrl. KikaDeCrawler requests metadata, page title and progressive assets plus webvttUrl.
* ZDFMediathekDecrypter.crawlZdfVideoViaPtmdTemplate and processZdfStreams use android_native_5 and zdf_pd_download_1 for tracks and captions.
* ORFMediathekDecrypter reads data-jsb playlists. OrfAt.crawlOrfmediathekNew resolves Nuxt encrypted_id through the v4.3 public episode endpoint. Radio uses audioapi enclosures and progressive URLs. AtvAt reads initial_video and playlist parts.

## Offline evidence and scope

A custom javac harness in a temporary directory compiled 15 unchanged classes and used their annotation URLs or getAnnotationUrls with Java Pattern. All 35 positive inputs in tests::routes matched, including tvthek.orf.at through OrfAt. Compiling ORFMediathekDecrypter itself failed on 12 references to missing host constants including HTTP_STREAM and HDS_STREAM. Its annotation was also checked separately as source text.

With a loopback Browser, unchanged decryptIt methods returned the following results for the same inputs used by tests::redirects and tests::java_single_episode_and_local_tv.

* ArdMediathekRedirector returned https://www.zdf.de/film for /abc. The Rust short function stops at Location.
* GermanTVChannelMediathek returned Film.mp4 for the JSON-LD contentUrl https://cdn.test/a.mp4. Rust pages::embedded emits the HTTP URL without Java's directhttp wrapper.
* ArdaudiothekDe chose the 128 kbps download over the 320 kbps stream. Rust audio::ard and episode also return https://cdn.test/x.mp3, X.mp3, 32000 bytes and package Show.

Remaining tests replay synthetic hostweb responses through run. These are custom checks. No live requests, application registration, transfer tests or full Java parity gate. URLs are normalized to HTTPS, fragments removed, and credentials and nonstandard ports rejected. Both DRM and geo restrictions map to Restricted. Limits bound collection pages and unique output entries. Per ADR 0004 the pack returns manifest URLs for downstream media processing. It does not probe HLS encryption, implement Java quality and language preferences or reproduce every filename template. Authenticated playback, embedded Java API credentials, legacy player fallbacks and live API availability remain unverified. Only page-provided ZDF tokens are used. Registration and handoff edits are outside this pack.
