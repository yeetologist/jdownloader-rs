# Wave 9 E

Java hoster and crawler domains grouped by primary name

- pluralsight.com
- pornhub.com, pornhub.org, pornhubpremium.com, pornhubpremium.org
- pornbox.com
- pornozavr.net
- pornportal.com
- spicevids.com, babes.com, blackisbetter.com
- biempire.com
- brazzers.com, brazzer.com
- digitalplayground.com
- erito.com, eritos.com
- fakehub.com, femalefaketaxi.com, fakedrivingschool.com, fakehostel.com
- hentaipros.com
- lilhumpers.com
- milehighmedia.com, sweetheartvideo.com, realityjunkies.com
- metrohd.com, familyhookups.com, kinkyspa.com
- mofos.com, publicpickups.com, iknowthatgirl.com, dontbreakme.com
- propertysex.com
- realitykings.com, gfleaks.com, inthevip.com, mikesapartment.com, 8thstreetlatinas.com, bignaturals.com, cumfiesta.com, happytugs.com, milfhunter.com, momsbangteens.com, momslickteens.com, moneytalks.com, roundandbrown.com, sneakysex.com, teenslovehugecocks.com, welivetogether.com, blackgfs.com, daredorm.com
- sexyhub.com, fitnessrooms.com
- spankwirepremium.com
- squirted.com
- transangels.com
- transsensual.com
- trueamateurs.com
- twistys.com, teenpinkvideos.com
- whynotbi.com
- bangbros.com, bangbrothers.com, bangbrothers.net
- seancody.com
- dancingbear.com
- adultmobile.com
- mygf.com
- letsdoeit.com
- site-ma.touchmywife.com
- redgifs.com, gifdeliverynetwork.com
- romhustler.org, romhustler.net
- ronemo.com, ronemo.net
- save.tv
- spankbang.com, spankbang.party
- srf.ch
- rts.ch
- rsi.ch
- rtr.ch
- swissinfo.ch
- pornrabbit.com
- stileproject.com
- streamrecorder.io
- suicidegirls.com
- swisstransfer.com
- terabox.com, teraearn.com, 1024tera.com, teraboxapp.com, dubox.com, 4funbox.com, mirrobox.com, 1024terabox.com, terabox.app, gibibox.com, goaibox.com
- tvnow.de, tvnow.ch, tvnow.at

## Java reference and standalone behavior

Behavioral references under svn_trunk/src/jd/plugins/hoster and sibling decrypter. Copyright (C) 2009, 2010, 2012, 2013, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. Original source notices remain in the reference trees.

The 17 Java classes below supply HostPlugin, getAnnotationUrls, getPluginDomains, getLinkID, requestFileInformation and handleFree. Where annotations are empty or refer to internal links, links.rs uses the associated public crawler forms. The standalone interface takes one URL. It cannot carry a Java DownloadLink property bag, account, selected part or gallery. It uses the canonical HTTPS URL as the default ID, strips fragments and rejects credentials and nonstandard ports. The 104 names above exclude internal schemes and fake domains. A crawler route does not imply support for enumerating a collection.

