# Wave 8 E host references

Java sources in `svn_trunk/src/jd/plugins/hoster/` and corresponding decrypters. Copyright (C) 2008 (LoadTo), 2012 (VvvvidIt) and 2009 (remaining sources) JD-Team support@jdownloader.org. GPL version 3 or later, without warranty.

Source observations from getAnnotationUrls, getLinkID, correctDownloadLink, requestFileInformation and handleFree before implementation. PluginForHost defaults to the matcher URL without a crawler ID.

| Java class | Domains | Anonymous behavior |
| --- | --- | --- |
| WunschgutscheinCouponDownload | wunschgutschein.de, wunschgutschein.at | Indexed hash, API PDF without resume or generated text from crawler fields |
| GrooveSharingCom | groovesharing.com, groovestreams.com, 01files.me | Rewrite streams, shared ID, verification POST, countdown, single GET |
| TvNrkNo | tv.nrk.no | PSAPI episode metadata and availability, HLS/HDS only |
| TwobayOrg | 2bay.org, byt.su, fil.su | Separate IDs, video redirect, intersheel and urlfile, one resumable chunk |
| XyouCom | xyou.com | Anonymous episode, video GET, no resume |
| UnknownPornScript9 | winporn.com, proporn.com, vivatube.com, tubeon.com, viptube.com, hd21.com, iceporn.com, nuvid.com, yeptube.com | IDs shared by embed and normal, config HQ/LQ or save, one chunk for iceporn and viptube |
| WeltDeMediathek | welt.de | JSON-LD, highest MP4 bitrate, Akamai synthesis, live offline |
| LiveStreamCom | livestream.com | Numeric feed item, event feed fallback, progressive before HLS |
| VvvvidIt | vvvvid.it, vvvviddecrypted.it | Crawler filename and directlink required, HDS or HLS |
| ProSevenDe | 7tv.de, 7tvdecrypted.de | Requires mainlink and filename, DRM only. ProSevenDeDecrypter accepts prosieben.de, prosieben.at, prosieben.ch, prosiebenmaxx.de, prosiebenmaxx.at, prosiebenmaxx.ch, the-voice-of-germany.de, the-voice-of-germany.at, the-voice-of-germany.ch, kabeleins.de, kabeleins.at, kabeleins.ch, sat1.de, sat1.at, sat1.ch, sat1gold.de, sat1gold.at, sat1gold.ch, sixx.de, sixx.at, sixx.ch, kabeleinsdoku.de, kabeleinsdoku.at, kabeleinsdoku.ch |
| DuFileCom | dufile.com | Down to file rewrite, title and size, IP interval or image captcha |
| ClipHunterCom | cliphunter.com, cliphunterdecrypted.com | Crawler direct URL or selected gexoFiles quality, qchange cookie |
| LoadTo | load.to | Filename and size, captcha or empty POST, disposition required, no resume |
| AventertainmentsCom | imgs.aventertainments.com, aventertainments.com | Numbered image and ppvclips servers, sample redirect, PPV, m3u9 correction |
| DlFreeFr | dl.free.fr | Disposition or hidden file POST, password and slot limits, one resumable chunk |
| PornoneCom | pornone.com, vporn.com | Numeric ID, embed rewrite, ordered flashvars or 2160p then first source |

## Rust scope and checks

`links::parse` keeps the corrected matcher for default IDs and upgrades canonical transport to HTTPS. The allowlist in `links::allowed` limits redirect and media destinations, so unknown CDN hosts and HTTP-only servers can fail. `Visit::extract` and `Visit::video` use bounded text responses, GET probes in place of HEAD, and session cookies. `File::download` forwards ranges only for resumable links. The standalone API omits Java's persistent direct-link cache, account sessions, concurrency settings, comments, user quality preferences and challenge handling. Passwords and license blocks return Restricted. Captchas and account prompts stop before submission. Streams, DRM and remote player scripts are unsupported. No provider registry, crawler, scheduler or media wiring is included.

- For a bare merchant PDF URL, use its trailing number as the index and hash_index.pdf as a fallback. No redemption, code, PIN or text export. The Java crawler supplies those properties separately.
- VvvvidIt and ClipHunterCom placeholders lack the original page and selected quality, so they return Unsupported. Public ClipHunterComDecrypt paths use the highest recognized clear gexoFiles URL. Java's current decrypter extends PornEmbedParser and lacks the old hoster's qualities table. No embedded third-party extraction.
- ProSevenDe returns NotFound for a placeholder without mainlink or decrypter_filename. Regional pages report only the first eligible resource and reject DRM downloads. Dates use the published calendar day without Java local timezone conversion.
- NRK uses a page-provided API key when present. No fallback credential is embedded. Manifests are inspected for supported Java asset types only. No HLS sizing or playback.
- Groove verification is bounded to four rounds. Countdowns above five minutes report a delay. DlFreeFr uses a deterministic one-second delay per indirect attempt. LoadTo omits Java's post-open delay.

A temporary custom Java harness ran the original annotation expressions and extracted dynamic builders with Plugin.buildHostsPatternPart and case-insensitive Java Pattern matching. One positive per class matched. Inputs correspond to the direct cases in `tests.rs` for Groove, Twobay, Xyou, Winporn, Welt, Livestream, LoadTo, numbered images, indirect Free and Vporn, plus the Austrian PDF, three decrypted placeholders, DuFile down/a.html and NRK show/sesong-1/episode-2. The Rust tests separately exercise synthetic loopback metadata, unavailable and restricted responses, verification POSTs, direct bodies and range handling. No full Java network replay, rust-anything gate for this family, live service or application integration was verified.
