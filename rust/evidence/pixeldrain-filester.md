# Native Pixeldrain and Filester Providers — Java-First Evidence

## Java References Traced

1. **Pixeldrain**
   - `svn_trunk/src/jd/plugins/hoster/PixeldrainCom.java` (GPL-3.0-or-later)
   - `svn_trunk/src/jd/plugins/decrypter/PixeldrainComFolder.java` (GPL-3.0-or-later)
   - `svn_trunk/src/org/jdownloader/plugins/components/config/PixeldrainConfig.java` (GPL-3.0-or-later)
2. **Filester**
   - `svn_trunk/src/jd/plugins/hoster/FilesterMe.java` (GPL-3.0-or-later)
   - `svn_trunk/src/jd/plugins/decrypter/FilesterMeFolder.java` (GPL-3.0-or-later)
3. **Read-only untrusted behavioral reference**
   - Local userscript (MIT, GameDrive.Org) inspected read-only without execution or copying; confirmed to be a proxy-pool bypass script for `pixeldrain.com/*` and does **not** implement `pixeldrain.eu.cc` or `#album=ID&item=N`. No proxy pools or bypass endpoints are used in Rust.

## Original Java Replays (Synthetic Loopback)

Command: `bash rust/tools/javafirst-providers.sh`
Harness: `rust/tools/javafirst_providers/{PixeldrainCases,FilesterCases}.java`
Recorded baseline: `rust/fixtures/javafirst-providers.txt`

Matched behaviors verified against unmodified Java sources:
- **Pixeldrain**:
  - Domains: `pixeldrain.com`, `pixeldrain.net`, `pixeldra.in`, `pixeldrain.nl`, `pixeldrain.biz`, `pixeldrain.tech`, `pixeldrain.dev`.
  - Link IDs: `pixeldrain.com://{fid}` for `/u/` and `/api/file/`; `pixeldrain.com://{folderId}/{path}` for `/api/filesystem/`.
  - Connection policy: resumable (`true`), `getMaxChunks == 1` for free `/u/` downloads, `getMaxChunks == 0` (unlimited) for `/api/filesystem/`.
  - List crawl (`/l/{id}`): title fallback to list ID, `#item={N}` selects single index `N`, empty list error, 404 not found, `name`, `size`, `hash_sha256`.
  - Filesystem crawl (`/d/{folderId}[/subpath]`): `?stat` JSON API, root folder name replaces `/{folderId}` prefix, nested subdirectories, single-file `/d/{folderId}/file` (`children` empty, `path` entry), `file_size`, `sha256_sum`, direct `/api/filesystem/...` URL.
  - File info (`/api/file/{id}/info`): `abuse_type` non-empty -> unavailable/not found, `availability` ending in `_captcha_required` -> CAPTCHA required, `download_speed_limit > 0` -> speed-limited flag.
- **Filester**:
  - Domains: `filester.me`, `filester.si`, `filester.sh`, `filester.gg`.
  - Link ID: `filester.me://{slug}`.
  - Connection policy: resumable (`true`), `getMaxChunks == -4` (capped at 4 connections).
  - File info (`/d/{slug}`): `window.fileName`, `Size</span><span>...</span>`, `SHA-256</span>...([a-f0-9]{64})`, 404 -> not found.
  - Folder crawl (`/f/{16hex}`): title (`class="folder-title"`, heading before `Created`, `og:title`, fallback to folder ID), pagination (`?page=N`), deduplication across pages, nested `/f/{16hex}` subfolders with relative folder paths, empty-state check only when 0 files and 0 subfolders found, password form detection + `Base64(password|timestamp_ms|nonce)` encoding + `folder_access_token` cookie reuse.
  - Download API: `POST /v2/api/public/download` with `{"file_slug": slug}` -> `{server, name, file, token}` -> `{server}/v2/{file}?token={token}&download=true&n={name}`, HTTP 429 rate-limit handling.

## Rust Implementation Mapping

- `rust/crates/jd-download/src/pixeldrain.rs`: URL parsing/validation, API base auto-detection (`/api/misc/ping`), list/alt-album/filesystem crawlers, single-file metadata and download resolver with HTML/JSON error rejection and validated HTTPS redirect handling.
- `rust/crates/jd-download/src/filester.rs`: URL parsing/validation, folder pagination and nested subfolder crawler, secure in-memory `Password` (`JD_FILESTER_PASSWORD`, redacted `Debug`, never persisted or logged), v2 download token resolution and one-shot token renewal on 401/403/404/410/HTML responses.
- `rust/crates/jd-download/src/{direct,grab,collection,metadata,session,transport}.rs`: offline Inbox preservation of `#album=ID[&item=N]` and `/l/ID#item=N`, provider detection and canonical dedup keys, metadata inspection, HTTP POST form/JSON helpers.
- `rust/crates/jd-cli/src/{unified,commands,queued,transfer,main,diagnostics}.rs`: end-to-end LinkGrabber (`grab -`, `grab - --expand`, `grab - --expand --selected`, `grab URL`), Turso queue promotion with canonical URLs and expected SHA-256, connection policy caps (Pixeldrain `/u/` = 1, Filester = 4), daemon compatibility, typed exit codes (41–59).
- `rust/desktop/src/{cli,inbox,main,model}.rs`: LinkGrabber `Collect` (offline), `Grab selected` (`--expand --selected`), and `Grab all` (`--expand`) actions plus diagnostic mapping for exit codes 41–59.

