# Wave 8 A

Behavioral references in svn_trunk/src/jd/plugins/hoster, copyright (C) 2009, 2010, 2012, 2017 JD-Team support@jdownloader.org. GNU GPL version 3 or later, without warranty.

HostPlugin, getAnnotationUrls, correctDownloadLink and getLinkID guide links.rs. PluginForHost.getLinkID uses the corrected URL by default. The explicit ID column lists the exceptions. Expected requestFileInformation and handleFree paths for pages.rs and media.rs follow.

| Java class | Domains | Explicit ID | Anonymous behavior |
|---|---|---|---|
| BadJoJoCom | badjojo.com | www. or URL | title or h1, media FLV, unavailable image or off-pattern redirect offline |
| VolafileIo | volafile.org, volafile.io | | title or URL leaf, allow-download cookie, one chunk |
| TmzCom | tmz.com | video slug | mobile to www, VideoURL or JSON contentUrl |
| TookapicCom | tookapic.com | | stock or bare photo, second zoom URL, 500 offline |
| XXXAPornCom | xxxaporndecrypted.com, xxxaporn.com | | corrected page or media embed XML, MP4 without resume |
| GivemegayCom | givemegay.com | | gallery cookies, show_download_link JSON size and URL |
| TubousCom | tubous.com | | normal or embeds video src, failed probe delays download |
| VideosSapo | videos.sapo.pt, videos.sapo.cv, videos.sapo.ao, videos.sapo.mz, videos.sapo.tl | | private or error page offline, RSS videoFile |
| YounowCom | younowdecrypted.com, younow.com | | broadcast API, private 247, unavailable replay offline, HLS |
| Mp4playerSite | mp4player.site, streamembed.com | v | og:title, missing video marker, HLS |
| SigmatvCom | sigmatv.com | | episode title, MP4 or Flash, geo restriction |
| MediasetplayMediasetIt | mediasetplay.mediaset.it, mediasetinfinity.mediaset.it | FD code | theplatform feed title, split DASH unsupported |
| PalcomixCom | palcomix.com | | gallery image or padded page fallback, no resume |
| XbooruCom | xbooru.com | | post ID and title, image or img subdomain, no resume |
| JavynowCom | javynow.com | player or video ID | deleted marker, title, packed HLS |
| TempSh | temp.sh | first segment | leaf name, table size, 500 offline, download form without resume |

## Offline comparison and scope

A temporary Java harness evaluated the original annotation expressions, including the three generated expressions with Plugin.buildHostsPatternPart, using Pattern.CASE_INSENSITIVE and Matcher.find. All 17 examples in tests.rs CASES matched with the Java input forms restored. Java uses HTTP for XXXAPorn, Givemegay and SAPO, plus the decrypted hostnames for YouNow and the normal XXXAPorn page. BadJoJoCom.getFID calls Regex.getMatch(0), which reads group one, the optional www. prefix. As a result all www links share badjojo.com://www. and bare links fall back to their URL. This collision is retained for parity.

Rust accepts the corrected URLs too, normalizes HTTP to HTTPS, drops fragments and unrelated queries, and confines requests and redirects to related hosts. Legacy HTTP-only servers and unlisted CDNs may fail. The hostweb API uses bounded GET probes in place of HEAD for BadJoJo, Tubous, Sigma, Palcomix and Xbooru. The standalone Info type has no comment or offline property. The module does not persist direct links, enforce global request pacing or implement account sessions. HLS and split DASH downloads return Unsupported after metadata checks. JavyNow detects packed script markers without executing remote JavaScript or making the redundant preliminary page request. The SAPO RSS fallback uses the feed timestamp and requires JD_SAPO_PLAYBACK_PREFIX to avoid embedding a service credential. Without it, only the explicit videoFile path is available.

The synthetic tests use the production hostweb transport redirected to a fresh loopback listener. They check canonical URL and ID, metadata, offline status, stream rejection, full downloads and byte ranges for all 12 direct plugins, including range suppression for non-resumable downloads. Java network replay, live hosts and application dispatch remain unverified.
