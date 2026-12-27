# Pack 10 reference

Reference recorded before implementation from svn_trunk/src/jd/plugins/decrypter, @DecrypterPlugin, getPluginDomains, buildAnnotationUrls and decryptIt unless indicated. Each row gives Java class, domain names and expected behavior.

- MyspaceCom (myspace.com) → `albums::photos` — Photo ID deduplication, full.jpg, hash and lastImageId POST
- MywikifeetCom (mywikifeet.com) → `albums::gallery` — g.plan paid gate and model -- gallery photo IDs
- MyzukaClubCrawler (myzuka.club, myzuka.ru, myzuka.org, myzuka.fm, myzuka.me) → `albums::tracks` — Normalize to club, album playerDiv song links, artist and size
- NaughtyBlgOrg (naughtyblog.my, naughtyblog.org, naughtyblog.co, naughtyblog.me, nablog.org, naughtyblog.st) → `links::post_links` — AUTO download links before previews, optional CAPTCHA spare links
- NaughtyamericaComCrawler (naughtyamerica.com) → `media::scene` — crawlContent anonymous hoster placeholder, premium variants require session
- NewgroundsComDecrypter (newgrounds.com) → `albums::art` — Single art images or AJAX items by year with load_more
- NewlunarrepublicFr (newlunarrepublic.fr) → `media::episodes` — MKV/WebM and files subtitles
- NfScRlCm (scene-rls.com, scene-rls.net) → `links::nfo` — Submit show-links form, omit recursive links
- NfileCc (nfile.cc) → `links::short` — First redirect
- NifteamInfo (nifteam.info) → `links::anime` — Anime index or direct file query conversion
- Nima4k (nima4k.org) → `links::nima` — Release buttons, go redirects and archive password
- NnmT (2ch.io, anonym.to, hiderefer.com, blankrefer.com, anon.click, lolinez.com, nullrefer.com, redirect.am, relinker.org, href.li) → `links::unwrap_link` — Unwrap path or query and inherit scheme
- NovelcoolComCrawler (novelcool.com) → `albums::novel` — Novel cover and chapters, chapter options or HTML via hoster
- NwLbmRlsesNet (newalbumreleases.net) → `links::releases` — DOWNLOAD redirects, iframe and embed
- NzbKingCom (nzbking.com) → `dispatch` — Submit /nzb/ then import via NZB runtime
- OdriveComCrawler (odrive.com) → `files::odrive` — list_folder, 202 offline, 404 password, folders and files
- OiiIo (oii.io) → `links::oii` — Verification forms, countdown and CAPTCHA
- OneFiveThreeNews (153news.net) → `media::news` — Source resolution suffix
- OneInkCc (1ink.cc, 1link.live, cuturl.cc) → `links::ink` — JS redirects, CAPTCHA or pass.php
- OneTwoThreeEnjoy (upmovies.to, 123enjoy.net) → `media::mirrors` — Base64 sources and same-item mirrors
- OnefootballCom (onefootball.com, onefootball.tv) → `media::football` — Language or es, playlist poster and sources
- OnlySpankingOrg (onlyspanking.video, onlyspanking.org) → `links::exclusive` — vfile redirect or premium and CAPTCHA form
- OpenDriveComDecrypter (opendrive.com, od.lk) → `files::open_drive` — od.lk CSRF AJAX batches of 100 with folderpath
- OracleComCrawler (oracle.com) → `media::oracle` — PDF scripts and numbered JPEGs, Brightcove courses
- OrangedoxCom (orangedox.com) → `files::orange` — dl=1 probe then direct file or folder children

