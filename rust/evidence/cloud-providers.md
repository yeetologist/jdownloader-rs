# Wave 1 Cloud Providers: Google Drive and MediaFire

Branch `families/cloud-2jAsnFPf` from `faf84fc7e788871348ba460b483ff77f41fdd3ee` (local only, not promoted). Implements public anonymous file and folder adapters for Google Drive and MediaFire on top of the Wave 0 provider registry (`rust/evidence/provider-foundation.md`). No OAuth, hardcoded API credentials, private account login, CAPTCHA bypass, or IP-limit evasion.

## Workflows and acceptance checks

| Workflow | Acceptance check |
|---|---|
| Registry, IDs, aliases, lookalikes, caps, waits, history | `jd-download/tests/provider_contract.rs` (6/6), `jd-cli/tests/provider_contract.rs` (4/4) |
| Google Drive unit: URLs, `resourcekey`, quick linkcheck, confirm form, renewal, restrictions, paginated nested crawl, shortcuts, partial failures | `jd-download::googledrive::tests` (5/5) |
| MediaFire unit: URLs, aliases, `api/1.5` metadata, `data-scrambled-url`, renewal, malware/CAPTCHA/limit/private/deleted, paginated nested crawl, partial failures | `jd-download::mediafire::tests` (4/4) |
| End-to-end loopback CLI: folder expand, partial subfolder failure + independent retry, `resourcekey` preservation, virus-scan confirm, temporary URL renewal, HTTP 206 resume, SHA-256 verification, HTML error refusal, `/open?id=` redirect, multi-ID `/folder/id1,id2/shared` | `jd-cli/tests/cloud_providers.rs` (4/4) |
| Unmodified Java replay against synthetic loopback fixtures | `bash rust/tools/javafirst-cloud.sh` vs `rust/fixtures/javafirst-cloud.txt` |

## Java behavior recorded first (read-only `svn_trunk`, GPLv3+)

- `svn_trunk/src/jd/plugins/hoster/GoogleDrive.java` (`Copyright (C) 2013 JD-Team`, GPLv3+):
  - `getPluginDomains()`: `drive.google.com`, `docs.google.com`, `drive.usercontent.google.com`.
  - `getLinkID()`: `drive.google.com://<fid>`; `getMaxChunks()`: `-6` (6 chunks for normal files, 1 for Google Docs); `getMaxSimultanFreeDownloadNum()`: `Integer.MAX_VALUE`; `isResumeable()`: `true` for normal files, `false` for Google Docs.
  - `getFileResourceKey()`: preserves `resourcekey` query parameter on `uc`, `file/d/<id>/view`, and `X-Goog-Drive-Resource-Keys` WebAPI header.
  - `handleLinkcheckQuick()`: `POST https://drive.google.com/uc?id=<fid>[&resourcekey=<rk>]&authuser=0&export=download` with `X-Drive-First-Party: DriveViewer`, strips `)]}'` prefix, parses `fileName`, `sizeBytes`, `downloadUrl`, `scanResult`/`disposition` (`QUOTA_EXCEEDED`, `FILE_INFECTED_NOT_OWNER`, `DOWNLOAD_RESTRICTED`); 403 → private/account required; 404 → double-checks `file/d/<fid>/view` overview.
  - `findConfirmDownloadurlForm()`: resolves virus-scan warning links (`export=download&confirm=...`) or `<form id="download-form"|"downloadForm">` hidden inputs.
  - Wait defaults: `GoogleConfig.getWaitOnQuotaReachedMinutes()` = 60 min (3600 s); `getRateLimitWaittime()` = 5 min (300 s).
- `svn_trunk/src/jd/plugins/decrypter/GoogleDriveCrawler.java` (`Copyright (C) 2013 JD-Team`, GPLv3+):
  - Folder patterns: `/folder/d/<id>`, `/.*/folders/<id>[/<subid>]` (prefers 2nd ID when present), `/(?:embedded)?folderview?id=<id>`, `/open?id=<id>` (redirect probe to file or folder).
  - `crawlWebsite()`: extracts folder title, anonymous website key and optional `teamDriveId`, paginates `https://clients6.google.com/drive/v2beta/files` (`maxResults=50`, `nextPageToken`), resolves `shortcutDetails`, preserves `resourceKey`, dedupes by ID, and builds relative paths.
- `svn_trunk/src/jd/plugins/hoster/MediafireCom.java` (`Copyright (C) 2013 JD-Team`, GPLv3+):
  - `getPluginDomains()`: `mediafire.com`, `mfi.re` (`www.`/`app.` subdomains + direct CDN `download\d+.mediafire(?:cdn)?.com`).
  - `getLinkID()`: `mediafire.com://<fid>`; `getMaxChunks(null)`: `-15` (15 chunks); `getMaxSimultanFreeDownloadNum()`: `Integer.MAX_VALUE`; `isResumeable()`: `true`.
  - `checkLinks()` / `parseFileInfo()`: `GET https://www.mediafire.com/api/1.5/file/get_info.php?quick_key=<fid>&response_format=json`; parses `filename`, exact `size`, `hash` (SHA-256/MD5), `privacy`, `password_protected`, `delete_date` (treated as offline/removed); error codes `104|110|111|114` → not found, `173` → account required.
  - `handleDownload()`: hotlink check, `kNO`, `href=... id="downloadButton"`, `TYPE_DIRECT`, Base64 `data-scrambled-url`; surfaces `MalwareAdvisory`, `form_captcha`, `downloadp` password form, `limitReachedTTL`, `errno` codes (`320..388`, `394`, `999`), `download_repair.php` (300 s), and `Temporarily Unavailable` (1800 s).
