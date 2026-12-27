# Wave 7 F standalone hosters

JDownloader, Copyright (C) 2008, 2009, 2010, 2013, 2016, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. Original notices remain in the sources.

Reference behavior from svn_trunk/src/jd/plugins/hoster/*.java before implementation. Annotation URLs and getLinkID map to links::parse. PluginForHost.getLinkID defaults to the matcher URL. BrowserAdapter.openDownload without flags disables resume and uses one chunk. requestFileInformation and handleFree map to Visit::extract and File::download.

| Java class | Domains | Expected offline fixture behavior |
| --- | --- | --- |
| SnotrCom | snotr.com | Missing video is offline. Source requires HLS and FFmpeg, unsupported here |
| MojeVideoSk | mojevideo.sk | First vHash, vEx and rvid construct the cache01 MP4 |
| FileKareliaRu | file.kareliadecrypted.ru, file.karelia.ru | Strip numeric suffix for folder lookup, Russian total size and ZIP link, no resume |
| GayTubeCom | gaytube.com | Prefer 1080 over 720 flashvars, strip title suffix |
| GoogleGroups | googlegroups.com, groups.google.com | Group files table, omit gda, one nonresumable transfer |
| VPornoTv | vporno.tv, vmedia.tv | playerConfig XML, MP4 or FLV fallback |
| AmunetCloud | amunet.cloud | Unchecked name, jwt.php cookie and repeat upload GET without resume |
| HundredTwentySixDiskCom | 126disk.com, 126xy.com, 126xiazai.com | Numeric ID, rfview to fileview, timed download.php, no resume |
| TrailersAppleCom | appledecrypted.com, apple.com (trailers.apple.com) | Correct host, QuickTime request, follow MOV pointer |
| OneTwoThreeVideoNl | 123video.nl | titlerow and stream host, extension from URL |
| TenFilesCom | tenfiles.info, tenfiles.com | Normalize to .com, US language, removed markers override metadata, CAPTCHA required |
| VitaminoGretmenCom | vitaminogretmen.com | Both paths, name and _docs or file source |
| PhotobucketComDirectImages | directimages.photobucket.com, iN and hosting.photobucket.com | Self referer, nonresumable image |
| ShareGadgetCom | sharegadget.com, leteckaposta.cz, mysharegadget.com | Shared ID, decimal comma, download-link, one resumable chunk |
| GlobalFilesNet | global-files.net | Raw ID, #FileProperties, /Save/ and one-hour media 403/404 wait |
| XkcdCom | xkcd.com | ctitle without trailing periods, hotlink, reject JavaScript comics |

## Scope and differences

The URL-only API has no crawler state. FileKareliaRuDecrypter generates a random suffix and sets plainfilename, partlink and singlefile separately. File::karelia_part accepts that filename, uses folder plus filename as the ID, matches a decoded data-href leaf in a multi-file listing and falls back to the sole data-href for a single file. The URL-only path follows the hoster's archive branch, which the current Java crawler disables. Apple takes a resolved trailer URL and uses it as the fallback referer. Crawler quality preferences and the original referring page are unavailable.

As in Wave 6 F, requests require HTTPS and per-site destination checks, including redirects. Input matching accepts HTTPS for Java's HTTP-only GayTube and GoogleGroups patterns, full VPorno slugs, corrected Apple media URLs and the real Karelia host with a numeric suffix. Unlisted third-party CDNs are rejected. GoogleGroups looks up one group at a time and normalizes the decoded filename to form encoding, dropping the query. IDs without a Java override use the input URL after hoster corrections, before HTTPS normalization.

The shared Api supports GET and POST. MojeVideo and xkcd use bounded-prefix GET checks in place of HEAD. The 123video check inspects the probe response itself because the Java code refers to an unset download object. Amunet metadata is unverified until download. Snotr stops at the HLS source and does not fetch manifests, estimate size or run FFmpeg. TenFiles stops before submitting a CAPTCHA. Unknown retry durations use RateLimited(None). The 126disk MD5 is exposed as metadata without queue integration.

## Evidence

The custom tests.rs cases compare the source expectations above with local TCP fixtures. The online fixture mode refers to successful synthetic responses on 127.0.0.1 only. The focused run passed URL and marker cases and both loopback modes, including 14 direct paths, range bodies, cookies, QuickTime and image headers, 126disk metadata, named Karelia selection and GlobalFiles temporary failure. No live checks, Java runtime replay, provider registration or full application parity claim.
