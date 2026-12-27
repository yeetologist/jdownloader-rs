# Wave 5C standalone hosters

The Java references below are in `svn_trunk/src/jd/plugins/hoster/`. Their annotations, `getPluginDomains`, `getAnnotationUrls` and `getLinkID` map to `links.rs`. The table records the behavior of `requestFileInformation` and `handleFree` exercised by `tests.rs` through `File::check`, `File::resolve` and `File::get`. The synthetic URLs, expected IDs, names, HTTP paths and bodies are in `CASES`, `LANDINGS`, `extra`, `steps` and `ERRORS`. Java source comparison and Rust loopback replay do not establish JVM or live parity.

| Java class | Rust entry | Synthetic behavior |
| --- | --- | --- |
| MooncloudSite | pages::read | The host annotation is empty. Use the public folder URL from the Mooncloud decrypter. Append userId for ZIP size, require an account to download. |
| IncstflixCom | video::read | Strip site suffix, sanitize slash, use MP4 source, detect removed page. |
| UflashTv | video::uflash | POST vid for video_src when inline data is absent. Private video needs an account. |
| BdsmstreakCom | video::read | Rewrite embed to video, use Open Graph title and MP4 URL. |
| TitulkyCom | pages::titulky | Detect captcha and new-subtitle restriction. Follow countdown and id link on an already cleared page. |
| SubsourceNet | pages::subtitle | Fetch subtitle metadata, preserve title, language and ID for deduplication, download by token. |
| TendrivesCom | pages::drives | Read table name and size, follow Continue and lsdwnbtn. |
| VideqCom | pages::videq | Rewrite e to d, resolve iframe and vplayer, use objectKey. Migrated Doodstream players are unsupported. |
| AkiHCom | video::read | Extract title, report unsupported for the HLS flow. |
| SproutVideoCom | video::sprout | Follow tenant embed and decode videoInfo for progressive HD. |
| SimpleTubes | video::read | Preserve EYNY subdomain, strip title suffix and use source. |
| SledujtetoCz | pages::sledujteto | Split size from title, POST file ID and use returned player hash. |
| SvtSe | video::svt | Resolve server video ID, date and episode. HLS is unsupported. |
| SuperpornCom | video::read | Replace slug identity with a unique embed ID, keep slug filename. |
| RomulationOrg | pages::rom | Preserve bare system/game ID, fetch guest download page and files link, detect guest limits. |
| MydaddyCc | video::daddy | Select highest numeric MP4 quality, use public ID as filename. |

The adapter uses HTTPS and restricts redirects to each family's domains plus video-src.com for Videq. Unknown CDNs fail closed. Media metadata checks use a one-byte GET in place of Java HEAD requests. Resolve does not repeat these probes. Subsource uses the shared HTTP 429 fallback of 300 seconds when Retry-After is absent, compared with 30 in Java. The transport excludes Priority and Sec-Fetch-Dest. Login, password entry, captcha solving, externally supplied crawler names, persistent direct links, adaptive streams and provider registration are outside this module.

The Java source headers credit JD-Team (support@jdownloader.org), copyright 2009, 2012 and 2017, GPL v3 or later. SproutVideoCom has no file-level notice. No Java source is bundled.
