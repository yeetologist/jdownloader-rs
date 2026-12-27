# S–T standalone crawlers

Reference recorded from svn_trunk/src/jd/plugins/decrypter, class names below denote decryptIt and the annotation or buildAnnotationUrls. Copyright (C) 2008, 2009, 2011 JD-Team support@jdownloader.org. GPL version 3 or later, without warranty, including merchantability or fitness for a particular purpose. See https://www.gnu.org/licenses/gpl-3.0.html.

| Java class | Observable Java behavior |
|---|---|
| SnrlCm | Short redirect, passcode form pkeyform, 503 offline |
| SolarMovieCr | Append /watching, description, data-file and iframe-embed |
| SoundSnapComCrawler | node separators before fallback nid |
| SoundclickComCrawler | SoundClickCom domains, ID/songID shortcut, band songs with artist prefix |
| SpiegelDe | Short redirects, crawlGallery numbered photos, crawlSpiegelVideo settings and dated playlist sources |
| SrBox | Article title cleanup, external anchors, go links, cover thumbnails and originals, single redirects |
| StaShDecrypter | HTTPS direct file or redirect |
| StahomatCz | HTTP detail requires hoster token for getoriginurl |
| StayonlinePro | POST id and ref, status/value JSON |
| StorjshareIoCrawler | Strip query, file or directory name, size, relative path and download=1 |
| StreamMdh | Prime root, view to embed, embedDecrypt or iframe |
| StreamrecorderIoCrawler | StreamrecorderIo domains, login before clip, recording, playlist or 20-row API pages |
| SubsourceNetCrawler | v1 movie title, unique subtitle IDs and language ZIP names |
| SuicidegirlsComCrawler | Public photosets in batches of nine, padded album names, join restriction |
| SweetpornOrg | Thumbnails, get_file HTML JSON and getresult character removal before Base64 |
| SwrMediathekDeDecrypter | Long Ardmediathek redirect |
| SxrNt | Prioritized buttons, archive password and slug |
| Sxrcm | Normalize .to, main page or dl_links redirect chain, out.php to main |
| SxyprnComCrawler | SxyprnCom.isOffline, regexTitle and cleanupTitle, post descriptions and page links |
| SzrtPl | Ignore PHP/GIF, frame or script location |
| TaiwebsCom | Only linked TaiwebsComBr0wsersCom detail pages |
| TaiwebsComBr0wsersCom | bannersxyz form, Base64 ref, GoogleDriveCrawler.generateFileURL, dlfast, redirects or fallback anchors |
| TedCom | Playlist anchors or JSON nodes, external video, player JSON h264 and HLS |
| TerabytezOrgHelper | TerabytezOrg domains, old YetiShare ID redirects to XFileSharingProBasic.getDefaultAnnotationPatternPart |

## Mapping and limits

The public surface is dec_pack_14.rs. routes.rs implements site_host, canonical and link_id. links.rs handles shorteners, SrBox, Sexuria.com and Taiwebs. media.rs handles StreamMdh, Spiegel, Sxyprn and TED. pages.rs handles the remaining public pages and APIs.

The 39 literal domains are snurl.com, snipurl.com, sn.im, snipr.com, solarmovie.cx, solarmovie.cr, solarmovie.one, soundsnap.com, soundclick.com, spiegel.de, spon.de, isrbx.me, isbox.net, biq.to, sta.sh, stahomat.cz, stahomat.sk, stayonline.pro, storjshare.io, stream-mdh.co, streamrecorder.io, subsource.net, suicidegirls.com, sweetporn.org, sitesrip.org, pornrips.org, hdpornclub.biz, swrmediathek.de, sexuria.net, sexuria.org, sexuria.com, sexuria.to, sxyprn.com, sxyprn.net, szort.pl, taiwebs.com, br0wsers.com, ted.com and terabytez.org. SrBox also matches its variable spelling and alphabetic TLD pattern under the isrbx.me identity. Java's unescaped dot in stream-mdh.co and partial hostname matches are restricted to real domain boundaries. Canonical URLs use HTTPS except for HTTP-only Stahomat inputs. Credentials and nondefault ports are rejected. The transport follows up to five redirects within the selected site family. Spiegel also accepts cdn.jwplayer.com as its API host.

* Stahomat and Streamrecorder return AccountRequired. Suicidegirls and Sxyprn have public paths only. CAPTCHA widgets return CaptchaRequired. Snurl accepts one supplied password on a same-origin POST. No account storage, token API, interactive prompts or CAPTCHA handling are included.
* Entry stores ordinary HTTP URLs. Java hoster bindings, availability flags, artificial schemes, .jdeatme, package inheritance and refresh properties have no equivalent here. Sta.sh files, Storj downloads, SoundSnap nodes and Sxyprn posts require downstream handling that avoids recursive recrawls. Host integration is outside this standalone pack.
* TED returns HLS masters for downstream media handling. It does not select audio variants or generate language-specific subtitle jobs. Spiegel uses UTC for dates. StreamMdh includes the existing private dec_cloud_folders/aes.rs implementation in a local module since the allowed changes exclude dependency and visibility changes. No new cryptographic implementation was added.
* SrBox uses simplified title normalization, decodes HTTP go parameters and keeps both image resolutions without Java's array truncation. Sxrcm uses the final numeric group of dl_links for info lookup. Java requests a nonexistent third capture. Per-plugin global request pacing, random user agents and legacy Szort charset overrides are outside this pack. Szort and Br0wsers return external destinations without probing them. Partial results retain a later error in Output.partial.
* Custom offline comparison used Java Pattern.CASE_INSENSITIVE and Matcher.matches on the original annotation strings and the buildAnnotationUrls expressions expanded with the plugin and hoster domain lists. The 28 patterns agreed with all 48 positive and 27 negative URLs in tests.rs. Four additional Rust safety checks cover scheme, port, userinfo and host boundaries. A temporary JCE harness ran the source StreamMdh.embedDecrypt and toHex methods with java.util.Base64 on the alpha.beta fixture in media_fixture, recovering https://cdn.test/embed.
* tests.rs uses an ephemeral loopback port passed to a child process through JD_DEC_PACK_14_BASE_URL. These are synthetic Rust HTTP checks of the public crawl API. Full Java plugin replay, live sites, provider registration and end-to-end downloads remain unverified.
* A separate replay of the embedded SweetpornOrg bde and getresult JavaScript functions in Bun recovered https://cdn.test/goto from the synthetic goto token in fixture.
* The transport header allowlist excludes Subsource Priority and the misspelled Stayonline x-reuested-with. Rust omits Priority and sends the standard X-Requested-With header.
