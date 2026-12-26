# Transfer host references

JDownloader, Copyright (C) 2009 JD-Team support@jdownloader.org, except UploadEe (2012) and FileDitchCom (2026). The host plugins carry the GNU General Public License, version 3 or later, without warranty. Original notices remain in the Java sources under `svn_trunk/src/jd/plugins/hoster/`.

The table records source-derived expectations from `getAnnotationUrls`, `requestFileInformation` and `handleFree`. Corresponding synthetic inputs and results are in `tests.rs`, principally `CASES` and `all_hosts_check_resolve_fetch_and_reject_errors`. Each success case resolves a four-byte file and fetches a partial response. The tests use a mock transport. No live requests, JVM replay or provider registry integration were performed.

| Java class | Rust function | Expected behavior and scope |
| --- | --- | --- |
| UploadEe | pages::upload | English cookie, file ID in download path, comma-separated sizes. HTTPS upgrade. |
| UfileIo | pages::form | CSRF field or cookie, slug and user-supplied verification token sent to generate_download. Premium access requires an account. |
| FileDitchCom | pages::ditch | Join JS string array. A proof-of-work page requires browser verification. |
| FilesFm | pages::files | Prime homepage, normalize to /f/, parse JS arrays. Use a ranged GET for incomplete metadata and torrent probes because hostweb lacks HEAD. |
| FilemailCom | rest::mail | Resolve short redirect, select single download or compressed archive. |
| JumpshareCom | pages::jump | Match list metadata by file ID and download from a Jumpshare subdomain. |
| SendgbCom | rest::send | Presign one unlocked file by key. Multiple files require crawler selection. |
| TransfernowNet | rest::now | Use both transfer ID and user secret, select one ID or combined archive. |
| FromsmashCom | rest::smash | Use decrypter/FromsmashComFolder.getToken and prepBR, then PUT to the default EU region. No cached crawler metadata. |
| EasyuploadIo | pages::form | Submit the regular token form. A site key requires a supplied CAPTCHA token. |
| DropmefilesCom | pages::drop_files | Parse the drag-out download descriptor and pending upload state. |
| TransferIt | rest::transfer | Use decrypter/TransferItCrawler's transfer lookup and single-file listing, then the hoster's node download. Use the node handle fallback because this crate lacks direct AES-CBC support for encrypted names. |
| GigafileNu | pages::giga | Use decrypter/GigafileNuFolderCrawler file IDs, page names and AJAX fallback. Support a single file or the combined ZIP. |
| ModsfireCom | pages::mods | Require the download marker, then use /d/ with one chunk. |

Password entry, premium login, crawler-specific selections, persistent direct URL caches and third-party CDN coverage remain outside this standalone implementation. Media URLs are checked on each hop. The FromSmash PUT uses a dedicated redirect-disabled request because the shared API only exposes GET and POST.
