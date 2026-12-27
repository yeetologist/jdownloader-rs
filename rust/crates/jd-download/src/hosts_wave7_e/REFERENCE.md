# Wave 7 E host contracts

Reference read before implementation. Paths below are relative to svn_trunk/src/jd/plugins/hoster, with the Java class name identifying the source file. The reference methods are correctDownloadLink, getLinkID, requestFileInformation and handleFree. PluginForHost.getLinkID defaults to the corrected URL unless explicitly assigned. JD-Team support@jdownloader.org, copyright 2009, 2010, 2012, GPL v3 or later where indicated in the original headers. OneXCom has no individual license header.

| Java | Site or input | Offline fixture and expected behavior |
|---|---|---|
| OneXCom | 1x.com | photo/1, ID 1x.com/1, title and matching image extension, single non-resuming GET |
| OrgasmCom | orgasm.com | encoded movie ID normalized to www movies query, FLV title, RTMP unsupported |
| ThreeADiskCom | 3adisk.com | down_3.shtml, downtb name and size, mypane.aspx, no resume |
| HightailCom | yousenditdecrypted.com → hightail.com | missing properties mean offline. HighTailComDecrypter.getSessionID seeds spaces cookie for space/file/version download |
| SendFileSu | sendfile.su | numeric ID, Russian name and byte count, server_id and XHR token, three chunks |
| TurkcealtyaziOrg | turkcealtyazi.org | sub/6, portalust or slug plus rar, submit down.php form |
| FourPlayersDe | 4players.de | download_info, numeric ID, infoval and start_now, one chunk |
| MathworksCom | www or country subdomain of mathworks.com | videos slug and number, Brightcove HTTP |
| SternDe | stern.de | article or videoembed, Brightcove HTTP |
| FileBigNet | filebig.net | files token ID, exact bytes, hidden t, no resume |
| UaFileCom | uafile.com | numeric ID, language cookies, Russian labels and download2, one chunk |
| HornOxeCom | subdomain of hornoxedecrypted.com → hornoxe.com | direct GET probe with up to four attempts, one chunk |
| FilmBildDe | bild.de video pages, plugin film.bild.de | numeric link part, _videoJSON title and headline, MP4 |
| InboxLv | files.inbox.lv | ticket or shared/file hex ID, title and abbreviated size, two chunks, one hour parallel limit |
| PrzeklejOrg | przeklej.org → easypaste.org | English page, optional JS redirect and free code, SMS-only requires account, no resume |
| ReverBnationComHoster | reverbnation.com | song ID, PRIMARY_SONG artist and title concatenation, duration times bitrate times 128, one chunk |

Both Brightcove sites use ../decrypter/BrightcoveDecrypter.findBESTBrightcoveEdgeContainerAuto, getPolicyKey and BrightcoveEdgeContainer.setInformationOnDownloadLink. Select the largest progressive HTTP video, with publication date, publisher, resolution and codec in the filename and quality-specific ID after resolution.

## Rust behavior and limits

- The standalone entry points in hosts_wave7_e.rs use links.rs for URL identity, pages.rs for file pages and media.rs for video, audio and Hightail. Info is the metadata result. File::resolve resolves a transfer, File::get carries caller range headers for resumable files, and open_range accepts inclusive byte offsets. The module has no provider, collection, scheduler or CLI registration.
- Like hosts_wave6_f, input HTTP is accepted but normalized to HTTPS, including the old HTTP-only SendFile and Turkcealtyazi patterns. URL-based IDs use that normalized URL. Synthetic Hightail and HornOxe inputs also accept the corrected host for a canonical round trip. Redirects are bounded and checked against per-site host lists, so HTTP-only endpoints and unlisted external CDNs can fail. No automatic challenge handling, accounts, RTMP, HLS or DASH. Stream-only results return Unsupported.
- Hightail::info and Hightail::resolve accept explicit decrypter properties. The placeholder URL alone returns NotFound and no folder crawl occurs. File::hornoxe accepts the decrypter filename and HTTPS page referrer. URL-only HornOxe uses the URL leaf and direct URL referrer. Probe failures are typed errors because Info has no Java UNCHECKED state. The adapter retries network and protocol failures and respects explicit wait errors.
- FilmBild probes via a checked GET because hostweb::Api has no HEAD. SendFile exposes the MD5 value as metadata. The adapter streams responses and leaves digest verification to the caller. Brightcove uses the URL as its preflight ID before the playback response assigns a quality ID. Comments, thumbnail variants and Java persistent link properties are outside the standalone API.
- tests.rs uses a fresh child process and ephemeral loopback HTTP server. CASES matches synthetic names, IDs, byte sizes, resume flags and chunk limits. Fifteen download cases check full bytes and range behavior, including the four non-resuming hosts. Orgasm tests the unsupported RTMP error. Additional routes exercise form and XHR bodies, session and language cookies, policy headers, redirects, access errors and host restrictions. These are Rust contract checks against Java source observations. A separate temporary Java check compiled the original @HostPlugin URL expressions with Pattern.CASE_INSENSITIVE and matched all 16 CASES input URLs (16/16). The jd-host.sh replay runner supports only XFS. No full plugin replay, live site verification or application integration was performed.
