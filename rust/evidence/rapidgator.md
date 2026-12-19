# RapidGator native adapter (`RapidGatorNet`)

Branch `families/rapid-2jAsnFPf` from `faf84fc7e788871348ba460b483ff77f41fdd3ee`. Independent public anonymous RapidGator file adapter wired through the shared `jd_download::providers` registry and contract kit.

## Workflows and acceptance checks

| Workflow | Acceptance check |
|---|---|
| Registry, aliases, tracking/referral stripping, invalid/lookalike/folder rejection, caps, waits | `jd-download/tests/provider_contract.rs` (6/6), `jd-download::rapidgator::tests` (7/7) |
| Offline `grab -`, repeat add, Folder Watch alias dedup, `profile resolve`, diagnostics | `jd-cli/tests/provider_contract.rs` (4/4) |
| Online `grab - --expand --json` (Add links), mixed good + restricted rows, no referer leakage, independent retry | `jd-cli/tests/rapidgator.rs::linkgrabber_expand_preserves_siblings_classifies_restrictions_and_strips_referer` |
| Synthetic hotlink transfer, history classification, interrupted 2 MiB transfer + checkpointed `Range` resume | `jd-cli/tests/rapidgator.rs::hotlink_download_history_and_interrupted_resume_recover_exact_bytes` |
| Synthetic free-timer resolution, MD5 verification, bad-MD5 rejection, CAPTCHA surfacing (code 76), HTML-page rejection, rate-limit code (78) | `jd-cli/tests/rapidgator.rs::free_timer_md5_captcha_html_error_and_host_wait_deferral` |
| Unmodified Java replay (`RapidGatorNet.java`) against synthetic loopback fixtures | `bash rust/tools/javafirst-rapidgator.sh` (21/21 recorded cases in `rust/fixtures/javafirst-rapidgator.txt`) |

## Java behavior recorded first (`svn_trunk`, GPLv3)

Sources traced:
- `svn_trunk/src/jd/plugins/hoster/RapidGatorNet.java` (rev 53890, GPLv3 header)
- `svn_trunk/src/org/jdownloader/plugins/components/config/RapidGatorConfig.java` (GPLv3 via `svn_trunk/ressourcen/license.txt`)
- `svn_utils/src/org/appwork/utils/formatter/SizeFormatter.java` (`getSize(null, string, true, false)` -> 1024-based KiB/MiB/GiB/TiB rounding)

Observed Java behavior:
- `getPluginDomains()`: `rapidgator.net`, `rapidgator.asia`, `rg.to` (optional `www.`).
- `buildAnnotationUrls()`: `https?://(?:www\.)?<domains>/file/([a-z0-9]{32}(?:/[^/<>]+\.html)?|\d+(?:/[^/<>]+\.html)?)`.
- `getLinkID()`: `rapidgator.net://<fid>`. `getContentURL()`: `https://rapidgator.net/file/<fid>`.
- Free-mode limits: `getMaxChunks(link, null) == 1`, `getMaxSimultanFreeDownloadNum() == 1`, `isResumeable(link, null) == false` (unless hotlink), `hasCaptcha(link, null) == true`.
- Website linkcheck (`requestFileInformationWebsite`): hotlink direct response (`looksLikeDownloadableContent`) yields exact `Content-Length` and `Content-Disposition` filename; HTML page extracts filename (`Downloading : </strong><a href="">...` or `<title>Download file ...`), estimated size (`File size: <strong>...</strong>` via 1024-based `parseSize(Size.FILE, ...)`), and optional 32-hex MD5 (`> MD5 : ...<`).
- Website error classification (`handleErrorsWebsite`, `checkOfflineWebsite`, `isBuyFile`): 404 / `404 File not found` / redirect away -> `ERROR_FILE_NOT_FOUND`; subscriber-only / paid buy / `/wallet/BuyFile/id/` / `/subscription/create` / `/site/PleaseLogin` / premium-only / free size limit -> `AccountRequiredException`; delay between downloads (`N min`) / hourly / daily limits -> `ERROR_IP_BLOCKED`; concurrent free limit (`You can`t download more than 1 file at a time in free mode.` / `Wish to remove the restrictions?`) -> `ERROR_HOSTER_TEMPORARILY_UNAVAILABLE` (300 s default from `RapidGatorConfig.getWaitSecondsOnErrorYouCantDownloadMoreThanOneFile()`); uploader storage full (`id="exceeded_storage"`) -> `ERROR_IP_BLOCKED`; `X-Error: Unexpected range request` or JSON `Unexpected range request` -> non-resumable retry/unavailable; JSON `Denied by IP` -> fatal/limit; HTTP 403/404/416/500/503 -> temporary waits.
- Free website flow: `startTimerUrl?fid=<fid>` (`state=started`, `sid`) -> wait `secs + 1` s -> `/download/AjaxGetDownloadLink?sid=<sid>` (`state=done`) -> `/download/captcha` (`#captchaform` Turnstile/reCAPTCHA/ADSCaptcha or direct link extraction).

## Deliberate differences from Java

- **No arbitrary Referer forwarding (`RapidGatorConfig.getReferer` / query `referer`)**: referral and tracking query parameters (`?referer=...`, `?ref=...`, `?utm_source=...`, fragments) are stripped on ingestion/canonicalization and are never forwarded as HTTP `Referer`, credentials, destination, or fetched URL. Internal AJAX timer calls send only the canonical `https://rapidgator.net/file/<fid>` page URL as `Referer`.
- **Public anonymous use only**: no premium API/website login, no personal cookies, no `BalancedWebIPCheck` external IP check, no CAPTCHA solving or bypass. CAPTCHA forms always surface `Error::Captcha` / `Restriction::Captcha` (desktop exit code 76).
- **HTTPS enforcement**: canonical, content, and resolved media URLs always require HTTPS on validated RapidGator domains (`rapidgator.net`, `rapidgator.asia`, `rg.to`, and subdomains `*.rapidgator.net` for media), except synthetic loopback tests via `JD_RAPIDGATOR_LOOPBACK_PORT`.
- **Distinct restriction taxonomy**: Rust distinguishes `Restriction::Premium` (premium-only / free size cap), `Restriction::Account` (subscriber-only / paid buy / login required), `Restriction::Password` (file-specific password forms, ignoring site header login forms), `Restriction::Captcha`, `Restriction::RateLimited`, `Restriction::Removed`, and `Restriction::Unavailable`.
- **Folders out of scope**: `RapidGatorNetFolder` (`/folder/<digits>/...`) is not enabled; folder URLs are not routed natively and HTML pages are never saved as file content.

## Bounded live metadata smoke (Input index 1)

Single authorized invocation of `python3 ../../probe.py 1` after Java tracing (2.5 MB pre-reserved, no redirects, no retries, temporary response file parsed locally for sanitized structure and deleted immediately):
- HTTP 200, 23,124 bytes HTML, no Cloudflare challenge, no 404/restriction markers.
- Confirmed live HTML structure matches Java `RapidGatorNet` regexes: `Downloading : </strong><a href="">...` (`true`), `<title>Download file ...</title>` (`true`), `File size: <strong>N MB</strong>` (`true`), `var startTimerUrl` (`true`), `var fid` (`true`), `var secs` (`true`, 2-digit wait), optional MD5 absent on this page (`false`).
- Live file transfer and live CAPTCHA flow were intentionally not executed.
