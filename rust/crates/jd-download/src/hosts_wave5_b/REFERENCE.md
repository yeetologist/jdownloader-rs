# Wave 5 B standalone hosters

JDownloader, Copyright (C) 2009, 2010, 2017 JD-Team support@jdownloader.org. The Java sources with file notices use GNU GPL version 3 or later, without warranty. FiledoNet has no separate file notice. The originals remain under `svn_trunk/src/jd/plugins/hoster/`.

`links.rs` uses each listed Java class's `@HostPlugin`, `getAnnotationUrls`, `getFID` and `getLinkID` where present. The original URL is the fallback in `../PluginForHost.java::getLinkID`. The standalone `File` methods dispatch the Java `requestFileInformation` and anonymous `handleFree` flows as follows.

| Java class | Rust entry point | Behavior exercised by synthetic fixtures |
| --- | --- | --- |
| PrimeplusPro | files.rs prime | Token cookies, file metadata, premium restriction and guest download with a supplied challenge response |
| TropicShareCom | files.rs tropic | Size and name, time POST, UID download and CAPTCHA |
| BatoTo | pages.rs html | Reader aliases, title and comics image |
| YourporntubeCom | video.rs video | Slug, MP4 and unsafe filename characters |
| TokyvideoCom | video.rs video | Embed title, MP4 and adaptive-only rejection |
| YapfilesRu | pages.rs yap | Show URL rewrite, Russian title and HQ token |
| FileskachatCom | pages.rs html | Russian file metadata and getfile path |
| XiaoshenkeNet | video.rs xiao | Reversed ID and highest quality bit |
| PeekVidsCom | video.rs video | Highest progressive quality and deleted video |
| ModelKarteiDe | video.rs model and apply_modified | Language switch, photo title, modification date and access restriction |
| VineCo | files.rs vine | Archive JSON and description |
| RecordbateCom | File::inspect and video.rs video | Avoid page access on check, then resolve MP4, reject HTML and external redirects |
| FiledoNet | files.rs filedo | Batch API file ID, status, encrypted name and byte size only |
| GrabItShareCom | pages.rs grab | Report title, form POST, transfer and bandwidth limit |
| CloudgenicNet | pages.rs html | Title, JavaScript location and account status |
| OpenDriveCom | files.rs drive | od.lk rewrite, AJAX metadata and website fallback |

The custom Java check used `java.util.regex.Pattern` with case-insensitive matching on the annotation expressions and domain lists extracted from these sources. All 16 positive URLs in `tests.rs::CASES` matched. The Rust loopback replay is separate. No Java application replay, live site check or provider integration was performed.

Primeplus reads the client credential from `JD_PRIMEPLUS_CLIENT_SECRET` and the manual response from `JD_PRIMEPLUS_CAPTCHA`. No credential is embedded. Filedo's `decryptFileName` and `decryptFile` require AES-CTR, unavailable through the crate's current direct dependencies. Resolution stops before publishing encrypted bytes. No account login, persistent direct URL cache, automatic CAPTCHA handling or adaptive playback is provided. The shared API uses GET probes in place of Java HEAD requests. Media must use HTTPS and an allowed host. Legacy plain HTTP downloads and unknown CDNs can fail.
