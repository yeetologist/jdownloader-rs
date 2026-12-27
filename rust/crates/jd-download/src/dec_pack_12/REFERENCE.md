# Pack 12 reference

JDownloader, Copyright (C) 2008, 2009, 2011, 2012 JD-Team support@jdownloader.org. GNU GPL version 3 or later, without warranty. The source root below is svn_trunk/src/jd/plugins. Each row records the expected behavior of decrypter/CLASS.java decryptIt and the corresponding Rust handler before fixture replay.

| Java class | Rust handler and reference behavior | Routed domains |
|---|---|---|
| ProSh | short, first Location or Redirect me | pro.sh |
| PropStoreAuction | auction, carousel and gallery originals without numeric thumbnail suffix | propstoreauction.com |
| ProtectStreamCom | stream, VID and PS_SM use secur2 and secur2_sm, PS_DL starts at w.php and uses secur | protect-stream.com |
| ProtectedTo | protected, code redirects or folder form, slug AJAX and clear anchors | protected.to |
| ProxrMe | short, strip escapes and hashes from replace plus code | proxer.me |
| PrrpLinkIn | paste, pwd form then article or whole page | peeplink.in, alfalink.to, alfalink.info |
| PrtctdScdvntCm | short, mandatory image or reCAPTCHA before indexed links | protected.socadvnet.com |
| PsaWf | short, referer and multi-origin browser validation | psa.wf |
| PublicfeetCom | gallery, owner and title, images before videos | publicfeet.com |
| PutlockerhdIo | embeds, watching.html filtered through Gogoplay4Com.buildAnnotationUrls | putlockerhd.io |
| Q32Pw | short, heading or image challenge | q32.pw, q32.link, q32.ru |
| RGhostNetCrawler | ghost, hoster/RGhostNet.correctAddedURL and parseFileInfo or external Drive | rghost.net, rghost.ru, rgho.st |
| RLCsh | cash, correctBR then redirect variants or image list | urlcash.net, bat5.com, urlcash.org, clb1.com, celebclk.com, smilinglinks.com, peekatmygirlfriend.com, looble.net |
| RPNetBiz | directory, direct response or getAllNodes recursive directory listing | rpnet.biz |
| RapidGatorNetFolder | rapid, hoster/RapidGatorNet.getPluginDomains, numeric pages, files and child folders | rapidgator.net, rapidgator.asia, rg.to |
| RappersIn | music, crawlAlbum and crawlTrack, ordered IDs, songsObject or JSON-LD | rappers.in |
| ReactorCC | images, full post images only | reactor.cc, joyreactor.cc |
| RecordbateComProfile | profile, hoster/RecordbateCom domains, slugs and page-link offsets | recordbate.com |
| RecurbateComProfile | profile, hoster/RecurbateCom.getDeadDomains and setFilename, play links and numbered pages | recu.me, recurbate.me, recurbate.com, recurbate.xyz, recurbate.cc |
| RedbullTv | bull, German lookup, episode or VOD player, title and master | redbull.com |
| ReddxxxCom | dispatch, rewrite domain to reddit.com | reddxxx.com |
| ReverBnationCom | songs, config results and hoster/ReverBnationComHoster.parseFileInfo | reverbnation.com |
| ReviveLinkCom | short, reserved queries and offline markers before QapTcha | revivelink.com |
| RinkuMe | short, button form followed by mandatory reCAPTCHA | rinku.me |

## Offline evidence

The Rust entry point is jd-download/src/dec_pack_12.rs (crawl and Crawler::dispatch). routes.rs implements site_host, canonical and link_id. links.rs handles shorteners, protected pages and forms. lists.rs handles file listings and profiles. media.rs handles galleries, albums and player metadata.

A custom offline Java check extracted literal annotation expressions, generated expressions with the host lists and Plugin.buildHostsPatternPart quoting, and RLCsh.getAnnotationUrls from the reference sources. Java Pattern.CASE_INSENSITIVE with Matcher.matches accepted each of the 44 tests.rs CASES exactly once across 32 expressions. The Rust java_patterns test exercises these same inputs, stable canonical identities and rejected paths. This checks sample URL recognition only. The full Java plugin runtime and live services were not exercised.

The loopback test runs the public crawl function in a child with a fresh local HTTP port. Fixtures include the VID key POST after its wait, protected folder continuation and token POST, password encoding, redirect rejection, album numbering, RPNet subdirectories, RapidGator pagination and deduplication, profile dates and partial rate limits, and Red Bull episode metadata and variant URLs. SizeFormatter.getSize(String) uses decimal units unless the input specifies binary units.

## Boundaries

- HTTPS, credential-free URLs and default ports only for requests. Redirects stay within the selected family. Form actions stay on the same origin. The pack upgrades HTTP and drops fragments, even for the Reddit rewrite. Canonical RGhost links use the root host. RPNet traverses directories iteratively, with files at the current level first. Page and item limits bound listings. Empty and unavailable results use Empty and NotFound.
- ProtectedTo and ProxrMe challenges, the Socadvnet and Rinku mandatory steps, Q32 image questions and ReviveLink QapTcha stop at CaptchaRequired. The pack does not solve or simulate challenges. Q32 accepts an already absolute heading without adding the second scheme in Java. Peeplink and Alfalink accept an optional password for a same-origin POST. Login-only pages return AccountRequired. Profiles use the public session.
- PsaWf supports a same-origin redirect form, refresh and timed go-link JSON response. An external browser validation chain or scripted intermediary returns Unsupported. Putlocker emits Gogoplay-compatible links for downstream processing. HLS masters on Red Bull and the existing Red Bull player CDN domains yield HTTP variant URLs with height-based filenames. Other master URLs pass through without being fetched. No external media process runs here.
- Entry lacks Java hoster properties, checksums, comment, position and availability flags. RGhost and ReverbNation emit hoster URLs with available names and sizes. No download execution, provider registration or CLI wiring is part of this pack.
