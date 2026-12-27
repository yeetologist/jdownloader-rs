# Wave 6 B standalone hosters

JDownloader, Copyright (C) 2009, 2017 JD-Team support@jdownloader.org. The Java file notices specify GPL version 3 or later, without warranty. AppFrameIo has no separate file notice. Originals remain in svn_trunk/src/jd/plugins/hoster/.

Source trace before implementation. The Java annotations, getAnnotationUrls, correctDownloadLink, getFID and getLinkID determine links.rs. PluginForHost.getLinkID defaults to the matcher URL. The following requestFileInformation and handleFree paths determine the anonymous File behavior.

| Java class | Reference path and result |
| --- | --- |
| SeedrCc | Signed archive connection headers, two chunks. File IDs require login. |
| SoftPediaCom | Programming URL correction, file ID, dlinfo POST, US mirror then fallback and refresh. |
| UplodashCom | Token then referred metadata request and directToken download. |
| YouJizzCom | Embed correction, page to player, numeric progressive quality or legacy source. |
| CoolromCom | German metadata then dlpop with ROM ID. |
| GirlfriendvideosCom | User/id identity, relative MP4 or derived FLV. No size probe. |
| IvooxCom | Official download fragment or listen fallback, duration estimate at 96 Kibit/s. |
| AppFrameIo | ../decrypter/AppFrameIo.decryptIt takes first shared asset, original or successful H264. Quality qualifies the resolved ID. |
| GetsharedCom | Single name or archive fallback, password gate and handler/download form. |
| Top4topIo | Main domain, Arabic metadata, extension from ID, process form. |
| PixaBayCom | Dummy URL correction then free GIF or 1.333x/1x CDN source. |
| YoutvDe | Slug fallback only until login. |
| OboomIo | apiGetFileInfo POST, account required for transfer. |
| WorldClipsRu | First off row with Russian size units, account required for transfer. |
| MegaDpUa | Numeric ID plus MD5, password gate or hidden link, no resume. |
| TurboviplayCom | Title and unavailable markers, data-hash HLS master requires external media handling. |

## Offline evidence and limits

The synthetic inputs in tests.rs::CASES cover 16 Java hosters and 22 entry domains. The identities and aliases_and_names cases check URL corrections, IDs and filename safety. The loopback case runs exercise in separate processes for successful and missing resources. Twelve anonymous paths returned the four fixture bytes through File::fetch and accepted a range through File::get, with MegaDpUa returning all bytes because resume is disabled. OboomIo and WorldClipsRu returned metadata before AccountRequired. YoutvDe and ordinary SeedrCc file links returned AccountRequired immediately because Info cannot represent Java's UNCHECKABLE. TurboviplayCom returned metadata and Unsupported for HLS. The error cases cover passwords, captcha, waits, cancellation, offline markers, mislabeled HTML and cross-family redirects.

The standalone API has no credentials, challenge interaction, persistent direct-link cache, mirror preferences or quality settings. It uses the first Uplodash server, the default Softpedia mirror preference and the shared browser user agent for Oboom. Hostweb provides GET and POST, so connection checks use a streamed GET with a bounded prefix in place of Java HEAD probes. URLs use HTTPS and approved host suffixes. External mirrors or CDN domains outside those suffixes are rejected. Download-time filename changes after resolution are unavailable through this API. These are source comparisons and custom Rust checks only. No Java runtime replay, provider routing, application integration or live traffic was exercised for this family.