The headers on 23 references credit JD-Team, copyright 2009, 2013, 2014 and 2015, support@jdownloader.org. They specify GNU GPL version 3 or later, without warranty. NzbKingCom and OnlySpankingOrg have no individual header in this checkout. See the [GPL v3](https://www.gnu.org/licenses/gpl-3.0.html).

## Scope and differences

The standalone entry point is `../dec_pack_10.rs::crawl`. Registration and downstream handling are outside this change. `routes.rs` checks host boundaries, path and query, rejects credentials and nondefault ports, and normalizes network access to HTTPS. NnmT keeps the wrapper scheme for bare targets, including nested queries and fragments. FTP is unsupported. Myzuka aliases canonicalize to myzuka.club. The blog's nocaptcha fragment survives canonicalization. Odrive link IDs exclude the password. Java's Onefootball language capture includes a trailing slash for explicit languages. The Rust API request uses a single slash between segments. A few album and gallery routes tolerate a final slash.

`Output::finish` deduplicates URLs and sanitizes names. Package labels also provide relative subdirectories. Partial output retains a subsequent error, including missing Newlunar subtitles and protected spare links. The shared API has no equivalents for Java package comments, availability flags, link properties or arbitrary archive password lists. Page and item limits apply to pagination and output. Java global request spacing, settings panels and account integration are absent.

`hostweb::Net` handles ordinary traffic. The shared transport rejects Hash, X-Ajax-CSRF-Token and X-CSRF-Token. Only the corresponding Myspace, od.lk and Oii POSTs use `post::token_post`, which validates destinations, uses the existing reqwest dependency with redirects and proxies disabled, caps response bytes at 4 MiB, and honors the same loopback port. Forms stay on origin. Unknown cross-site redirects are never fetched. Java may follow more redirects and hosts.

- `NaughtyamericaCom.requestFileInformation` in the sibling Java hoster resolves an anonymous trailer from the file field. Rust emits the actual trailer URL when exposed. Missing trailers and premium scenes return AccountRequired. Premium qualities, gallery ZIPs and thumbnails need the Java account/hoster workflow. Newgrounds and Mywikifeet paid gates also return AccountRequired.
- NaughtyBlgOrg uses the default AUTO preview policy and the default enabled spare-link setting in NaughtyBlgOrgConfig. CAPTCHA-only steps return CaptchaRequired. OnlySpanking premium mail and CAPTCHA submissions, OneInk CAPTCHA forms and Oii verification challenges stop at their typed gates. Oii supports the same-origin final form and timer. Intermediate script/countdown chains and external form actions remain unsupported.
- `NovelcoolCom.findSeriesTitle` and `formatFilename` in the Java hoster supply chapter naming. Image page URLs need downstream resolution. Text chapters requiring .jdeatme return Unsupported. Odrive uses exposed downloadUrl values, carries the password in Entry instead of duplicating it in child URLs, and cannot renew expired links. OpenDrive emits Link, without a cached DownloadLink property. Folder ancestry depends on folderpath. Orangedox accepts Google Drive redirects and direct attachments.
- NzbKing returns NotFound for Nothing found and Unsupported for a recognized /nzb/ form. The NZBSAXHandler Usenet importer cannot be represented as HTTP entries. Oracle course pages require Brightcove selection and return Unsupported or AccountRequired. Public PDF scripts must be on the allowed site.

## Offline evidence

Custom Java checks used the source annotation literals, domain groups and relative pattern constants with java.util.regex.Pattern, case insensitive full matches. All 50 positive URLs in `tests.rs::CASES` matched exactly one of the 25 classes. The Rust `java_patterns` test also checks canonical stability, alias and password handling, invalid hosts and invalid paths.

A separate custom Java Pattern run used 14 original extraction expressions on the matching loopback bodies. Captures included Myspace /a/1x1.jpg before full-size conversion, Mywikifeet photo 3 inside g.plan, Newgrounds /images/a.jpg, Newlunar /files/a.webm and /files/a.srt, Novelcool /p and /c.jpg, 153News video.mp4 at 720p, the Upmovies Base64 source for https://cdn.test/z, Oracle /large/ and pages 1 and 2, OpenDrive token abc, OneInk token=a&key=b&uri=c and Nima /go/1/a. The loopback tests exercise the Rust public entry point with synthetic responses. These are custom pattern checks and Rust integration tests. Full Java plugin execution, app replay, live hosts and actual downloads remain unverified.
