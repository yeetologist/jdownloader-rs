# jd-browser-host

Rust Native Messaging host for the JDownloader Rust browser companion.

## Design

- **Transport**: standard WebExtension Native Messaging over `stdin`/`stdout` with 4-byte little-endian length-prefixed UTF-8 JSON frames. No network listener is opened.
- **Bounds**: inbound frames are capped at 256 KiB, outbound frames at 512 KiB, 500 items per request, 4096-byte URLs, 160-byte package names, and 255-byte filenames. Unknown JSON fields are rejected (`deny_unknown_fields`).
- **Allowlist**: verifies the browser-supplied caller (`chrome-extension://<32-char-a-p>/` for Chromium/Brave or `<id>@<domain>` / `{uuid}` for Firefox) before reading any frame. Wildcards are rejected.
- **Execution**: invokes `jd-cli` directly via `std::process::Command` with explicit argument arrays and bounded output capture. Shell commands are never invoked.
- **Capabilities**: honestly reports supported core operations (`linkgrabber`, `direct_queue`, `daemon_control`, `job_control`, `transfer_handoff`) and unavailable ones (`media_pipeline` until the media branch is integrated into `jd-cli`).

## CLI flags

- `--state <DIR>`: JDownloader state directory (or `JD_STATE_DIR`, default `.jd-state`).
- `--cli <PATH>`: path to `jd-cli` executable (or `JD_CLI_PATH`, default sibling `jd-cli`).
- `--allowlist <FILE>`: JSON allowlist file (or `JD_BROWSER_ALLOWLIST`).
- `--allow-origin <ORIGIN>`: append an explicit Chromium `chrome-extension://.../` origin.
- `--allow-firefox-id <ID>`: append an explicit Firefox extension ID.
- `--caller <ID>`: explicit caller override for testing/wrapper scripts.
- `--print-template <brave|chromium|chrome|firefox>`: print a user-level Native Messaging host manifest JSON template to stdout without writing any files.
