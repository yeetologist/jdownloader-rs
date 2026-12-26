# Needs attention workflow — Java reference, design, and verification

Branch: `feature/verification-center` (base `14aee660`, local only, not promoted).

## Scope & Policy

This work implements **orchestration of user decisions** when supported providers present user-visible restrictions (browser verification, CAPTCHAs, passwords, login/premium requirements, rate-limit deadlines, generic access denials, or unsupported dynamic content). It deliberately excludes automated challenge solving, bypasses, browser impersonation, token exchange, cookie/session extraction, script injection, credential harvesting, commercial solvers, or reconnect automation.

## Java-first behavioral trace

Read-only Java references inspected before implementation:
- `svn_trunk/src/jd/controlling/linkcrawler/LinkCrawler.java`: preserves checked availability (`AvailableStatus`) across crawled links without conflating uncheckable/restricted items with offline removals.
- `svn_trunk/src/jd/controlling/downloadcontroller/DownloadWatchDog.java`: maps plugin outcomes (`CAPTCHA` -> `SkipReason.CAPTCHA`, `ACCOUNT_REQUIRED` -> `SkipReason.NO_ACCOUNT`, `FATAL_ERROR` -> `FinalLinkState.FAILED_FATAL`, host/file waits -> `WaitingSkipReason`), releasing active download slots while waiting or skipped.
- `svn_trunk/src/jd/plugins/PluginForHost.java`: `handleCaptchaChallenge` warns plugins not to prompt CAPTCHAs during linkcheck (`AvailableStatus.UNCHECKABLE`) and handles `SkipException` scopes (`BLOCK_ALL_CAPTCHAS`, `BLOCK_HOSTER`, `BLOCK_PACKAGE`, `SINGLE`, `TIMEOUT`).
- `svn_trunk/src/org/jdownloader/plugins/components/XFileSharingProBasic.java`: `handleCaptcha` detects AJAX `/ddl`, Cloudflare Turnstile (`AbstractCloudflareTurnstileCaptcha.containsCloudflareTurnstileClass`), hCaptcha, reCAPTCHA v2 (`g-recaptcha` / `data-sitekey`), plaintext span CAPTCHA, `/captchas/` image CAPTCHA, and deprecated reCAPTCHA v1.
- `svn_trunk/src/jd/plugins/hoster/DoodstreamCom.java`: checks `op=validate&gc_response=` and throws `LinkStatus.ERROR_FATAL` (`"Unsupported captcha type 'Cloudflare Turnstile'"`) when Turnstile is present.
- `svn_trunk/src/jd/plugins/hoster/KatfileCom.java`: invokes `handleCaptcha` even in premium mode (`2022-01-07` antiBot handling).
- `svn_trunk/src/org/jdownloader/captcha/v2/challenge/cloudflareturnstile/CloudflareTurnstileChallenge.java` & `AbstractCloudflareTurnstileCaptcha.java`: defines Turnstile sitekey format and widget detection.
- `svn_trunk/src/org/jdownloader/plugins/components/antiDDoSForHost.java`: separate class handling Cloudflare 403/429/503 challenge forms (`challenge-form|ChallengeForm`), IP bans, and 52x origin errors.

### Gaps reproduced on baseline `14aee660`
- `xfs/page.rs`, `streamcash.rs`, `rapidgator/page.rs`, and `googledrive.rs` used duplicated regex/substring checks that conflated page-level browser verification with embedded Turnstile and could false-positive on incidental `<script>` references or plain `"recaptcha"` text.
- Generic HTTP 403 without challenge markup lacked a distinct `AccessDenied` classification separate from CAPTCHA or Removed.
- Blocked jobs had no shared persistent Needs attention workflow across Downloads, LinkGrabber, diagnostics, CLI, daemon, desktop, or browser companion, and no validated manual browser completion path.

## Native implementation & intentional differences

1. **Consolidated typed detection (`jd-download::providers::detection`)**:
   - `DetectionKind` distinguishes `PageChallenge`, `Turnstile`, `Recaptcha`, `HCaptcha`, `ImageCaptcha`, `Password`, `Login`, `Premium`, `RateLimited`, `AccessDenied`, `UnsupportedDynamic`, `Removed`, and `Unavailable`.
   - Confirmed challenges override player markup; incidental script tags alone and generic 403 bodies do not claim CAPTCHA; HTTP 429 preserves `Retry-After` deadlines.
   - Wired into `xfs/page.rs`, `xfs/dood.rs`, `streamcash.rs`, `rapidgator/page.rs`, `googledrive.rs`, and `mediafire.rs`.
2. **Persistent Needs attention workflow (`jd-download::attention`, `jd-cli::attention`, `daemon`, `queued`, `insights`)**:
   - Stores strictly non-sensitive metadata in `STATE/attention.json` (credentials/fragments stripped from `source_url`; zero answers, tokens, passwords, or session data persisted).
   - Releases download slots immediately while awaiting user decision; unrelated jobs fill slots without spinning; preserves `waits.json` host/job scope, binding server `Retry-After` deadlines, and user pauses; expires stale items safely across restarts without prompt storms.
   - Exposed via `jd-cli attention [list|review|skip|cancel|retry|open-url|complete|expire]` and included in `jd-cli troubleshoot --json` / sanitized export.
3. **Manual browser completion (`jd-download::manual_import`, `jd-cli attention complete`)**:
   - Validates regular file (`symlink_metadata().file_type().is_file()`), rejects symlinks/directories/special files/`..` traversal, validates destination name, refuses silent overwrite, hashes and stages from a single open file handle to prevent TOCTOU races, preserves source file and prior `.part` partial until atomic `persist_noclobber` succeeds.
   - Verifies expected size and trusted SHA-256/MD5 when available (`VerificationLevel::DigestVerified`); requires explicit `--confirm` when no reliable digest exists and records `VerificationLevel::ManuallyConfirmed` separately (never treated as a verified mirror).
   - Reconciles catalog, history, partial cleanup, waits/conflicts, attention state, and optional `--extract` under existing extraction safeguards; idempotently rejects already-completed jobs.
4. **Browser companion & Native Messaging (`jd-browser-host`, `rust/browser-extension`)**:
   - Adds `Capability::AttentionWorkflow`, `attention_list`, `attention_navigate`, and `attention_retry` with strict sender allowlist, `deny_unknown_fields`, bounded anti-replay (`ErrorCode::ReplayDetected`), explicit `confirmed: true` requirement, HTTP/HTTPS authority validation, and `attention_id`/`job_id` cross-job binding (`ErrorCode::CrossJobMismatch`).
   - Zero privilege expansion in Chromium/Firefox MV3 manifests.
5. **Desktop integration (`rust/desktop/src/attention.rs`, `view.rs`, `insights/diagnostics.rs`)**:
   - Shared Needs attention badge and inline collapsible panels in existing Downloads, LinkGrabber, and Diagnostics/Logs views — no new tab, zero extra widgets when pending count is zero, preserving virtualized lists and unified Add links.

### Intentional limitations
- Browser verification in a user's browser does **not** transfer authorization, cookies, or tokens to Rust; users are explicitly informed and may download in browser and import the completed local file via Manual browser completion.
- Real browser profile/manifest registration and live provider network requests are intentionally out of scope; all verification uses synthetic offline fixtures and mock framed Native Messaging.
