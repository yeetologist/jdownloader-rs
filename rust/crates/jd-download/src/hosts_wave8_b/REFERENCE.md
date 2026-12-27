# Wave 8 B standalone hosters

JDownloader, Copyright (C) 2009, 2010, 2013, 2017 JD-Team support@jdownloader.org. GNU General Public License version 3 or later, without warranty. See original notices in svn_trunk/src/jd/plugins/hoster/.

The Java annotations, getAnnotationUrls, getFID, getLinkID and correctDownloadLink determine links.rs. PluginForHost.getLinkID defaults to the matched URL. File::inspect and Visit::resolve follow requestFileInformation and handleFree. The reference contracts below define the synthetic cases in tests.rs.

| Java source | Domain | Expected anonymous behavior |
|---|---|---|
| FreetpOrg | freetp.org | Bare ID, reject pages shorter than 200 characters, Russian name and size, HTTP engine/download.php, one resumable chunk |
| BestcamTv | bestcam.tv | Strip embed, breadcrumb or OG title, JS player HLS only |
| NubilefilmsCom | nubilefilms.com | nubilefilms scheme, OG title, trailer source or account required |
| VdiskWeiboCom | vdisk.weibo.com | HTTP only, input and size or fileDown.init, download_list |
| Free18Net | free18.net | URL ID, heading or title or slug, packed script or MP4 source |
| PicstateCom | picstate.com | URL ID, image_container, files URL or image alt and source, no resume |
| Unkn0wnCloud | unkn0wn.cloud | Centered name or Twitter title and size, submit file form without resume |
| ManHubCom | manhub.com | Heading or title, file/video, source or URL variable |
| VidbleCom | vidble.com | Bare ID, rewrite explore to HTTPS www show, OG image without resume |
| CloudUpCom | cloudup.com | HTTPS only, preloader and token headers, mydb file metadata then download route |
| PornezNet | pornez.net | Redirected slug title, player HLS only |
| BoobInspectorCom | boobinspector.com | Title, low or numeric quality |
| TransfilesRu | transfiles.ru | ID.zip, total size, DIP and UP_URL archive without resume |
| DctpTv | dctp.tv | URL ID, preloaded or pageProps media date and title, HLS only |
| XueqiupanCom | xueqiupan.com | Chinese name and size, AJAX load_down_addr1 or account required, two chunks |
| CollectionofbestpornCom | collectionofbestporn.com | Heading or title, source resolution then HD/SD then dl URL. Java overwrites the intermediate url/title match. |

## Verification boundary

The Rust loopback matrix uses one synthetic page per domain and checks the expected ID, canonical URL, name, size when available, complete bytes and Range/If-Range behavior. Each site also receives a 404 and a 403. Separate fixtures exercise deletion markers, missing trailers, broken video, captcha, delay and off-domain targets. This is a Java source comparison and custom offline replay. No live sites, Java runtime replay, provider registration or application queue integration were exercised.

The three HLS-only sites return metadata and Unsupported on open. No JavaScript or media tools run here. Free18 uses bounded token substitution for ordinary packed URLs, without nested replacement or script evaluation. The shared browser user agent replaces the legacy Chrome override. Canonical matching accepts only the annotated paths, ignores fragments and rejects queries. Media and redirects stay on host subdomains plus CloudUp’s cldup.com. External mirrors outside that scope are rejected. Forms are limited to same-origin inputs.

Metadata probes use GET and drop the body after headers because hostweb::Api has no HEAD. Direct links are resolved per visit without persistent cache. Vdisk selects the first mirror. The common Info type omits Vdisk hashes and Dctp descriptions. Xueqiupan uses one metadata visit before the AJAX request. CloudUp supplies optional token headers to Api. The shared transport rejects those names locally, so Net retries without them on invalid input. Servers requiring either token cannot be verified with this transport.