## Alternative Frontend (`pixeldrain.eu.cc`) & Deliberate Native Differences

- **Static investigation**: Fetching `https://pixeldrain.eu.cc/` (71,351 B, within bounded static cap) showed a static HTML page referencing official `https://pixeldrain.com/api/list/{id}` for album metadata and a third-party proxy domain (`cdn.pixeldrain.eu.cc`). No client-side `#album=ID&item=N` handler was present in that root HTML snapshot; that fragment convention is unverified on the live frontend itself.
- **Official downloads only**: Rust never contacts proxy pools or bypass CDNs. `https://pixeldrain.eu.cc/#album={ID}[&item={N}]` is validated strictly (`album` `[A-Za-z0-9]{2,64}`, optional non-negative `item` digits including `0`, no extra params/query/credentials) and resolved via the official Pixeldrain `/api/list/{ID}` endpoint into canonical `https://pixeldrain.com/u/{file_id}` URLs so items deduplicate across frontends by official file ID.
- **Selected vs Grab all**:
  - `Grab selected` (`jd-cli grab - --expand --selected` or `jd-cli grab URL`) resolves item `N` on `#album=ID&item=N` (or the whole album if no `item=` index is present).
  - `Grab all` (`jd-cli grab - --expand`) enumerates the entire alternative album even when `item=N` is present.
  - Canonical `pixeldrain.com/l/{ID}#item={N}` preserves Java semantics (returns only index `N`).
  - Ordinary `Collect` (`jd-cli grab -`) remains strictly offline and preserves the validated fragment link in the inbox.
- **Deliberate native differences**:
  - No Pixeldrain premium/API-key account login or automatic CAPTCHA solver; CAPTCHA requirements surface as explicit typed `CaptchaRequired` errors (exit code 46) for browser action.
  - No Filester password persistence in Turso or settings; passwords are supplied via `JD_FILESTER_PASSWORD` (in-memory only, redacted in debug output).
  - Filester folder crawl enforces bounded depth (8), folder count (64), page count (200), and file count (10,000).
  - Pixeldrain and Filester downloads never fall back to saving HTML or JSON error pages.

## Verification Summary

- **Synthetic offline tests**:
  - `jd-download` unit tests (`pixeldrain::tests::*`, `filester::tests::*`): URL validation, alt-album selected vs all, out-of-range index, filesystem nested & single-file, CAPTCHA/abuse/HTML rejection, Filester pagination, nested folders, password form encoding/submission, v2 token renewal.
  - `jd-cli` integration tests (`tests/providers.rs`): offline collect & dedup of `pixeldrain.eu.cc` and canonical links; loopback collect -> check -> promote -> interrupt (SIGKILL) -> restart -> resume -> SHA-256 verification -> history.
  - `jd-desktop` tests + opt-in `JD_DESKTOP_TEST_CLI` tests: exit codes 41–59 and CLI bridge round-trips.
  - Original Java replays: `bash rust/tools/javafirst.sh` and `bash rust/tools/javafirst-providers.sh` both passed.
- **Bounded live smoke checks** (sanitized; zero real URLs/IDs committed; temp state deleted):
  - Single Pixeldrain file grab + metadata check (`available=true`); bounded 16 KiB ranged media sample (`206`, `video/mp4`, `Accept-Ranges: bytes`, cancelled immediately).
  - `pixeldrain.eu.cc` selected (`1` item) vs Grab all (`67` items) vs official `/l/` Grab all (`67` items, exact cross-frontend dedup).
  - Single Filester file grab + metadata check (`available=true`); bounded 16 KiB v2 API ranged media sample (`v2=200`, `media=206`, `video/mp4`, cancelled immediately).
  - Filester folder single-page bounded probe (`200`, capped at 64 KiB, detected page-1 files, subfolder reference, and `page=2`; full multi-page live crawl intentionally skipped to stay within bounded live limits).
  - Cumulative live probe bytes tracked outside git: `174,918` bytes (plus small CLI JSON/HTML metadata calls; aggregate << 1 MB of the 100 MB cap).

## Known Limitations

- Full multi-file live downloads and live interruption/resume on external servers are intentionally not executed; interruption/resume/integrity are verified on synthetic loopback only.
- Pixeldrain CAPTCHA and IP speed-limit reconnect triggers are surfaced as typed errors rather than solved or bypassed.
- Filester interactive GUI password dialog is deferred; protected Filester folders currently use `JD_FILESTER_PASSWORD` (never persisted).
