# CyberFile (YetiShare) — Java reference, Rust port and verification

Scope: approved expansion to CyberFile only (`cyberfile.me`, alias `cyberfile.su`, optional `www.`). Public files, shared collections, folder hashes and legacy numeric folders with optional `sharekey`. Generic YetiShare behaviour is ported only where CyberFile uses it; no other YetiShare host is enabled.

## Java sources (read-only, unmodified)

| Source | Revision | Licence |
| --- | --- | --- |
| `svn_trunk/src/jd/plugins/hoster/CyberfileSu.java` | 47937 | GPLv3-or-later JD-Team header |
| `svn_trunk/src/org/jdownloader/plugins/components/YetiShareCore.java` | 54345 | No per-file header; covered by the JDownloader GPLv3 licence in `svn_trunk/ressourcen/license.txt` |
| `svn_trunk/src/jd/plugins/decrypter/GenericYetiShareFolder.java` | 53513 | GPLv3-or-later JD-Team header |

Callers and inherited defaults traced: `LazyPlugin` compiles plugin patterns `CASE_INSENSITIVE`; `jd.parser.Regex`/`containsHTML` use `CASE_INSENSITIVE | DOTALL`; `Plugin.buildHostsPatternPart` quotes domains; `SizeFormatter.getSize` uses decimal units unless `ib`/`ig` occurs; `PluginForDecrypt.getUserInput` asks `UIOManager` for crawler passwords.

### Recorded reference behaviour

- Hoster pattern `https?://(?:www\.)?(cyberfile\.me|cyberfile\.su)/(?!folder|shared|account|upgrade|faq|register)[A-Za-z0-9]+(?:/[^/<>]+)?` (the reserved lookahead is a case-insensitive prefix, so `/Folder1`, `/accountx` are excluded but `/terms` is a file id). Crawler pattern `/(folder/([a-f0-9]{32}|\d+(/…)?(\?sharekey=…)?)|shared/[a-z0-9\-_]+)`; numeric ids take the legacy branch first.
- Identity `cyberfile.me://<fuid>` (case-sensitive, ignores alias, `www.` and filename). Anonymous: resumable, 1 chunk, unlimited simultaneous downloads.
- Linkcheck: `GET https://www.<host>/<fuid>~i`, `checkErrors` on `?e=`, offline when the final URL lacks `~i` or 404, `scanInfo` name/size heuristics, `Status: Deleted` offline; any other error leaves the link online.
- Download: content page → `showFileInformation(<id>)` → `POST /account/ajax/file_details u=<id>&p=true` → optional `folderPasswordForm` (POST `folderPassword`, JSON `success`) → continue link (`openUrl(…download_token=…)`, `source:`, quoted `download_token`, `/files/`, timers) or `triggerFileDownload(<id>)` → `/account/direct_download/<id>`; waits from `x-data`/`dlTimer`/`var seconds`; CAPTCHA forms are solved interactively in Java (not ported).
- `checkErrors`, `checkResponseCodeErrors` and `checkErrorsLastResort` tables (wait durations recorded in `fixtures/javafirst-providers.txt`).
- Crawler: `load_files` with `pageType=folder&nodeId=<id>` or `pageType=nonaccountshared&nodeId=` and `perPage=100`; breadcrumbs `btn btn-white` form the relative path and package; items from `dttitle…` blocks; subfolders `/folder/<32hex>` are emitted for re-crawl; `EMPTY_FOLDER` when nothing found; legacy `/folder/<digits>` parses `table#fileData` and falls back to the modern flow.

## Live smoke (approved resources only)

Bounded sequential harness outside the repository (raw TLS byte accounting via `ssl.MemoryBIO`, persistent ledger reserved before every request, host/path allow-list, redirect validation, 1 MiB page cap, 16 KiB media sample with cancellation, challenge stop). Only sanitized structural facts were recorded; no ids, names, tokens or bodies are committed.

| Probe | Requests | Result |
| --- | --- | --- |
| File info page, content page, `file_details` (×3 runs) | 9 | 200 HTML, session cookie, `showFileInformation`, `openUrl` with a `download_token` on a CyberFile media subdomain; no wait, CAPTCHA, password or hash offered |
| Media sample (`Range: bytes=0-16383`) | 1 | 206, `Accept-Ranges`, `Content-Range`, `ETag`, `Last-Modified`, no `Content-Disposition`; cancelled at 16 KiB |
| Shared collection landing + `load_files` | 4 | `nonaccountshared` session flow; root has one subfolder and no files |
| Subfolder landing + `load_files` pages 1–3 | 6 | 100 + 91 + 0 items; Java's `Next` regex yields `2` on page 1 |
| Total | 20 | 1,470,805 bytes including TLS overhead (limit 100,000,000); 1 cancellation |

Finding: `GenericYetiShareFolder` stops when the `Next` page equals `page + 1` (inverted condition), so Java imports only the first 100 of 191 files in that subfolder.
