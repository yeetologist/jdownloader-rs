# Streaming crawler reference

Behavioral references under svn_trunk/src/jd/plugins/decrypter, entry point decryptIt. Copyright (C) 2009, 2013, 2015 JD-Team support@jdownloader.org. GPL version 3 or later, without warranty.

* LixstreamComFolder uses hoster/LixstreamCom.getPluginDomains, getAPIBase and parseFileInfo, then a 20-file update_time/id cursor. BitchuteComChannel posts batches of ten and distinguishes geographic and community blocks.
* AparatCom and AparatComCrawler share VideoShow and playlist APIs. AparatComConfig defaults to BEST. ImdbCom and ImdbComCrawler use numbered gallery pages. The newer crawler promotes bare title/name paths to videogallery and uses hoster/ImDbCom.TYPE_VIDEO, TYPE_PHOTO and getFID.
* AppleTrailer reads FilmId feeds or store movieClips. BrightcoveDecrypter has an empty URL annotation and reads embedded experienceJSON renditions or playback sources.
* BbcComDecrypter.generateInternalVideoURL feeds BbcComiPlayerCrawler via bbc.iplayer. The media selector retries selectionunavailable with pc. SrfChCrawler uses byUrn and chapterList. RaiplayItCrawler follows seasons, cards, schedules and relinker output 56.
* FrancetelevisionsCom emits legacy hoster IDs. FrancetelevisionsFrCrawler prioritizes iframe embeds and reports geo or DRM for replay IDs. RtbfBeDecrypter separates category links and embed qualities. FlimmitComCrawler.login requires premium before any request.

## Offline checks and remaining differences

A custom Java harness compiled the unmodified sources in this checkout and evaluated their annotations or getAnnotationUrls against the corresponding cases in tests::java_routes. Fourteen accepted their sample, and Brightcove rejected brightcove.com/1. Flimmit could not compile because AccountController lacks getAllAccounts(String). Its anonymous AccountRequired result follows the source. The Rust Options type supplies no authenticated account, so the series and subscriber video paths are unavailable.

Two original decryptIt calls used a Browser redirected to an isolated loopback server. For old.bitchute.com/channel/ABC with channel name A &amp; B and video xy named Film, BitchuteComChannel and catalogs::channel returned https://www.bitchute.com/video/xy, Film.mp4, package A & B. For france.tv/a.html with an iframe data-src of https://media.test/embed, FrancetelevisionsFrCrawler and broadcasters::france returned that URL.

The other tests replay synthetic responses through dec_streaming_media::run. No live traffic, provider registration, download or full application replay. The pack returns HTTP media and manifest URLs for downstream handling under ADR 0004. It does not expand HLS masters, sign CDN URLs, or reproduce all quality preferences, historical Apple layouts, BBC metadata formats, Rai legacy archives or temporary-error retries. Legacy France IDs use the hoster API directly because the Java-only synthetic host has no Rust handler. Geographic blocks map to Restricted and DRM to Unsupported. Scope checks require HTTPS during crawling, and completed entries survive later page failures.
