# Wave 9 D

Java source baseline in svn_trunk/src/jd/plugins/hoster. See requestFileInformation, getLinkID and handleFree plus the sibling decrypter classes for real URLs and crawler fields. JDownloader, Copyright (C) 2008, 2009, 2010, 2012, 2013, 2017 JD-Team support@jdownloader.org. GNU GPL version 3 or later where specified by the originals, without warranty. MetArtCom has no file header. PimpRollHostedTube by raztoki.

- MetArtCom 50772
- MissavCom 49038
- MotherLessCom 52927
- MydirtyhobbyCom 50050
- MyzukaClub 48261
- NaughtyamericaCom 51007
- NhentaiNet 52822
- ORFMediathek 54336
- OffCloudCom 52625
- OncamMe 49243
- OneTwoThreePanCom 52904
- OxyCloud 50224
- PCloudCom 51789
- Paste2Org 46885
- PastebinCom 49212
- PervcityCom 52465
- PhotobucketCom 48644
- PimpRollHostedTube 47895

## Standalone behavior

The Java revisions above identify the source baseline. In this directory, links.rs implements HostPlugin annotations, getAnnotationUrls, correctDownloadLink and getLinkID. The free paths below correspond to requestFileInformation and handleFree. Names under decrypter refer to svn_trunk/src/jd/plugins/decrypter. Tests in tests.rs use synthetic data. No Java executable, live site, authenticated session or unified application dispatch was exercised.

| Java class and dependent entry point | Rust path and offline contract |
| --- | --- |
| MetArtCom, MetArtCrawler | links::parse keeps each brand and combines the UUID and quality for film and photos. Visit::html reports AccountRequired for a direct API link. Java marks the check uncheckable and needs a subscription to open it. |
| MissavCom, MissavComCrawler | Visit::html validates dvdId for /dm1/en/demo-2 and uses the page title. Opening a self-hosted HLS video returns Unsupported. |
| MotherLessCom, MotherLessComCrawler | Visit::mother chooses video or image, prefers 720p before generic sources and keeps an existing title extension. A1 resolves to Film_ A1.mp4 with resume, A2 to A2.png without resume. Both use one chunk. Removed items return NotFound, subscriber and friend restrictions return AccountRequired. |
| MydirtyhobbyCom | Visit::html checks the profile video title without login and retains the numeric video ID. Purchased downloads require an account. |
| MyzukaClub, MyzukaClubCrawler | Visit::song rewrites old hosts, reads the Cyrillic size and selects dl, Download, Play or the AJAX fallback. Song 15 yields Song.mp3 and 1572864 bytes of advertised size. File::transfer follows redirects with one resumable chunk. |
| NaughtyamericaCom, NaughtyamericaComCrawler.getVideoUrlFree | Real scene URLs select the public trailer on www. Visit::html reads the file field. clip-12 uses one non-resumable chunk. No member variants or internal rewritten domains. |
| NhentaiNet, NhentaiNetCrawler | Visit::html uses single page URLs only. Gallery 8 page 1 resolves to 8_1.webp. It keeps the fallback ID and actual extension with one non-resumable chunk. |
| ORFMediathek.TYPE_AUDIO | Visit::html reads the article heading, follows data-audio 18 to the bits API and returns News.mp3 without ranges. Other Java variants need playlist properties, quality, language and segment information absent from a standalone URL. |
| OffCloudCom | Java has an empty file annotation and requires an account for multihost use. Only the service root is recognized to return AccountRequired. Arbitrary account paths and other providers' URLs are excluded. |
| OncamMe | Visit::oncam normalizes /embed/12 to /12/ and builds the six filev.php parameters. Opening skips the probe to preserve one-use URLs. Private videos require an account. |
| OneTwoThreePanCom, OneTwoThreePanComFolder.decryptIt | Visit::pan recovers file 4 from the initial share list, posts Etag, Size, ShareKey, S3keyFlag and FileID, supports encoded params and prefers the returned filename. item.bin has a two-chunk cap. Passwords return Restricted, 5112 returns AccountRequired and 429 waits 180 seconds. No pagination, nested folder crawl or MD5 field in Info. |
| OxyCloud | Visit::oxy accepts oxy.st and the download prefix. XYZ follows the intermediate token to /get/ and yields test.zip with one resumable chunk. Missing identifiers are offline. |
| PCloudCom, PCloudComFolder.decryptIt | Visit::pcloud chooses the regional API, calls showpublink and getpublinkdownload for a single public file and uses the first returned host. Share abc yields report.pdf. The stable URL ID uses the share code because the file ID only arrives from the API. Folder archives and account operations are excluded. Passwords return Restricted and owner or premium requirements return AccountRequired. |
| Paste2Org, AbstractPastebinHoster.handleFree, Paste2OrgCrawler.crawlMetadata | Visit::paste collects highlighted line text and File::transfer serves the UTF-8 post with CRLF separators. P2.txt contains four bytes. The File post field holds the extracted paste locally. |
| PastebinCom, PastebinComCrawler.crawlMetadata | Visit::paste normalizes raw, print, report and download forms. It checks the report marker and password form before /dl/PB. File::probe_media reads the server filename and size with a PB.txt fallback. Neither paste host resumes. |
| PervcityCom | Visit::html accepts trailers across six brands, extracts the relative MP4 and converts good-day to good day.mp4. Scenes require an account. |
| PhotobucketCom, PhotobucketComAlbum.prepBr | Visit::photo uses GetPublicImage and GetDirectVideoLinks for videos. The fixture checks photo.jpg and clip.mp4 with a self-referer and one resumable chunk. GraphQL errors map to NotFound. The shared transport allows Origin and Referer but rejects the two Apollo client identification headers, so those are omitted. |
| PimpRollHostedTube.t and constructUrl | Visit::hosted supports 471 hosts, the contentadult and wankz exceptions, embedded URL correction and both player formats. Movie.mp4 selects 1080p over 240p. A free video limit waits three hours. |

