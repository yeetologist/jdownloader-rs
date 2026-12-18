# Browser companion — Java reference, verification evidence, and handoff

Branch: `feature/browser-bridge` (base `rust-migration` `5e3c1f9b`)

## Scope delivered

1. **Rust Native Messaging host (`rust/crates/jd-browser-host`)**:
   - Bounded 4-byte little-endian length-prefixed JSON framing (`MAX_INBOUND_BYTES = 262144`, `MAX_OUTBOUND_BYTES = 524288`, `deny_unknown_fields`).
   - Strict extension caller allowlist (`allowlist.rs`) supporting Brave/Chromium origins (`chrome-extension://[a-p]{32}/`) and Firefox WebExtension IDs (`<user>@<domain>` or `{uuid}`), rejecting wildcards and unknown callers before reading frames.
   - Input validation (`validate.rs`): HTTP/HTTPS-only URLs without credentials or control characters, safe portable filenames and package names, selection spec validation, and `jd-cli` regular-file verification.
   - Direct `jd-cli` process bridge (`bridge.rs`) with bounded stdout/stderr reads and zero shell invocation: supports `ping` (honest capabilities), `status` (`daemon-status`, `status`, `list`, `links`), `submit_links` (`grab -`, `add`), and `control` (`pause`, `resume`, `cancel`, `daemon-stop`, `add-links`, `remove-links`).
   - Pure per-browser user-level manifest template generator (`templates.rs`) for Brave, Chromium, Chrome, and Firefox without touching user profiles or registries.
