# Audio and video crawler reference

Read-only sources in svn_trunk/src/jd/plugins/decrypter (JD-Team, GNU GPL v3 or later where indicated in the source headers). The matching hoster classes supply domain lists, API headers and defaults. The following are source observations before implementation.

* SoundCloudComDecrypter and SoundCloudComDecrypterShorturls resolve tracks, sets and streams via permalink_url and next_href, or follow snd.sc redirects. BandCampComDecrypter reads data-tralbum.trackinfo, profile music links and weekly shows.
* MixCloudComCrawler reads feed or GraphQL user.uploads.edges and cursor. JamendoComCrawler and hoster/JamendoCom use signed /api requests, artist albums and singles, playlist tracks and user favorites. AudioMackComDecrypter reads results.tracks and uploader slugs.
* VimeoComDecrypter reads clip_ IDs, showcase clips and paging. VimeoComDecrypterPlay takes s before the underscore. VimeoProComDecrypter follows portfolio pages and player frames.
* DailyMotionComDecrypter and DailyMotionComDecrypterV2 share annotation paths. The former reads user list, collection videos.edges and player metadata. TwitchTvDecrypt normalizes legacy VODs and clips and reads channel videos.
* TiktokComCrawler follows short links, parses website state and handles user, tag and music listings. RedgifsComCrawler and RedgifsComProfile use users/search, niches and gallery gifs with pages.
* BilibiliComDecrypter reads __INITIAL_STATE__ videoData.pages or mediaInfo.episodes and respects p. NicoVideoJpPlaylist reads MylistGroup.preloadSingle and escaped watch URLs. CoubComDecrypter pages channel timelines by total_pages, selecting Coub::Simple.

## Offline verification and limits

Custom Java check in an isolated home directory compiled all 18 original classes and ran their annotation patterns against the corresponding positive URLs in tests.rs. RedgifsComProfile accepted www.redgifs.com/users/me and rejected the v3 host, which RedgifsComCrawler accepted. Both Java and routes.rs reject Coub view and embed paths. VimeoComDecrypterPlay.getVideoidFromURL and routes::canonical selected 123 from /play/555?s=123_1_abc. The on.soundcloud.com alias is an explicit extension.

Unmodified decryptIt methods ran with a loopback Browser. NicoVideoJpPlaylist returned /watch/sm45 with package “A & B” from the escaped link in tests::bilibili_and_nico. CoubComDecrypter returned /view/x as x.mp4 in package “name” and skipped a non-simple post. video::nico and video::coub matched these fields. The shared Rust output also deduplicates repeated URLs and preserves completed items on later errors.

Other checks use synthetic hostweb responses through dec_audio_video::run. No live, registration, download or full Java parity check. Per ADR 0004, individual media pages remain eligible for external extraction. The pack uses public page data for Audiomack without the Java OAuth credentials, omits authenticated sessions, device emulation and password submission, and does not reproduce every quality preference or private API fallback. Profile album links can require a second crawl. Legacy Twitch and mobile TikTok endpoints may require additional client configuration. Caller registration is outside this change.