- `svn_trunk/src/jd/plugins/decrypter/MediafireComFolder.java` (`Copyright (C) 2012 JD-Team`, GPLv3+):
  - `isFolderID()`: 13-char `[A-Za-z0-9]{13}`; supports `/folder/<key>`, `/?<key>`, and comma-separated multi-ID `/folder/id1,id2[/shared]` and `/?id1,id2`.
  - `crawlFolder()`: `folder/get_info.php` then paginated `folder/get_content.php` (`content_type=files` and `content_type=folders`, `chunk=1..N`, `more_chunks=yes`).

## Intentional differences from Java

- **Public anonymous only**: no Google OAuth, hardcoded API keys, Google/MediaFire account login, or private file download.
- **No evasion or bypass**: MediaFire's Java User-Agent/cookie rotation loop on `limitReachedTTL` is intentionally omitted; server rate limits and CAPTCHAs are surfaced as typed restrictions/waits.
- **Safety**: `grab::parse`, `collection::sanitize_url`, `direct::inbox_allowed`, `catalog::validate_url`, and `commands::queued_url` preserve only validated safe `id`/`resourcekey` parameters on canonical Google Drive URLs and canonicalize MediaFire query URLs; arbitrary query strings and tracking parameters (`usp=sharing`, tokens) are stripped. Redirects to `accounts.google.com` fail immediately as `Error::Private` without contacting the login host.
- **Partial failures**: nested subfolder failures during folder crawl keep good sibling rows and emit typed error rows (`Restriction::Private`, `Restriction::Removed`, etc.) for independent retry.

## Sanitized live bounded smoke (L6)

Authorized single metadata-only probes via `python3 ../../probe.py 1` (Google Drive) and `python3 ../../probe.py 2` (MediaFire) after Java tracing; temporary response files were inspected for structure only and deleted immediately:

- **Probe 1 (Google Drive public file)**: HTTP 200, 81,854 bytes HTML; confirmed `<title>`, `og:title`, `'id':'...','title':'...'`, `/view"...,"<size>"]`, `export=download`, `/drive/v2beta`, `/drive/v2internal`, and confirmed `accounts.google.com` appears in page chrome (validating Java's check on final redirect host rather than HTML substring).
- **Probe 2 (MediaFire public file)**: HTTP 200, 316,635 bytes HTML; confirmed `href=... id="downloadButton"`, direct CDN URL, filename/size elements, and confirmed hidden `passwordPrompt` markup exists on public pages (validating extraction of direct download links before falling back to active `<form>` `downloadp` detection).
- **Folders**: synthetic offline fixtures only (no live folder requests).

## Support levels and metrics

| Provider | L0 Recog | L1 Meta | L2 Crawl | L3 Resolve | L4 Synth Transfer/Resume | L5 App Integration | L6 Live Smoke | L7 Java Replay | Adapter LOC (impl / tests) |
|---|---|---|---|---|---|---|---|---|---|
| Google Drive | Supported | Supported | Supported (bounded nested + `/open`) | Supported (confirm + renewal) | Supported (loopback) | Supported (CLI + routes + waits + diagnostics) | Bounded metadata probe (file only; folder N/A) | Matched (`GoogleDriveCases`, 12 lines) | 1,778 / 278 |
| MediaFire | Supported | Supported | Supported (bounded nested + multi-ID) | Supported (4 extractors + renewal) | Supported (loopback + SHA-256) | Supported (CLI + routes + waits + diagnostics) | Bounded metadata probe (file only; folder N/A) | Matched (`MediafireCases`, 12 lines) | 1,340 / 219 |

Shared glue across `jd-download` and `jd-cli`: 19 files changed (+805 / -35 LOC, including `provider_cases.rs` and `transport.rs` provider header allowlist). No new crate dependencies.

## Remaining gaps / manual follow-up

- Live end-to-end file transfer and live folder crawl remain unverified by policy (metadata-only single public file probes only).
- Google Drive video stream transcode/HLS fallback and Google Docs format selection UI are not ported (Google Docs default to `.zip` export matching Java default).
- MediaFire interactive password submission on password-protected files is surfaced as `Restriction::Password` rather than prompting.
- Desktop UI renders routes and typed restrictions via existing `links --json` and `troubleshoot --json` contracts (verified via `JD_DESKTOP_TEST_CLI`), without new desktop panels or Swing replay.