2. **Shared TypeScript WebExtension (`rust/browser-extension/`)**:
   - Brave/Chromium MV3 manifest (`manifests/chromium-mv3.json`) and Firefox MV3 manifest (`manifests/firefox-mv3.json`) with minimal permissions (`contextMenus`, `activeTab`, `scripting`, `storage`, `nativeMessaging`) and optional `downloads` permission only.
   - User-click context menus for links, links with media intent, images, media elements, selected links, and page links.
   - Interactive Link Collector preview (`ui/collector.html`, `src/collector_ui.ts`, `src/collector.ts`) with search, category (`link`, `image`, `media`, `provider`), and host filters, item checkboxes, package name, download/media intent selector, and LinkGrabber/Queue target selector.
   - Popup status and controls (`ui/popup.html`, `src/popup.ts`): connection status with disconnected fallback guidance, daemon status and Stop Daemon control, LinkGrabber count, per-job Pause/Resume/Cancel buttons, and opt-in transfer handoff toggle + confirmation banner.
   - Safe opt-in transfer handoff (`src/handoff.ts`): disabled by default, requires explicit `downloads` permission and user confirmation, and **never cancels a browser download before `jd-browser-host` returns `{ ok: true, payload: { kind: "submitted", accepted: true, handoff_download_id } }`**.
   - Offline zero-dependency build (`scripts/build.mjs` using Node 24's built-in `stripTypeScriptTypes`) emitting `dist/chromium/` and `dist/firefox/`.
3. **Per-browser user-level installation templates (`rust/browser-extension/install/`)**:
   - `com.jdownloader_rs.companion.chromium.json`, `com.jdownloader_rs.companion.firefox.json`, `allowlist.example.json`, and `INSTALL.md` (Brave first, Chromium, Chrome, Firefox across Linux/macOS/Windows). No actual installation is performed.

## Java-first reference & intentional differences

Inspected read-only Java sources:
- `svn_trunk/src/org/jdownloader/api/cnl2/ExternInterface.java`
- `svn_trunk/src/org/jdownloader/api/cnl2/FlashGotAPI.java`
- `svn_trunk/src/org/jdownloader/api/cnl2/ExternInterfaceImpl.java`

### Observable Java link-submission behavior referenced
- `ExternInterfaceImpl.flashgot` / `add` / `addcnl`:
  - Accepts newline-separated `urls`, optional `package` name, `referer`/`source`, per-link `fnames` and `descriptions`, and `autostart` (LinkGrabber vs immediate queue).
  - `cleanupPackageName` strips a trailing ` - <domain>.<2-3 letter tld>` suffix (`\s*-\s*[a-z0-9\-]+\.[a-z]{2,3}\s*$`). Reproduced in `jd_browser_host::validate::cleanup_package_name` and `rust/browser-extension/src/protocol.ts::cleanupPackageName`.
  - Returns explicit acknowledgment (`success` / `failed <reason>`).

### Intentional security and architectural differences (not Java parity claims)
- **No network listener**: Java `ExternInterface` opens an HTTP server on port 9666 with `Access-Control-Allow-Origin: *`, disabled `X-Frame-Options`, disabled CSP, and private network access. Rust uses OS-enforced Native Messaging over `stdin`/`stdout` with allowlisted extension IDs instead.
- **No cookies, credentials, or legacy Click'n'Load**: Java `flashgot` accepts `cookies`, `postData`, `dpass`, `apass`, and `ExternInterfaceImpl` handles `addcrypted`/`addcrypted2`/DLC. The Rust host and extension explicitly forbid cookie/history/credential access and reject unknown JSON fields (`deny_unknown_fields`); Click'n'Load remains deferred per `rust/FEATURE_ROADMAP.md`.
- **Honest media capability boundary**: `jd-cli` on `rust-migration` (`5e3c1f9b`) does not yet include the `feature/media-yt-dlp-ffmpeg` media pipeline. `jd-browser-host` reports `media_pipeline` in `capabilities.unavailable`, allows staging `intent: "media"` links into LinkGrabber with an explicit notice, and rejects `intent: "media"` + `target: "queue"` with `ErrorCode::CapabilityUnavailable` instead of faking an unavailable core API.
- **JVM comparison boundary**: Live JVM comparison against `ExternInterfaceImpl` was not run because the Rust bridge deliberately replaces the port-9666 HTTP/Swing `ConfirmDialog` transport with stdio Native Messaging. No Java parity claim is made for the transport layer; link-submission semantics were verified against synthetic offline inputs.

## Verification & measured results

### Rust workspace checks (from `rust/`)
- `cargo fmt --all -- --check`: exit 0
- `cargo clippy --workspace --all-targets -- -D warnings`:
  - Raw final line: `Finished dev profile [unoptimized] target(s) in 2m 35s` (0 warnings)
- `cargo test --workspace`:
  - Totals: **780 passed, 0 failed, 0 ignored** (including 8 tests in `jd-browser-host/tests/host_bridge.rs` covering framing, allowlist, validation, templates, unauthorized caller rejection, real framed round trips to `jd-cli` with temporary state, media intent honesty, transfer handoff confirmation/rejection, and missing-CLI fallback)
  - Raw `jd-browser-host` result line: `test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.08s`

### Browser extension checks (from `rust/browser-extension/`)
- `npm run build`: `Built extension bundles: dist/chromium and dist/firefox`
- Syntax check (`node --check dist/chromium/*.js dist/firefox/*.js`): exit 0
- `npm test` (`node --test tests/*.test.ts`):
  - Totals: **11 passed, 0 failed, 0 skipped** (including real framed Node -> `jd-browser-host` -> `jd-cli` round trip and oversized frame test)
  - Raw summary lines:
    - `ℹ tests 11`
    - `ℹ pass 11`
    - `ℹ fail 0`
    - `ℹ duration_ms 188.875384`

## Integration instructions for `desktop-integration`

- `rust/crates/jd-cli` and `rust/desktop` were intentionally left unmodified to avoid merge conflicts with `desktop-integration`.
- To bundle the companion host alongside desktop artifacts, include the `jd-browser-host` binary in the same directory as `jd-cli` (the host automatically discovers a sibling `jd-cli` binary) and optionally expose a desktop settings view that prints/copies the output of `jd-browser-host --print-template <browser>` for user-level installation.
- Once `feature/media-yt-dlp-ffmpeg` is merged into `jd-cli`, update `Bridge::capabilities()` and `Bridge::handle_submit` in `rust/crates/jd-browser-host/src/bridge.rs` to route `Intent::Media` + `Target::Queue` to the real media CLI subcommand.

## Remaining blockers and non-goals

- **Isolated GUI browser E2E**: Headless Firefox/Chromium Native Messaging E2E against a real browser process requires writing a user-level Native Messaging host manifest into `~/.mozilla/native-messaging-hosts` or browser policy directories, which is disallowed by the no-browser-registration / no-personal-profile constraint. Extension manifest structure, built JS syntax, and real framed stdio Native Messaging round trips to `jd-browser-host` + `jd-cli` were verified offline instead.
- **Media queue pipeline**: Not available in `rust-migration` (`5e3c1f9b`); honestly surfaced as unavailable in `capabilities.unavailable`.
- **Click'n'Load, remote management, automatic scraping, and credential/cookie access**: Intentionally excluded.
