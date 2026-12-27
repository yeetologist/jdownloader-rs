# Social and document crawler reference

Read-only sources in svn_trunk/src/jd/plugins/decrypter, decryptIt and its callees. Copyright JD-Team 2009 and 2013, GPL-3.0-or-later.

* TwitterComShorturls (also meta refresh), TumblrComShorturls, FacebookVideoShortURLs and PinterestComShorturl return Location. VKontakteRuShorturls unwraps the to parameter. The output destination is never requested by the shortener.
* InstaGramComDecrypter reads sidecar edges and carousel_media before display images. TwitterComCrawler reads extended_entities/media and video_info/variants. TumblrComDecrypter reads content and trail media and response/_links/next/href. PinterestComDecrypter uses hoster/PinterestCom.getPluginDomains, initialReduxState, BoardFeedResource, video_list and orig.
* FaceBookComGallery.crawlVideos and crawlPhotos read legacy HD/SD fields and image/uri. VKontakteRu uses showPhoto, data-photo-id and descending cache/url quality. OkRuDecrypter reads channel and playlist video IDs and album titles.
* ScribdComCrawler starts collection pages at zero and user pages at one. SlideShareNetDecrypter chooses the largest vertical-slide-image. IssuuCom and IssuuComCrawler resolve embed config and reader3 pages with four-digit numbering. GooglePhotos and GooglePhotosCrawler retain the share key on photo links and leave the file type unknown.

## Offline evidence and limits

A custom Java harness compiled the 18 unmodified classes and checked their annotations or getAnnotationUrls with Pattern.CASE_INSENSITIVE. All accepted the corresponding HTTPS examples in routes::site_host and tests.rs. Inputs included instagram.com/p/AB, x.com/u/status/1, a.tumblr.com/post/3, pinterest.it/pin/1, facebook.com/reel/18, vk.ru/wall-1_2, ok.ru/video/5, www.scribd.com/collections/1/demo, slideshare.net/slideshow/demo/22, e.issuu.com/embed.html#3/4, photos.google.com/share/abc?key=k and /A on each shortener.

Separate Java loopback replay of GooglePhotos.decryptIt and Rust documents::photos yielded package “June & July”, name abcdefghijklmnopqrstuv and /share/abc/photo/abcdefghijklmnopqrstuv?key=k. The same 302 Location https://example.test/abc was returned by Java t.co, pin.it, tmblr.co and fb.watch. Rust State::short tests Location with site-specific targets, refresh and VK forwarding. The other extraction checks use synthetic Rust hostweb fixtures only.

The pack handles public responses. social::crawl reads embedded GraphQL and syndication data without implementing authenticated sessions, Java guest token negotiation or arbitrary script execution. Pagination covers explicit next links, Tumblr API, Pinterest bookmarks and Scribd pages. Cursor-only timelines, VK and OK AJAX expansion, user-configured filename schemes and optional PDF hoster downloads remain incomplete. Issuu uses the newer metadata endpoint and stops at paywalled pages. The pack has no provider registration, full app replay or live validation.
