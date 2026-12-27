# Java source contracts for Wave 8 C

References under svn_trunk/src/jd/plugins/hoster, requestFileInformation, handleFree and getLinkID. Copyright JD-Team support@jdownloader.org, 2009 (FileHorstDe 2010, TrainbitCom 2017), GPL-3.0-or-later. PluginForHost.getLinkID defaults to the URL. All transfers permit resume.

| Class | Hosts | Reference behavior |
|---|---|---|
| FileHorstDe | filehorst.de | d or download.php, German table, MD5, downloadWait and queue, one chunk |
| FivemodFileRu | 5mod-file.ru | numeric PHP path, download anchor, index form, one chunk |
| PoopeegirlsCom | poopeegirls.com | URL ID, title or slug, player alternatives |
| XporniumNet | xpornium.net | watch check, embed XPSYS base64, one chunk |
| FuqerCom | fuqer.com | slug or embed key, MP4 source |
| MovieFapCom | moviefap.com | URL ID, feed or XML config, 1080/720/360/240, private requires account |
| FEmbedCom | fembed.com and FEmbedDecrypter domains | labelled crawler URL, refresh same label, one chunk |
| PstreamNet | pstream.net | www embed, title and size, HLS only |
| FreeFuckVidzCom | freefuckvidz.com | removal and redirect checks, 720 to trailer, media 401 IP limit |
| GloriaTv | gloria.tv via gloriadecrypted.tv | GloriaTvDecrypt supplies mainlink, name, size and free_directlink |
| TrainbitCom | trainbit.com | binary response or form1 and Download anchor |
| WebmshareCom | webmshare.com | is_adult form, video marker and download-webm, one chunk |
| AncensoredCom | ancensored.com | clip ID, actor and title, source or PHP plus optional hash POST |
| EspafilesCom | espafiles.com, bajafiles.com | main host, Spanish metadata, get path, two chunks |
| UnknownPornScript8 | pornziz.com, xnhub.com | video slug or XNHUB embed, nested frame and source |
| MyFilesSu | my-files.su, my-files.ru | Russian FileProperties and MD5, Save URL, ten chunks |

FEmbedDecrypter.getPluginDomains lists fembed.com, fembed.net, there.to, gcloud.live, plycdn.xyz, hlsmp4.com, svpri.xyz, asianclub.nl, asianclub.tv, javcl.me, javjav.top, feurl.com, zidiplay.com, embed.media, javideo.pw, playvideo.best, ffem.club, dunbed.xyz, embed.casa, sexhd.co, fileone.tv, luxubu.review, anime789.com, femax20.com, smartshare.tv, cercafilm.net, watchjavnow.xyz, layarkacaxxi.icu, mycloudzz.com, purefiles.in, rapidplay.org, 2tazhfx9vrx4jnvaxt87sknw5eqbd6as.club, av-th.info, embedsito.com, vanfem.com, watch-jav-english.live, dutrag.com, nekolink.site, pornhole.club, javip.pro, javlove.club, javguru.tk, diasfem.com, cloudrls.com, embedaio.com, fakyutube.com, javhdfree.icu, fembed-hd.com, suzihaza.com, mambast.tk, javpoll.com, fembed9hd.com, faurl.ga, i18n.pw, zojav.com, imfb.xyz, javenglish.me.

## Rust mapping and limits

- `links::parse` matches the host annotations, derives the Java ID and normalizes the request URL. It upgrades HTTP to HTTPS, strips ordinary fragments and uses the primary domains for both file host aliases. The unchanged Gloria placeholder is an identifier only. The two URL-based movie IDs use the normalized URL.
- `Visit::extract`, `horst`, `trainbit`, `video`, `movie`, `clip`, `frames` and `fembed` implement the page flows. `File::download` reuses cookies and forwards ranges, with origin checks on redirects and form bodies. Only HTTPS inside the site's domain family is accepted, including the explicit Pornziz to Xnhub transition. Off-site CDN and iframe URLs and HTTP-only servers may fail. Media checks use a bounded range GET through hostweb in place of HEAD. HTML and manifest responses are rejected, including HTML file attachments. FileHorst waits above 300 seconds return a retry duration.
- `File::gloria` needs a numeric http://gloriadecrypted.tv placeholder plus the main URL, direct URL, filename and optional size supplied by the crawler. A bare placeholder returns Unsupported. The public Gloria crawler and account login are outside this hoster. Pstream returns metadata and Unsupported for download because its only path requires HLS.
- FEmbed accepts the crawler's decryptedforFEmbedHosterPlugin scheme or the corrected HTTPS URL with a numeric quality fragment such as #label=720p. FEmbedDecrypter sets label and fembedid but never sets the type property read by FEmbedCom.getLinkID, hence the literal null ID suffix. The filename uses the source type. Resolution matches the exact quality from HTML or the source API, with eight-second per-domain spacing outside loopback. No unlabelled quality selection, javclName override, fileone.tv form fallback, or persisted direct URL cache. Reuse an opened File for ranges.
- `tests::urls` and `tests::loopback` cover the matched synthetic inputs in `tests::CASES`, including direct and form-based Trainbit, both MovieFap paths, both FEmbed response formats, Xnhub frames, complete bytes and bytes 1–2, deleted pages and typed failures. These are custom offline Rust checks against the source contracts above. No Java runtime replay, live site verification, scheduler registration or application integration was performed.
