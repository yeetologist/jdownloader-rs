# Wave 4 F standalone hosters

JDownloader, Copyright (C) 2008, 2009, 2010, 2012, 2014 JD-Team support@jdownloader.org. GNU GPL version 3 or later, without warranty. OracleCom has no separate file notice. Original notices remain in svn_trunk/src/jd/plugins/hoster.

Source comparison of @HostPlugin, getAnnotationUrls, correctDownloadLink, getLinkID (including PluginForHost's URL fallback), requestFileInformation and handleFree. The cases in tests.rs exercise links.rs and the Visit methods below. An isolated JVM check compiled the 16 original hosters and matched the 14 CASES inputs with their annotation or getAnnotationUrls patterns using case-insensitive Java Pattern.matches. All 14 matched. The F95zone attachment and Trinimixzone forum examples in identities both failed to match, as in Rust. This custom check covers URL recognition only. Metadata, IDs and transfers use source comparison and offline Rust tests. Live availability, account sessions, persistent direct URL caching and application registration are unverified.

| Java class | Rust behavior |
| --- | --- |
| MvpdjCom | song uses the dj1234 music info page, stream and mvpdj_com ID |
| RtveEs | rtve uses API publication state, date and title. Legacy encrypted resource exchange unsupported |
| ShutterStockCom | stock uses English page and free preview only |
| FocusDe | focus prefers Delight renditions then structured video and HD/SD URLs |
| HuabanCom | pin checks content ID and Next.js file key |
| DoubleJNetAu | radio uses AAC or programme API and MP3 fallback. HLS unsupported |
| FileHorseCom | horse follows download page and form. External sites restricted |
| PlayerBfiOrgUk | film distinguishes paid and HLS-only |
| SeventySevenFileCom | disk follows redirects and file_pwd metadata form. Anonymous downloads require captcha |
| F95zoneTo, TrinimixzoneCom | No annotated file URLs. Java check and free methods throw plugin defect |
| XupIn | xup submits anonymous form, stops on password or captcha |
| OnlineTvRecorderCom | recorder uses Berlin night window and reports queue refresh to scheduler instead of sleeping |
| UuploadIr | upload retries empty linkbuild once |
| OracleCom | URL metadata only. Anonymous resolution requires an account |
| MyMailRu | mail follows embeds, AJAX and signed best video. Synthetic image links require missing crawler properties |

Transfers validate each redirect within the host family, use bounded GET probes in place of HEAD where size is needed, and reject HTML and adaptive streams. The tests use synthetic loopback content only.
