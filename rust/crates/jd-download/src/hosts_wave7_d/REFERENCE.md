# Wave 7 D standalone free downloads

Java source baseline in `svn_trunk/src/jd/plugins/hoster/<class>.java`. JD-Team copyright 2009, 2010, 2012, 2013, 2017, support@jdownloader.org. GNU GPL v3 or later, without warranty. See original notices. Compare annotations, getLinkID, requestFileInformation and handleFree with links.rs and Visit methods here. PluginForHost.getLinkID defaults to the input URL.

| Class | Domains | Java baseline and scope |
|---|---|---|
| DocworkspaceCom | docworkspace.com, docs.wps.com | Language subdomain, file_info.file, EU WPS group/file API, userNotLogin |
| SecureHoldNet | secure-hold.net | key and sid, 400 offline, no resume |
| FreeM3DownloadNet | free-mp3-download.net | Homepage referer, MP3-320 default per FreeM3DownloadNetConfig, format fallback and CAPTCHA boundary |
| Sextube6Com | sextube-6.com | Follow embedded player, update numeric identity, HLS only |
| GaskrankTv | gaskrank.tv | Slug and ordered player qualities, movies fallback |
| OdriveCom | odrive.com | OdriveComCrawler.list_folder data.items, errorCode 202 offline, 404 password. Java uses odrivedecrypted and folderid/directfilename properties |
| WuShareCom | wushare.com | free_download, oversize premium gate, image CAPTCHA |
| TwoSharedCom | 2shared.com | correctDownloadLink rewrites to file, password and session limits |
| SubSceneCom | subscene.com | Modern and legacy URLs, release/language/id ZIP, deleted marker |
| DouyinCom | douyin.com, iesdouyin.com | DouyinComConfig defaults to website RENDER_DATA, nested detail, bot challenge, single-use playApi |
| RarcloudsCom | rarwp.com, rarclouds.com | Primary rarwp, fs/down/down2, add_ref and load_down_addr5 |
| XingyaodiskCom | xingyaodisk.com, xingyaopan.com | fs/down, same AJAX as Rarclouds |
| ExpfileCom | expfile.com | down2 navigation and load_down_addr1 |
| FivehundretPxCom | 500px.com | v1/photos by ID, largest size, username and title JPG |
| DocplayerNet | docplayer.net | PDF slug and reCAPTCHA |
| PscpTv | pscp.tv | accessVideoPublic broadcast metadata, HLS only |

## Rust mapping and checks

`links::parse` maps the Java annotations and IDs above. `files::Visit::resolve` dispatches to the page, API and player methods in files.rs, api.rs and video.rs. `File::inspect` separates link checks from resolution, and `File::download` validates redirects, cookies, content and range headers. The API is standalone. Registration, queue dispatch and media integration are outside this change.

`tests::identities` and `tests::loopback` use the inputs in CASES. The child process runs check and resolution against ephemeral local HTTP fixtures, then compares the four bytes `data` with bytes 1–2 (`at`) for resumable downloads. SecureHold, FreeM3Download, SubScene and 500px ignore ranges. Only Gaskrank and Odrive permit multiple chunks. WuShare and Docplayer stop at CaptchaRequired. Sextube6 and Pscp return Unsupported for HLS after metadata. The offline run returns NotFound for every host. Additional fixtures exercise restricted, malformed, deleted, account-only and rate-limited responses. These are Rust checks against a Java source reading. No live traffic, JVM replay or application integration test was used to establish parity.

## Limits

- Like wave 6 E, canonical and media URLs use HTTPS, including legacy HTTP inputs, and redirects stay within the host's allowlist. HTTP-only deployments, unknown CDNs and arbitrary third-party Odrive storage URLs may fail. GET substitutes for Java HEAD probes. Response lengths come from those probes or page metadata. Info omits comments and WPS hash properties.
- Odrive's crawler properties have no equivalent in this URL-only API. A public share with one file can resolve directly. A trailing filename on a share path selects an exact item from the parent listing. Ambiguous listings and folders return Unsupported. An opaque odrivedecrypted path without usable folder information returns NotFound. Password entry, folder enumeration and stored links are unavailable.
- No account login, interactive challenges, cross-job direct URL cache, per-account slot scheduler, optional Douyin API mode or user-configured FLAC preference. Per-resolution cookies are retained. PHP disk waits use whole seconds. TwoShared supports ordinary download, hidden div and window.location links. Its legacy image intermediary and password submission are unverified.
