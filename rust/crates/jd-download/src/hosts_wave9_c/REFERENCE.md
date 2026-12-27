# Wave 9 C

Behavioral references under `svn_trunk/src/jd/plugins/hoster` and sibling `decrypter`. Copyright (C) 2009, 2012, 2013, 2017 JD-Team support@jdownloader.org, GNU GPL version 3 or later, without warranty. MegaCrypter and LewdWebNet have no individual header.

The Java HostPlugin annotations and getAnnotationUrls define routing, with crawler domain groups and JoinPeerTubeOrg.getKnownDomains. PluginForHost.getLinkID falls back to the corrected URL. requestFileInformation and handleFree establish the expected free paths below.

## Standalone coverage

`domains.rs` lists the 54 non-PeerTube names followed by 2,029 sorted keys from `JoinPeerTubeOrg.getKnownDomains`. This is an offline source snapshot, with no availability assertions. `links.rs` handles alias groups, IDs and HTTPS normalization. `hosts_wave9_c.rs` provides the Wave 8 API, transfer checks and per-file range policy. `network.rs` scopes requests, cookies and redirects. Registration belongs to a later pass.

| Java class and related source | Rust path and expected example | Limits |
| --- | --- | --- |
| InstaGramCom, InstaGramComDecrypter | media.video resolves a public single post at /p/Ab_1/ to Ab_1.jpg or MP4, one chunk | Uses public Open Graph and video_url fields. No crawler media ID, story refresh, captions, multi-item carousel or account session. |
| IwaraTv, IwaraTvCrawler, IwaraTvConfig | media.iwara uses apiq image or video metadata, first image or highest src.view with X-Version. The dated fixture yields 2023-02-01_Jane Sky.mp4 | Private content needs an account. External embeds and custom filename schemes are outside this pack. |
| JoinPeerTubeOrg | media.peertube requests /api/v1/videos/ID, uses first official file then first downloadable playlist file, with date, instance, account and title | Only that instance may serve the download. HLS-only metadata can be checked but playback is unsupported. |
| JulesjordanCom, JulesjordanComDecrypter | media.video rewrites members to www trial, selects greatest movie_width or trailer source. Direct dl-number URLs are probed | No paid source renewal or login. |
| KamababaCom, KamababaComCrawler | media.video requires a self-hosted video marker, uses MP4/FLV source or contentURL, turns one-two into one two.mp4 | Other embeds are offline per isOffline. |
| KemonoParty, KemonoPartyCrawler | media.kemono accepts a single API attachment, plus direct data and thumbnail paths with getLinkID path or SHA-256 keys. One chunk | No text generation, multi-file expansion, revision selection or crawler state. |
| KhinsiderCom, KhinsiderComCrawler | pages.html probes direct audio or ZIP URLs on khinsider.com only | The Java host annotation is empty. Album navigation and donor login stay out of file routing. |
| KinkCom | media.video uses the highest trailer resolution from data-setup, producing 42_River.mp4 | No premium video source selection. |
| KoofrNet, KoofrNetFolder | pages.koofr reconstructs the folder ID and internal path from crawler-style /links/abc?path=%2Fdir%2Fa.txt and sets the share referer | Empty Java annotation. No short-link expansion, directory enumeration or stored password. |
| LeechpubCom | links.identify rejects standalone files on leechpub.com | Empty Java annotation, login-only companion. Java handleFree raises a plugin defect. |
| LewdWebNet | links.identify rejects standalone files on forum.lewdweb.net | Empty annotation and no free transfer in Java. The account helper is outside this file API. |
| LibGenInfo, LibGenCrawler | pages.libgen handles ads, item, get.php and comics, website fields, json.php book metadata and MD5 identity. No resume | Empty Java annotation. Limited to file-shaped inputs. No collection lookup, hash verification or arbitrary external mirrors. |
| LiteapksCom, LiteapksComCrawler | pages.apk reads a download href or base64 data-link, adds the Java three-hour token when needed and parses download-size-label | No app-page crawling. |
| LiveDriveCom, LiveDriveComFolder | pages.live decodes MTIz to 123, fetches metadata, checks deleted, then builds the content endpoint. No resume | Decoded IDs must be simple path components. |
| MajorgeeksCom, MajorgeeksComCrawler | pages.html follows the index.php download action with redirects, using tool_1 as the fallback name | External author sites, affiliate URL unwrapping and legacy details pages are excluded. |
| MassengeschmackTv | Direct dl and deliver files retain signed queries and allow one resumable chunk | No legacy play/live crawler URLs, subscriptions or HLS. |
| MegaCrypter | media.mega corrects %21, posts the info JSON to /api and maps name, size, password, expiry and error codes | Encrypted transfer requires a decryption stage absent from this response API. Opening it returns Unsupported and never exposes ciphertext as a file. |
| MeoCloudPt, MeocloudPtFolder | pages.meo supports direct responses, dl links, pick_file and cld.pt fallback. Password forms are restricted | Empty Java annotation. No folder traversal or password prompts. |

## Verification boundary

`tests.rs` exercises canonical URLs, IDs, rejected inputs, public check/open/download and byte ranges in an isolated process using synthetic loopback responses. A separate offline Java harness ran the original JoinPeerTubeOrg.getKnownDomains method. Its 2,029 sorted keys matched the Rust PeerTube slice exactly. Transfer tests are source-derived checks without live requests, full Java plugin execution, application registration or original port replay. The transport uses a checked GET for missing sizes in place of Java HEAD where needed. This can add a request and may reject a one-use link. Only known host families and selected CDNs are allowed. Unexpected origins fail closed. The pack does not solve challenges, authenticate users or run media tools. It reports AccountRequired, CaptchaRequired, Restricted, RateLimited, NotFound or Unsupported when recognized.
