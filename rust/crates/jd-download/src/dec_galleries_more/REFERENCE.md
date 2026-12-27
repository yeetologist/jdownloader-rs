# Gallery and photo crawlers

Java sources under `svn_trunk/src/jd/plugins/decrypter/`, copyright © 2009, 2013 and 2026 JD-Team (support@jdownloader.org), GPL-3.0-or-later, without warranty. The source headers retain the individual notices. This pack follows their annotations, domain builders and anonymous `decryptIt` branches. Rust paths below are relative to `jd-download/src/dec_galleries_more/`.

| Java class | Rust path and observed contract |
| --- | --- |
| AbbyWintersComGallery, ParteeeyDeGallery | `../dec_galleries_more.rs::collect` returns AccountRequired before requesting mixed/stills or event pages. Both Java methods require a logged-in hoster. |
| AbloadDeGallery | `access.rs::submit`, `galleries.rs::abload` submit pwd, retain hidden fields and read JSON filenames, browse links or an individual /img/ path. |
| AhMeComGallery, SmaleTubeComGallery | `galleries.rs::ah_me`, `single` replace work sizes with orig and -320- with -full-. |
| AnimegalleriesNetCrawler, ImageVenueComGallery, ImagepondNetGallery | `albums.rs::anime`, `album` follow album navigation, page-link and /a/ links respectively. Emit hoster pages with names and available size hints. |
| EroProfileComGallery | `albums.rs::profile` separates profile, album index and view links, queues pnum and uses hoster EroProfileCom title and privilege checks. |
| FfetishPhotos, OnlySpankingOrgSpankingPhotos | `galleries.rs::ffetish`, `single`, `redirects.rs::redirect_link` preserve public images, classify challenges and return video redirects without fetching their destinations. |
| HotpicCcGallery, PostimagesOrgGallery | `galleries.rs::single` reads /i/ titles or thumb-container attributes. Domains from hoster HotpicCc and PostimagesOrg. |
| ImgSrcRuCrawler | `access.rs::access`, `albums.rs::imgsrc` follow profile, continuation and tape pages. Emit decryptedimgsrc.ru links with the tape referer. Hoster ImgSrcRu and ImgsrcConfig default to jpeg. |
| PornpicsCom, SexhdPics | `galleries.rs::single` selects thumbwook rel-link and relativetop anchors respectively. |
| RlGalleriesNt | `redirects.rs` follows the active HTML branch with a=10000, p=1, ZIP referer, Fappic ID conversion, numbered pages and redirect handling. |
| SxypixCom | `galleries.rs::sxy` posts x, optional aid, pid, ghash and width to /php/gall.php and numbers distinct JSON result images. |

`routes.rs` uses the Java domain groups, including hoster AbbyWintersCom and ImagepondNet. The shared HTTP client uses HTTPS and the submitted domain. IDs group aliases. DirectHTTP entries use ordinary HTTP URLs. The page budget counts gallery result pages. Access forms, tape selection, redirects and the initial XHR are intermediate requests.

`tests.rs` exercises the crawler through synthetic hostweb fixtures. Examples include GA1 with repeated ME1 and new ME2 yielding two items, a rejected pwd returning PasswordRequired, and tape IDs 37, 37, 38 yielding two links. These are source comparisons and offline Rust checks. No Java application replay, live access or provider registration was performed.

The options expose no account session, CAPTCHA response or image format preference. Authenticated extraction and interactive challenges remain unavailable. Only a supplied password is used, without guessing or persistent storage. The output preserves partial results on a later error, omits Java-specific plugin properties and package comments, and deduplicates URLs in discovery order.
