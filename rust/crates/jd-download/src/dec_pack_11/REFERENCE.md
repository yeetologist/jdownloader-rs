# Java reference before implementation

The source directory is svn_trunk/src/jd/plugins/decrypter. Each class below supplies its annotation or buildAnnotationUrls and decryptIt. The sources carry JD-Team copyright (2008, 2009, 2013, 2014, 2017), support@jdownloader.org, GNU GPL version 3 or later, without warranty. See https://www.gnu.org/licenses/gpl-3.0.html.

* OtakuAttitudeNet uses launch-download-2, OtakuAttitudeNetCrawler uses launch-download-1 and conditional HD naming. The latter matches hoster/OtakuAttitudeNet. OtakuAttitudeNetSingleVideo enumerates forum vid parts.
* OtrkeyfinderCom returns an external redirect or mirror-link. ParisanimeCom requests AJAX data-url. PrimewireTf returns Location before Turnstile. PrlPstCm uses fragment redirects or table links. PrntSc rejects the removed screenshot marker.
* PeerTubeCrawler reads hoster/JoinPeerTubeOrg.getKnownDomains, counts first, then pages by 25 and applies parseMetadataAndSetFilename. PietsmietDe sends decoded integrity to two API calls. PlayeurCom retains paid previews. PonyFm emits tracks and covers. PluralsightComDecrypter uses public GraphQL, complete courses and hoster/PluralsightCom.setFinalFilename. PluralsightComConfig disables captions by default.
* Porn3dxComCrawler prioritizes embeds over image sources. Porn4kTo unwraps legacy links first. PornCom handles Base64 and player qualities. PornComixInfo, PornComixInfoIComixzillaCom and PornComixInfoPornComixOne have distinct gallery selectors. PorncomixinfoNet separates series and chapters. PrettynubilesCom resolves relative item URLs.
* PornRoleplayOrg requires an image CAPTCHA. PornportalComCrawler depends on hoster/PornportalCom.getPluginDomains, correctDomain and prepareBrAPI even for anonymous trailers. ProSevenDeDecrypter creates private 7tvdecrypted hoster links. ProDjCm.passItOn handles JSON, playlists, groups, photos and direct files.

## Standalone implementation and differences

The entry point is `rust/crates/jd-download/src/dec_pack_11.rs::crawl`. `routes.rs` validates HTTP(S), authority, subdomain and complete path/query/fragment before canonicalizing HTTPS and the four Java domain migrations. `domains.rs` lists 2,157 unique hosts, grouped into 31 other hosts, 9 PromoDJ hosts, 24 ProSeven hosts, 64 Pornportal hosts after correctDomain, and 2,029 PeerTube instances. The generated Java account alias site-ma.touchmywife.com contributes touchmywife.com. No private download scheme or 7tvdecrypted hostname is registered.

| Rust paths under dec_pack_11 | Observable behavior and limits |
| --- | --- |
| media.rs, otaku and forum | For overlapping series URLs use the newer hoster-compatible launch-download-1 links, subtitle prefix and HD marker. Existing launch-download-1 and launch-download-2 URLs pass through. Forum navigation stays on the same origin and path. Java chunk properties and binary probe metadata are omitted. |
| api.rs, peer and peer_entry | Count and list calls are separate. Stop on duplicate, short page, total or configured bound. Empty channels return Empty. Metadata comments are unavailable in Entry. |
| api.rs, piet, playeur, pony and course | Shared transport validate_provider_headers rejects X-Origin-Integrity. PietSmiet returns Unsupported through Net. A separate mock Api verifies decoding, both requests and HLS master extraction. Emit public Playeur images and streams, MP3 and cover entries, and clip pages or direct course resources. No manifest expansion, paid session or authenticated clip download. Use one dot before MP3 and cover extensions. |
| galleries.rs, gallery, chapter and post | Resolve relative paths, filter chapters by series, deduplicate numbered pages, preserve covers and prefer embeds. Use the actual image extension when available. |
| links.rs, link, blog and porn | Keep immediate redirect destinations, scoped paste redirects, public quality URLs and the first archive password candidate. Do not probe restricted embeds, submit CAPTCHA answers or follow off-site redirects with session state. Members-only pages return AccountRequired. Primewire without a redirect, PornRoleplay and challenge forms return CaptchaRequired. Password forms return PasswordRequired. |
| dj.rs, dj and photos | Return group children for another crawl, direct prelisten paths without probing, the first JSON playlist download, playlist MP3s, WAV preference and original photos. No Flash runtime, remote binary validation or Java custom download headers. |
| dispatch and media.rs, tv | Pornportal member pages return AccountRequired and anonymous API setup returns Unsupported. ProSeven detects offline and empty pages and returns Unsupported for valid private hoster resources. No synthetic download URLs. |

## Offline evidence

A temporary Java harness compiled the source annotation URL literals or extracted buildAnnotationUrls methods, Plugin.buildHostsPatternPart, associated constants and domain methods. Pattern.CASE_INSENSITIVE full matches passed for the 25 ordered CASES in tests.rs, 13 additional aliases and 2,126 grouped host cases from domain_lists, totaling 2,164 positive checks. This custom route comparison does not execute Java decryptIt or constitute a rust-anything gate.

The Rust tests call the public pack API, with a child process and ephemeral loopback port for HTTP fixtures. Cases cover a 25+1 channel, metadata and filenames, GraphQL body, AJAX and integrity headers, paid preview, multipart and partial delivery, chapter filtering, image and archive links, redirects, local decoding, cancellation and typed failures. No live requests, provider registration, queue integration or full application replay.
