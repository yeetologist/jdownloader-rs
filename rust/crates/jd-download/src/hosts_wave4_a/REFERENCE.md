# Wave 4 A standalone hosters

JDownloader, Copyright (C) 2009, 2010, 2011, 2013, 2017 JD-Team support@jdownloader.org. The Java hosters with file notices use GNU GPL version 3 or later, without warranty. CopyCaseCom has no separate file notice. Original notices remain under `svn_trunk/src/jd/plugins/`.

The reference entries are `hoster/<class>.java`, including `@HostPlugin`, `getAnnotationUrls`, `getLinkID`, `requestFileInformation` and `handleFree`. Rust URL and identity handling lives in `links.rs`. The table maps the Java flows to methods on `Visit` in `files.rs` and `pages.rs`, or `File` in the parent module. The synthetic URLs, IDs and filenames in `tests.rs::CASES` drive `identities` and `loopback`. The latter runs `exercise` in isolated processes against a local HTTP server. The fixtures exercise metadata and HTTP 404 for every entry, full and ranged transfers for the ten direct cases, and typed errors for the remaining six. This is a source comparison and Rust replay only. JVM replay, live service behavior and provider registration remain unverified.

| Java class | Rust method | Expected outcome and limits |
| --- | --- | --- |
| IcerboxBiz | account_page | Nitrobit alias, Hebrew file metadata, account required |
| BrighteonCom | brighteon | Next.js date, channel and title. Sale requires an account. HLS returns Unsupported |
| PornxpNet | video | Highest MP4 height, primary ID domain pxp.news |
| CopyCaseCom | copycase | File or folder-aware API and ID, anonymous JSON download, time and size errors |
| OtrDatenkellerNet | otr | Validate filename, use direct link or completed ticket. Pending queue returns a 20-second retry delay to the caller. No internal long polling or global start spacing |
| MochaMy | mocha | Single share or folder entry metadata. Protected shares require a password and public transfers require Turnstile |
| JamendoCom | jamendo | Track-ID API, timestamp header and MP3 download without crawler playlist position |
| FexNet | fex | Recover the static URL from public root listings using decrypter/FexNet.java, up to 100 pages. No nested crawler context. Ignore ranges |
| ExtMatrixCom | matrix | Check links, inspect viewer and issue a link only if anonymous access is allowed |
| MegaloadOrg | account_page | Short code or lowercased GUID, public HTML metadata, account required |
| BiqleRu | inspect | Crawler scheme converted to HTTPS on allowed hosts. No crawler-based stale URL renewal |
| HatfileCom | hat | JD2 fileinfo with server transfer limits, account required |
| HypnotubeCom | video | Embed fallback and highest MP4 by sizes. Age gates return Restricted |
| PlaymateTo | playmate | Video metadata and stream API, HLS returns Unsupported |
| DesihoesCom | video | Embed or normal page and plain MP4 fallback. Encrypted-only sources return Unsupported. Normal IDs use the slash-prefixed slug from TYPE_NORMAL and Regex.getMatch(1) |
| PorndoeCom | porndoe | Original URL ID from PluginForHost, embed rewrite and highest MP4 from player JSON |

All requests require HTTPS outside loopback. Unlisted CDN hosts are rejected on each hop. Where Java uses HEAD, the shared Rust transport uses GET and drops the body after checking its prefix. Jamendo and Fex metadata use a bounded redirect-disabled client for headers outside the shared transport allowlist. No account login, challenge solving or password submission is included.
