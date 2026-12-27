# Gallery and chapter discovery

Behavioral references in svn_trunk/src/jd/plugins/decrypter, entry point decryptIt. Copyright (C) 2008, 2009 JD-Team support@jdownloader.org, GPL-3.0-or-later, without warranty. Domain and API constants also come from the matching hoster classes.

* BooruOrg, BooruOrgCrawler, GelbooruCom, GelbooruComCrawler, XbooruCom and Rule34Xxx emit view links from list IDs and advance pid. DanbooruDonmaiUsCrawler emits /posts/ IDs. Rule34PahealNet returns CDN links. SankakucomplexComCrawler uses keyset cursors and pool posts.
* EHentaiOrgCrawler follows p to /s/ links. NhentaiNet and NhentaiNetCrawler emit numbered reader URLs from HTML or v2 pages. HitomiLa reads galleryinfo and computes CDN paths with remote scripts. HitomilaTo uses data-src.
* PixivNetGallery separates profile, bookmarks, artwork pages and ugoira. PixivNetSketch follows _links/next/href. MangadexOrg uses manga feeds, cover lists and chapter metadata followed by at-home data.
* HentaiFoundryComGallery expands profiles and paged thumbnails. Hentai2ReadCom expands chapters and image arrays. HentaiReadCom follows read-now to preloaded images. WebtoonsCom distinguishes list episodes from viewer images. Open3dlabComCrawler finds projects and mirror downloads. GetComicsInfo extracts post links. ComicOnlineFree separates chapter anchors from numbered images.

## Offline checks and limits

A custom Java harness compiled all 24 unmodified classes, collected DecrypterPlugin.urls or getAnnotationUrls and ran Pattern.lookingAt against 25 positive URLs from dec_booru_manga/tests.rs. Every class matched at least one input. Neither API URL (api.mangadex.org/chapter/abc and sankakuapi.com/posts/keyset) matched. This checks routing on those inputs only.

Three original decryptIt methods ran against synthetic loopback responses. HitomilaTo /g/1 converted /galleries/1/1t.jpg to /galleries/1/1.jpg, GelbooruComCrawler returned index.php?page=post&s=view&id=13 for p13 with tag a, and WebtoonsCom viewer title_no=1&episode_no=3 returned https://cdn.test/b.jpg. Crawler::parse_page and posts use HTTP URLs without the Java directhttp wrapper. Rust tests replay other requests through hostweb::Api, including pagination, metadata, duplicate filtering, referers and cancellation.

The public crawl API has no account or plugin settings. Danbooru and Rule34 use anonymous HTML. Account APIs, archive downloads, site-specific login flows, mirror preference selection, Java filename properties and configurable variants remain outside this replay. Hitomi uses a restricted gg.js routing table parser instead of executing remote scripts. Changes to the CDN algorithm may require an update. No live, full application or exhaustive Java parity check was performed. Registration in providers and collection is a separate integration step.
