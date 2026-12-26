# Wave 1 Shared API Families — Keep2Share & Turbobit

Branch `families/api-2jAsnFPf` from `faf84fc7e788871348ba460b483ff77f41fdd3ee` (local only, not promoted). Implements two separate reusable provider families using the Wave 0 provider foundation (`jd_download::providers`):

- **K2SApi family** (`crates/jd-download/src/k2s.rs`, `k2s/net.rs`): reusable `k2s::Config` core with only **Keep2Share** (`k2s.cc` + 4 aliases) enabled. `FileBoomMe` (`fileboom.me`/`fboom.me`) and `TezFilesCom` (`tezfiles.com`/`publish2.me`) were compared read-only and are NOT enabled.
- **TurbobitCore family** (`crates/jd-download/src/turbobit.rs`, `turbobit/net.rs`): reusable `turbobit::Config` core with only **Turbobit** (`turbobit.net` + 50 unique aliases including punycode `xn--80acmmcjdjkaga7e.xn--p1ai`) enabled. `HitFileNet` (`hitfile.net`) was compared read-only and is NOT enabled.

## Workflows and acceptance checks

| Workflow | Acceptance check |
|---|---|
| Registry, disjoint domains, IDs, aliases, lookalikes, chunk caps, waits, history | `jd-download/tests/provider_contract.rs` (6 tests), `jd-cli/tests/provider_contract.rs` (4 tests) |
| K2S URL parsing, reusable `Config`, Java replay parity, linkcheck, waits, renewal, folder crawl | `jd-download/src/k2s/tests.rs` (6 tests) |
| Turbobit URL parsing, reusable `Config`, Java replay parity, CAPTCHA/ban/premium, MD5, folder crawl | `jd-download/src/turbobit/tests.rs` (4 tests) |
| Loopback CLI e2e: expand, nested folders, partial failures, restrictions, alias dedup, renewal, Range resume, MD5, disabled siblings, history | `jd-cli/tests/api_families.rs` (2 tests) |
| Desktop LinkGrabber route/folder/restriction display | `desktop/src/inbox/meta.rs::k2s_and_turbobit_routes_and_restrictions_render_in_desktop` |
| Unmodified Java plugin replay | `bash rust/tools/javafirst-api.sh` against `rust/fixtures/javafirst-api.txt` (43 recorded cases across `K2sCases` and `TurbobitCases`) |

## Java behavior recorded first (read-only `svn_trunk`, GPLv3)

### K2S family (`K2SApi.java`, `Keep2ShareCc.java`, `Keep2ShareCcDecrypter.java`; read-only comparison: `FileBoomMe.java`, `TezFilesCom.java`)
- **Domains & overrides**: `Keep2ShareCc` uses `domainsK2s` (`k2s.cc`, `keep2share.cc`, `k2share.cc`, `keep2s.cc`, `keep2.cc`), `getInternalAPIDomain()="k2s.cc"`, dead domain `keep2.cc`, `enforcesHTTPS()=true`. Read-only comparison confirmed `FileBoomMe` overrides `getInternalAPIDomain()="fboom.me"` (distinct from main host `fileboom.me`) and `TezFilesCom` overrides `getInternalAPIDomain()="tezfiles.com"`. Both override axes are modeled in `k2s::Config` without enabling those domains.
- **Identity & normalization**: `K2SApi.getLinkID` = `k2s.cc://<fid>`. `Keep2ShareCcDecrypter.fixContentID` lowercases 13-character standard IDs and preserves case on special IDs containing `-` or `_`. `parseFileInfo` maps `requested_id` to real `id`.
- **Policy**: Free mode `getMaxChunks(null) = 1`, `getMaxSimultanFreeDownloadNum() = 1`, `isResumeable = true`.
- **API**: `POST /api/v2/getfilesinfo` (mass/single linkcheck, HTTP 400 `"Invalid request params"` treated as offline), `POST /api/v2/getfilestatus` (folder pagination `limit=50`), `POST /api/v2/geturl` (free resolution with `free_download_key`/`time_wait`, inline wait <= 180s else IP-blocked wait).
- **Errors**: `errorCode` 1/2/5/6 -> rate/IP limit (`timeRemaining` or 900s/3600s), 3/7/9/11/42 -> premium/account required (with `errors[0]` sub-error unwrapping on 21/22/42), 4/8 -> private, 20 -> not found, 23 -> folder, 30/31/33 -> CAPTCHA, HTTP 429 -> 180s wait.
- **Intentional differences**:
  1. `Keep2ShareCcDecrypter.listV1Files` uses a hardcoded `client_secret` for `api.k2s.cc/v1/auth/token`; Rust omits hardcoded third-party secrets and uses public `/api/v2/getfilestatus`.
  2. In unmodified Java `requestFileInformationViaSingleLinkcheck_GetfilestatusAPICall`, HTTP 403 with `errorCode: 10` throws `IllegalArgumentException` in `dumpAuthToken(null)` (confirmed in `K2sCases`). Rust maps HTTP 403 / `errorCode: 10` cleanly to `Error::Private` (`Restriction::Private`).
  3. Stored inbox URLs are canonical query-free `https://k2s.cc/file/<id>` / `/folder/<id>`; `?site=` is accepted safely during parsing and never persisted in the inbox.
  4. No CAPTCHA solving, premium login, reconnect IP checks, or personal cookies.