| Java entry and related source | Rust resolution and limits |
| --- | --- |
| PluralsightCom.getStreamURL, downloadStream | api.rs clip posts the v3 clip request, tries 1280x720 then 1024x768 for missing encodings, skips expiretime URLs and maps 403 to AccountRequired. One resumable chunk. Without course properties the name uses clipId. No subtitles or course sequencing. |
| PornHubCom.getContentIDFromURL, isResumeable, getMaxChunks | pages.rs photo handles photoImageSection, MP4 photos, Twitter images and GIF/WebM variants. Embed GIFs use the GIF URL. Photos use one nonresumable chunk. Private images are Restricted. No decrypted video entries, browser challenges or server name override. The GIF fallback uses its actual extension. |
| PornboxCom.handleFree, PornboxComCrawler | Watch pages identify paid media. AccountRequired. The crawler's separate preview and thumbnail DirectHTTP entries are outside this hoster. |
| PornozavrNet.findDirecturl, PornozavrNetCrawler | pages.rs html uses the slug and og:video:url. Missing media at open or HTTP 404 gives NotFound. |
| PornportalCom.prepareBrAPI, PornportalComCrawler.crawlContentAPI | api.rs trailer reads the public instance and release, selects the highest numeric non-AV1 mediabook rendition and uses filename or title. Only explicit trailer links use this path. Full scenes, videos, series and galleries require account state. No child expansion, IP forwarding or credential persistence. |
| RedGifsCom.getView, parseFileInfo, GfyCatCom.handleFree | api.rs redgifs requests a fresh temporary token, prefers HD then SD, uses local date, username, API ID and extension. One resumable chunk. No token cache or SD retry after an HD transport failure. |
| RomHustler.handleDownload, RomHustlerCrawler.decryptIt | pages.rs rom uses the first guest overview and first guest part, matching the legacy no-position fallback. One resumable chunk. Guest size limits require an account. Restricted games and removed pages have separate errors. No multipart expansion or final server filename override. |
| RonemoCom.requestFileInformation | api.rs ronemo fetches load-video-info and decodes data.name. A link to the HLS master gives Unsupported on open. |
| SaveTv.getLinkID, handleFree | Both direct and telecast URLs map to the archive details URL and telecast ID. AccountRequired. |
| SpankBangCom.setFilename, SpankBangComCrawler.findQualities | pages.rs spank and stream_data use embedded qualities, session-bound stream API or stream_url fields. Honor quality or choose best progressive. No playlists or HLS processing. |
| SrfCh.requestFileInformation, SrfChCrawler.crawlMedia | api.rs srf resolves a URN directly or from the page, then selects a podcast or HTTP resource in HD or SD order. Blocked media give Restricted. No HLS signing, region changes or chapter expansion. |
| StileProjectCom.getdllink, StileProjectComDecrypter | pages.rs stile follows matching embeds, extracts MP4 sources, desktopFile or file, and checks removal and sponsor markers. No obfuscated KVS or remote script execution. |
| StreamrecorderIo.getPluginContentURL, handleFree | Clip and recording routes. Clip IDs retain the Java prefix. AccountRequired. No recording resolution properties. |
| SuicidegirlsCom.requestFileInformation, handleFree | pages.rs html checks the public title and slug, then requires an account for transfer. No crawler image links. |
| SwisstransferCom.handleDownload_D, handleDownload_DL, SwisstransferComFolder | api.rs swiss reads legacy metadata, file size and download host. Multiple files use the server ZIP with one nonresumable chunk. inertia handles a single modern file and requests its signed URL only at open. No media probe consumes a credit. Exhausted credits and expiration give NotFound. Password prompts give Restricted. Modern multi-file transfers give Unsupported. |
| TeraboxCom.getFID, handleFree, TeraboxComFolder | Share and file URLs retain query state and use fsid when present. Anonymous availability is uncheckable in Java and maps to AccountRequired here. |
| TvnowDe.handleFree and decrypter/TvnowDe | Single episodes, films and deep links on the three country domains map to Unsupported. No internal decrypted scheme, subscription, DRM or manifest processing. |

## Checks and differences

A temporary Java harness compiled the original URL expressions and Plugin.buildHostsPatternPart with the relevant domain per sample. Pattern.CASE_INSENSITIVE and Matcher.find matched 24/24 public inputs from tests.rs CASES, GATED, the Ronemo video and the TVNow episode. This checks Java routing only. It does not run Java download handlers.

The Rust routing test checks aliases, canonical URLs, IDs and rejected inputs. Loopback exercises 15 progressive file cases with synthetic HTML and JSON, a separate all-404 run, byte ranges, cancellation, authentication headers, transfer restrictions and cross-domain rejection. No live requests or application dispatch replay. Registration is deferred.

network.rs restricts additional API headers to the precise endpoints, following the scoped transport in hosts_wave6_a/network.rs. Ordinary pages and media use hostweb. Redirects are bounded, unrelated domains and ports are rejected, and unlisted CDN hosts can fail. Media probes use a bounded GET prefix instead of Java HEAD. HLS and DASH are rejected by URL, MIME or body prefix. The pack does not implement account login, CAPTCHA solving, provider-wide pacing, persistent state or global quality settings.
