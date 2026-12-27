# Wave 6E source comparison

The references in svn_trunk/src/jd/plugins/hoster are JDownloader, Copyright (C) 2009, 2012, 2017 JD-Team support@jdownloader.org, GPL-3.0-or-later. The annotations and getAnnotationUrls feed links::parse. PluginForHost.getLinkID defaults to the input URL when no ID is stored. Mangafox returns the path after manga/. Likee short links and Milfzr slugs acquire numeric IDs after lookup.

Java requestFileInformation and handleFree behaviors selected for offline replay

- YimuheCom reads file metadata then requires a challenge on down. StudfilesNet calls checkDownloadStatus. Neither resumes.
- DoodriveCom submits f, data, up to two CSRFToken forms and direct-downloader. Up2shaRe follows token then send. MakinaManiaCom checks attachments directly and uses the filename header.
- NaughtymachinimaCom selects resolution and requires an account for private content. MilfzrCom ranks full above numbered sources. Al4aCom follows embed to a title page. BoysfoodCom checks the embed ID against its normal link. SextvxCom resolves the first MP4 source through a redirect or URL response.
- Mangafox requests chapterfun and concatenates pix with the first pvalue. VidyardCom handles both chapter schemas and secure players. LikeeVideo posts postIds and formats yyyy-dd-MM. Puls4Com resolves the video grid and prefers h3. SunoCom formats a UUID for its fallback. CoubCom expands share templates or checks share_video_status and waits 60 seconds.

Rust mapping and limits

CASES, fixture, other and variants in tests.rs exercise the native public File API with synthetic HTTP. files.rs handles documents, api.rs handles structured responses and Mangafox, and video.rs handles HTML players. This is a Java source comparison and a Rust loopback check. No JVM replay or live host verification was performed.

Only HTTPS destinations within the hoster's allowed domains are accepted. The shared hostweb transport supplies its own User-Agent, including on Puls4, and uses GET probes in place of HEAD. Likee dates use UTC. Mangafox unpacks dictionary substitutions without running page scripts. Interactive CAPTCHA, passwords and accounts return typed errors. The Yimuhe transfer fixture supplies an already available direct URL separately from the challenge fixture. Sessions and direct URLs are local to a resolution. The uniform Info API does not expose hashes or descriptions. Adaptive streams are unsupported.