## Verification boundaries

The public check, open, download and open_range functions share Wave 8's scoped transport. Tests exercise 17 free cases with complete bodies, bytes 1–2 or range suppression, offline responses, cancellation, forbidden redirects and typed failures. The server binds an ephemeral local port and the child process receives JD_HOSTS_WAVE9_D_ALLOW_LOOPBACK. No external network is needed.

The transport exposes GET and POST. Metadata probes use bounded reads from GET in place of Java HEAD requests. This can consume a one-use link during a separate check. Targets and redirects must use HTTPS and belong to the site's allowed domains. Unknown CDNs are rejected. Challenges return CaptchaRequired, password gates return Restricted and manifests return Unsupported. No challenge solving, credential flow, stored link refresh, account mutations or stream processing is included. The pack is exported independently pending registration.

## Domains

metartnetwork.com, metart.com, sexart.com, alsscan.com, domai.com, eroticbeauty.com,
errotica-archives.com, eternaldesire.com, goddessnudes.com, lovehairy.com, metartx.com,
rylskyart.com, stunning18.com, thelifeerotic.com, vivthomas.com, straplez.com, analoverdose.com,
bangingbeauties.com, chocolatebjs.com, oraloverdose.com, pervcity.com, upherasshole.com, missav.ws,
missav.com, missavtv.com, motherless.xxx, motherless.com, mydirtyhobby.com, mydirtyhobby.de,
myzuka.club, myzuka.ru, myzuka.org, myzuka.fm, myzuka.me, naughtyamerica.com, nhentai.to,
nhentai.net, nhentai.xxx, orf.at, offcloud.com, oncam.me, 123pan.com, oxy.cloud, oxy.st, pcloud.com,
pcloud.link, pc.cd, paste2.org, pastebin.com, photobucket.com, 69hornytube.com, 70porn.com,
adult-lock.com, adultepass.com, adultxxx.xxx, africanfucktour.org, agirls.com, allasiantgp.com,
allhardcoretgp.com, americanporntube.net, angkorporn.com, apetube.eu, asianbdsmtube.com,
asiantranny.xxx, assfreeass.com, bangsisters.com, bedroomgraphics.com, beeg.be, beegltd.com,
belasnegras.com, bestporno.net, bestporntube.com, bigfullmovies.com, bindysbabes.com,
bisexualpornhdtube.com, bisexualpov.com, bisexualvideotube.com, bizzarevideotube.com,
blackpussyporn.net, blacksextube.net, blacktube.xxx, blackwhores.xxx, bondagefortress.com,
bondagevideos.xxx, boobworx.com, bootyspank.com, brazzerscasting.com, buddies.xxx, buddy.xxx,
bukkakecumshots.com, buttbashers.com, cambodiax.com, capitalpork.com, cartoonpornpass.com,
celebpornpass.com, cfnmthings.com, cloudhentai.com, clubsixtynine.com, cockhut.com,
cuckoldtubevids.com, daddylongtime.com, dailyhardcorestories.com, descargarpelisporno.com,
describe.xxx, dialastud.com, dirtymovie.com, dirtyweeman.com, djwhores.com, dominatrixescorts.com,
download-free-live-sex-cams.com, download-free-sex-chat.com, drfetish.org, drtubermovies.com,
dumpporn.com, ebonytubehd.com, enemapov.com, errvids.com, exclusivelesbians.com, explicit.com,
extremedr.com, fapple.com, farkingridiculous.com, farmerotica.com, feetpornvideos.com,
filmepornogratis.us, firsttimeanal.org, fistfullofcum.com, fraspi.com, freakofporn.com, free6.mobi,
free6clips.com, freeboobtube.com, freecartoonpornhdtube.com, freefuckvidz.xxx,
freegaypornhdtube.com, freelesbianpornhdtube.com, freemobilevidz.com, freepornfriend.com,
freepornproject.com, freepornvideos.name, freepornwhiz.com, freeprontube.net, freesex.info,
freesex22.com, freesexint.com, freesexonvideo.com, freesexpeeps.com, freesextube.xxx,
freesexvidio.us, freesmutclub.com, freetubes.xxx, freetubexxl.com, freexxx.org, freexxxx.xxx,
fuck-tube.org, fuck13.com, fucks.se, fukpics.com, full-porno.com, funsexteen.com, funsexworld.com,
galaxysex.com, gayasslickingvideos.com, gaycollegesex.com, gayflicks.com, gayinteracial.com,
gaymoz.com, gayrotica.com, gaytubehub.com, getmywomen.com, gigatube.com, girlstube.net,
gnomeporn.com, gonzoglamour.com, greatporndownloads.com, hankyporn.com, hardcoretwinks.com,
hctube.com, hd-porntv.net, hd-sextv.net, hentai-files.com, hentaianimehd.com, hentaionline.com,
hentaiporno.us, hentaiporntube.org, hentaisexvideos.pw, highpoweredpussy.com, homotube.nl,
hornyslutmoms.com, hotarabgirl.com, hotcamgirls.net, hoteighteen.com, hothsexd.com,
hotliveaction.com, hottube.xxx, hubdr.com, hugecockpornpass.com, hugedickpornpass.com, ifuck.se,
iizzi.com, impregnation.net, indian-sex.xxx, internetvideounravelled.com, ismytube.biz, itube.com,
japenxxx.com, jenavevejolie.com, jizz-on.com, jizzdr.com, joporn.com, juicypussytube.com,
justaveragesluts.com, khmer111.com, knepper.nu, kudtube.com, ladysnatch.com, lesbian-sex.xxx,
lesbianpussy.org, lesbianxxxvideo.com, lethalmobile.com, letsbangthebabysitter.com,
likepussytube.com, littlesexthings.com, livesexhq.com, loadedbox.com, lolylporno.com, lopussy.com,
loveinjection.com, lubebucket.com, malepornxxx.com, mamacitavideos.com, mangaporno.us,
maturehot.com, maximumpussy.com, maximumsexxx.com, mediastoragemadeeasy.com, menandmen.com,
milfboard.com, milfphoneporn.com, milfsporn.net, milftuba.com, milftube4u.com, milftubeporn.com,
milfucker.com, milfvideos.eu, milfvideotube.com, misiko.com, mobile-hentai-tube.com,
mobileanimepass.com, mobilecartoontube.com, mobilemilfpass.com, mofoscasting.com, mofoshub.com,
momsfuckteens.com, momspimptheirdaughter.com, movies-portal.com, moviesex.xxx, moviesexcams.com,
mphoneporn.com, mupp.se, myxxxplay.com, n-u-d-e.com, nakedmovienews.com, nashvilleporn.com,
nastyblog.com, nastyhub.com, nastyporntube.net, nausty.com, nobotv.com, nutten.ru, nxsnacksvip.com,
ogrishxxx.com, ohsluts.com, onlypornclips.com, orientalpornsearch.com, paris-porn.net, pcgn.com,
perfectplatinum.com, persiankittyvidz.com, pigyporn.com, pimptrailers.com, pinksvisual.com,
pipeporno.com, playwithmyforeskin.com, pleasureporn.net, plumppass.com, porm.com, porn-18.xxx,
porn-rabbit.com, porn-tube.com, porn69tube.com, pornadult.xxx, porndada.com, porndl.com,
pornfeed.com, porngoldmine.com, porninfo.com, pornmegaplex.com, pornoactual.com, pornoextra.com,
pornostartryouts.com, pornotube.xxx, pornotube21.com, pornpalazzo.com, pornpeer.com, pornporky.com,
pornrss.com, pornsexlinks.com, pornsitepros.com, pornstargalore.net, pornstarpassion.com,
porntoonz.com, porntube10.com, pornvideon.com, pornvideos10.com, pornvie.com, porrfilmer.biz,
porrfilmer.mobi, porrfilmgratis.se, primalsexvideos.com, privatepornlinks.com, pron.co,
pronhubltd.com, pussyblog.com, pussyfights.com, qualitypink.com, r89.com, ratedpornpremium.com,
ratedx.eu, ratedxmoney.com, realitylist.com, realitystation.com, reallywildteens.com,
redgayporntube.com, redhotdudes.com, redtube-com.info, redzonetube.com, reet.com, rubguide.com,
rudeboobies.com, safesextube.com, sarahpalinsextape.org, screwmyspouse.com, screwshack.com,
sergeantstiffy.com, sessovideo.us, sex-cake.com, sex-film.se, sex-porno-pics.com, sex-videos.se,
sex.biz, sexadult.xxx, sexclicks.com, sexdgbbw.com, sexernet.com, sexfilmer.nu, sexfilmer.se,
sexfilmsxxx.us, sexfreevideos.xxx, sexgratisxxx.us, sexhamster.co, sexkate.com, sexlifetube.com,
sexmom.org, sexmovielibrary.com, sexmovieporn.com, sexmovieshd.com, sexmoviesxxx.com, sexmum.com,
sexmys.com, sexostube.com, sexparty.tv, sexpc.com, sexroots.com, sexstarclub.com, sextapexxx.com,
sexthings.com, sextube-6.com, sextvnews.com, sexualexploits.com, sexualurges.net, sexvidmovs.com,
sexwebs.com, sexxxx.xxx, sexyandold.com, sexyanimevideos.com, sexyenema.com, sexyrhino.com,
shafty.com, shaftytube.com, sharmota.com, simplybabes.com, skullfucktube.com, slutloads.us,
smalldickbanger.com, smalldickfuckers.com, smutboss.com, smuthouse.com, smutshelf.com,
soyouthinkyoucanscrew.com, strapon.se, straponlesbians.us, stream-online-porn.com, sugarmanga.com,
super-porno.com, superxvideos.net, swedexxx.com, sweetchocolatepussy.com, swesex.se,
swingersmag.com, swingerstube.net, swingersx.com, syntheticheroin.com, tastyblackpussy.com,
teabaggingpov.com, teamforbidden.com, teenbdtube.com, teenporn2u.info, teenpornocity.com,
teensteam.com, teenvideos.com, thefreeadult.com, thefreeasian.com, thefreepornreport.com,
thehotbabes.net, themeatmen.com, themostgay.com, thepornlegacy.com, thesexlotto.com,
thestagparty.com, throatpokers.com, thumblordstube.com, ticklingpov.com, tnaflix.eu,
toonfucksluts.com, topfemales.com, topsecretporn.net, totalfetish.com, totallytastelessvideos.com,
traileraddicts.com, tramplepov.com, tube4jizz.com, tube75.com, tubegalorexxx.com, tubewetlook.com,
ultimatestripoff.com, ultramoviemadness.com, undercoverpussy.com, usagirlfriends.com, video18.com,
videofetish.com, videolivesex.com, videosp.com, videoxxxltd.com, vidsvidsvids.com, vidxpose.com,
vidz.info, vidzmobile.com, vietnamsextube.com, vip-babes-world.com, vodporn.eu, vudutube.com,
wankbucket.com, watchbooty.com, watchpornvideos.com, watchsex.net, wetandsticky.com, whoores.com,
whorebrowser.com, wltube.com, worldsbestpornmovies.com, x-movies.xxx, x-video.xxx, xblacktube.com,
xcon3.com, xfree.xxx, xmovielove.com, xnxxltd.com, xnxxx.eu, xnxxxltd.com, xpoko.com,
xpornografia.us, xpornohd.com, xporntube.us, xsex.xxx, xtube.mobi, xxnxltd.com, xxx-18.xxx,
xxx-con.com, xxxbfs.com, xxxcartoonz.com, xxxcebu.com, xxxcreampie.org, xxxdn.com, xxxfilms.xxx,
xxxgaytube.com, xxxhardcore.us, xxxhardcorexxx.com, xxxhelp.com, xxxin3d.com,
xxxlesbiansexvideos.org, xxxlinkshunter.com, xxxmobiletubes.com, xxxpornvideos.us, xxxpornx.xxx,
xxxpromos.com, xxxslutty.com, xxxthailand.net, xxxvidz.org, xxxxn.com, youjizz.net, youjizz66.com,
youjizzltd.com, youlorn.com, youpronltd.com, yoursmutpass.com, yozjizz.com, zadmo.com,
zippyporn.com, contentadult.com, wankz.com