### Turbobit family (`TurbobitCore.java`, `TurboBitNet.java`, `TurboBitNetFolder.java`; read-only comparison: `HitFileNet.java`)
- **Domains & overrides**: `TurboBitNet.domains` (52 entries, 51 unique after deduplicating `turbo.to` and punycoding `файлообменник.рф` -> `xn--80acmmcjdjkaga7e.xn--p1ai`), `minimum_pre_download_waittime_seconds() = 60`, `downloadurls_need_html_ending() = true`, `allowWebsiteV2Handling() = true`. Read-only comparison confirmed `HitFileNet` overrides `minimum_pre_download_waittime_seconds() = 38` and `downloadurls_need_html_ending() = false` (with reserved path exclusions). Both override axes are modeled in `turbobit::Config` without enabling `hitfile.net`.
- **Identity & normalization**: `TurbobitCore.getLinkID` = `turbobit.net://<fuid>` (case-sensitive). Dead domains canonicalize to `turbobit.net`.
- **Policy**: Free mode `openDownload(..., true, 1)` -> `max_chunks = 1`, `isResumeable = true`, `getMaxSimultanFreeDownloadNum() = 1`. Final download requests MUST NOT send a `Referer` header (`TurbobitCore.java:1271`).
- **WebsiteV2 & folder API**: `POST https://app.turbobit.net/api/download/info` (exact `file.name`, exact `file.size`, `premiumOnlyDownload`, `freeDownloadSize`), `POST /api/download/free/init` (`ipBan.delay` -> host wait), `GET /api/captcha` (`recaptcha`/`turnstile` -> surfaced as `Restriction::Captcha`), `POST /api/download/free/prepare`, `POST /api/download/free/start` (`downloadUrl` with raw `%` fix and optional `md5=<32 hex>` extraction via `getAndSetMd5Hash`). Folder crawl: `GET /downloadfolder/gridFile` (`rows=100`, nested digit-only folder IDs, human-formatted size strings recorded as estimated sizes).
- **Intentional differences**:
  1. Legacy HTML WebsiteV1 scraping (marked dead with `if (true) throw ERROR_PLUGIN_DEFECT` in Java) is not ported.
  2. No CAPTCHA solving (reCAPTCHA/Turnstile surfaced as `Restriction::Captcha`), no premium login, no account cookies.
  3. Folder listing sizes are explicitly labeled `"estimated size from folder listing"` until exact `/api/download/info` check runs.

## Bounded live metadata smoke (sanitized)

Executed once per allocated public input via `python3 ../../probe.py 1` (Turbobit) and `python3 ../../probe.py 2` (Keep2Share) after tracing Java; temporary files were inspected locally for structure only and deleted immediately:

- **Probe 1 (Turbobit)**: HTTP 200, HTML SPA shell, 2,670 bytes, `title=true`, `forms=0`, `spa=true`, `cf=false`, `recaptcha=false`, `hcaptcha=false`.
- **Probe 2 (Keep2Share)**: HTTP 200, HTML SPA shell, 5,346 bytes, `title=true`, `forms=0`, `spa=true`, `cf=false`, `recaptcha=false`, `hcaptcha=false`.

Both public pages are client-side SPAs with zero HTML forms, confirming Java's JSON API approach (`/api/v2/*` and `app.<host>/api/*`). Live API resolution, live transfers, and live folder crawls were NOT executed.

## Support levels

| Provider | L0 Recognition | L1 Metadata | L2 Crawling | L3 Resolution | L4 Synthetic transfer/recovery | L5 App integration | L6 Live bounded smoke | L7 Matched original Java |
|---|---|---|---|---|---|---|---|---|
| **Keep2Share** (`k2s`) | Supported (5 domains, file/folder, 13-char lowercase + special ID) | Supported (`/api/v2/getfilesinfo`, exact size, MD5, access restriction) | Supported (`/api/v2/getfilestatus`, paginated, nested, partial failures, bounded) | Supported (public `/api/v2/geturl`, inline wait <=180s, CAPTCHA/premium/private/quota surfaced) | Supported (1-conn Range resume, expired 401 URL renewal, MD5 check, HTML rejection) | Supported (CLI, LinkGrabber, waits, diagnostics, history, desktop routes) | Partial (HTTP 200 SPA shell metadata only, 5,346 B; no live API/transfer) | Supported (27 recorded `K2sCases` via `javafirst-api.sh`) |
| **Turbobit** (`turbobit`) | Supported (51 unique domains incl. punycode, case-sensitive file/folder) | Supported (WebsiteV2 `/api/download/info`, exact size, premium/free-size restriction) | Supported (`/downloadfolder/gridFile`, paginated, nested, estimated sizes, partial failures) | Supported (WebsiteV2 `/api/download/free/*`, IP-ban wait, CAPTCHA/premium surfaced, MD5 from URL) | Supported (1-conn Range resume, no-Referer download, expired 403 renewal, MD5 check, HTML rejection) | Supported (CLI, LinkGrabber, waits, diagnostics, history, desktop routes) | Partial (HTTP 200 SPA shell metadata only, 2,670 B; no live API/transfer) | Supported (16 recorded `TurbobitCases` via `javafirst-api.sh`) |
| `FileBoomMe` / `TezFilesCom` / `HitFileNet` | Unsupported (intentionally disabled) | N/A | N/A | N/A | N/A | N/A | N/A | Read-only policy comparison only |
