# Wave 5 F standalone hosters

JDownloader, Copyright (C) 2009, 2010, 2012, 2013, 2017 JD-Team support@jdownloader.org. The file notices in the original sources specify GNU GPL version 3 or later, without warranty. Originals remain under `svn_trunk/src/jd/plugins/hoster/`.

Reference trace before implementation. `links.rs` follows the annotations, getAnnotationUrls, getPluginContentURL and getFID. The default PluginForHost.getLinkID returns the pattern URL for AnimeggOrg, WikiFortioCom and FrancetelevisionsFr. File.check and File.resolve correspond to requestFileInformation and handleFree, with File.fetch performing the transfer.

| Java source | Expected anonymous path |
| --- | --- |
| AnimeggOrg | Embed fallback, videoSources, AnimeggOrgConfig default 1080p then highest |
| DluploadCom | FileDetail, RedirectCookies, FilePage2, CAPTCHA form |
| EpubbooksCom | Crawler mainlink, JSON downloads POST, returned ID/file |
| FrancetelevisionsFr | Synthetic decrypted link, k7 metadata and DRM, debug branch mp4-dp |
| WikiFortioCom | Expired and password markers, encoded download POST |
| ImgbankCz | English cookie and image_src |
| AnonServices | Lowercase files API, deleted and banned flags, download with optional file_pw |
| ZoomUs | Share info, recording info, permission checks and viewMp4Url |
| RealGfPornCom | Video title, source alternatives, membership |
| TeenpornocityCom | Open Graph title and ID stream |
| LiteroticaCom | Author and title, paginated stories API and TextDownloader page markers |
| WhatBoysWantCom | Photo or video name, img-fluid or stream, sign-up |
| YourfilestoreCom | Filename cleanup, session-bound get/file |
| VidguardTo | Download page, interactive challenge, highest exposed quality |
| XfreeCom | Open Graph video and audio rejection |
| RuTubeRu | Decrypter play options, geo and offline detail, HLS or HDS variants |

## Offline checks and differences

A custom temporary Java harness loaded the original hosters through PluginClassLoader, applied the annotations to the 16 URLs in `tests.rs::CASES`, and called getLinkID on each match. All 16 IDs agreed with the Rust cases. The 27 unique names from HostPlugin and getPluginDomains agreed with ALL_DOMAINS. RuTubeRu has an empty annotation, so the harness used RuTubeRuDecrypter's match, which drops the trailing slash. AnonServices required an isolated DownloadLink.addHashInfo compile stub because the mirror lacks this method. The stub throws if invoked and was never called. This comparison covers URL matches and IDs only.

The custom Rust loopback cases exercise check, resolve, fetch, range policy, 404 and restrictions. They use synthetic pages and four-byte media, plus a two-page story with exact HTML markers. No Java transfer replay, live verification, provider registration or application integration is implied.

- The standalone URL API has no crawler properties or saved sessions. EPUBBooks uses the download landing page and its redirect as the book reference. RuTube accepts crawler-style video hashes and supports an explicit progressive MP4 if provided. The Java crawler's usual HLS and HDS variants return Unsupported. France TV supports the Java debug branch's clear mp4-dp path, with DRM restricted and adaptive formats unsupported.
- DLUpload requires a supplied JD_DLUPLOAD_CAPTCHA response for the form. VidGuard uses already exposed links or returns CaptchaRequired. There is no challenge solver, password prompt, account login or cached direct link. AnonServices supports file_pw and API metadata without optional website hash discovery.
- Page and media requests use HTTPS and site-specific allowlists. The shared transport uses GET with a bounded prefix check for Java HEAD probes and its standard user agent. Unknown CDN domains fail closed. Story assembly is limited to 1,000 pages and 32 MiB.
