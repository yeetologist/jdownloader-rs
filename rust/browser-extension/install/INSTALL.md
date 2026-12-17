# User-level Native Messaging host installation (manual templates)

This repository ships templates and instructions only. Nothing is installed into your browser profile or OS automatically.

## 1. Build the host and extension

From `rust/`:

```sh
cargo build --release -p jd-cli -p jd-browser-host
```

From `rust/browser-extension/`:

```sh
npm run build
```

This creates:
- `rust/browser-extension/dist/chromium/` (Brave, Chromium, Google Chrome — MV3)
- `rust/browser-extension/dist/firefox/` (Firefox — MV3)

You can also print a browser manifest directly without writing any files:

```sh
jd-browser-host --allow-origin chrome-extension://<32-char-id>/ --print-template brave
jd-browser-host --print-template firefox
```

## 2. Configure the host allowlist

Create a user-owned allowlist JSON file (see `allowlist.example.json`) listing only your exact extension IDs (never wildcards), and pass it via `JD_BROWSER_ALLOWLIST` or a thin wrapper script invoking `jd-browser-host --allowlist /path/to/allowlist.json --state /path/to/jd-state --cli /path/to/jd-cli "$@"`.

## 3. Install the user-level Native Messaging manifest

Replace `/ABSOLUTE/PATH/TO/jd-browser-host` and (for Chromium/Brave) `REPLACE_WITH_32_CHAR_EXTENSION_ID` with the extension ID shown on `brave://extensions` after loading `dist/chromium/` unpacked.

### Brave (recommended Chromium target)

- **Linux**: `~/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **macOS**: `~/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **Windows (user registry)**: `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.jdownloader_rs.companion` pointing to the JSON file path

### Chromium

- **Linux**: `~/.config/chromium/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **macOS**: `~/Library/Application Support/Chromium/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **Windows (user registry)**: `HKCU\Software\Chromium\NativeMessagingHosts\com.jdownloader_rs.companion`

### Google Chrome

- **Linux**: `~/.config/google-chrome/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **macOS**: `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **Windows (user registry)**: `HKCU\Software\Google\Chrome\NativeMessagingHosts\com.jdownloader_rs.companion`

### Firefox

Use `com.jdownloader_rs.companion.firefox.json` (the Firefox extension ID is fixed to `jdownloader-companion@jdownloader-rs.local`):

- **Linux**: `~/.mozilla/native-messaging-hosts/com.jdownloader_rs.companion.json`
- **macOS**: `~/Library/Application Support/Mozilla/NativeMessagingHosts/com.jdownloader_rs.companion.json`
- **Windows (user registry)**: `HKCU\Software\Mozilla\NativeMessagingHosts\com.jdownloader_rs.companion`

## 4. Security boundaries

- No local HTTP listener or open port is created.
- No cookies, browsing history, credentials, or automatic page scraping are accessed.
- `downloads` permission is optional and disabled by default; transfer handoff requires explicit opt-in and confirmation and never cancels a browser download before `jd-browser-host` confirms application acceptance.
