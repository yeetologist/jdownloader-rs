# jd-desktop

A native iced 0.14 front end using tiny-skia (no wgpu). The GUI is a separate Cargo workspace. It launches the matching [jd-cli](../crates/jd-cli/README.md) directly, without a shell, and does not open the databases itself.

## Build and run
From the repository root, `python3 rust/tools/test-local.py` builds both binaries and opens a fresh queue with a loopback ZIP sample. The terminal prints the temporary downloads directory, which is kept after closing. Add `--self-test` to verify download and extraction without a display and remove the test directory. Use `--bin-dir DIR` to test a prebuilt pair instead.


On NixOS, run `nix run .#jd-desktop` from the repository root. For an isolated session run `nix run .#jd-desktop -- --state "$(mktemp -d)"` from a trusted working directory.

Use a current stable Rust toolchain. On Linux, run under X11 or Wayland with system fonts and the platform libraries needed by winit, including libxkbcommon. From `rust/`:

```sh
cargo build --locked -p jd-cli
cargo build --locked --manifest-path desktop/Cargo.toml
export JD_CLI="$PWD/target/debug/jd-cli"
desktop_bin="$PWD/desktop/target/debug/jd-desktop"
work=$(mktemp -d)
mkdir "$work/downloads"
(cd "$work/downloads" && "$desktop_bin" --state "$work/queue")
```

Alternatively, install `jd-cli` beside `jd-desktop` and leave `JD_CLI` unset. The override must be an absolute path to a trusted executable. On Windows use the `.exe` binaries. Without `--state`, the desktop uses a persistent private state directory, `jdownloader-rs` under `$XDG_DATA_HOME` (default `~/.local/share`) on Linux, `~/Library/Application Support` on macOS or `%LOCALAPPDATA%` on Windows. Unpackaged downloads then go to the user Downloads folder (`$XDG_DOWNLOAD_DIR` if set to an absolute path on Linux), which is created if missing. With `--state DIR`, state is isolated to `DIR` and downloads go to the working directory as before. Pass the same state directory to `jd-cli`. Only one window may use a state directory; a second launch exits with a message. The CLI stores URLs and paths in plaintext; never enter secrets.

## Workflow

**CLI and daemon only:** Mirror management, scheduling and Folder Watch do not yet have dedicated desktop screens. Use `jd-cli` to configure these features and the background daemon to run them.

Fresh settings use one connection per file. GoFile entries are capped at three, Filester files at four, and Bunkr file pages, CyberFile files and free Pixeldrain `/u/` files at one. Existing saved limits are preserved. For eligible GoFile files, set Connections above 1 before starting the queue to enable [parallel ranges](../crates/jd-cli/README.md#transfer-modes).

- **LinkGrabber:** type or paste URLs, text or HTML into the visible multiline editor (up to 1 MiB). Collect sends it to `grab -` over stdin for local extraction. **Grab all** sends the input over stdin to `grab - --expand`. It recognizes mixed direct, Bunkr, GoFile, Pixeldrain (including `pixeldrain.eu.cc` albums via official API), Filester and CyberFile links, deduplicates them and expands albums, lists and folders online. **Grab selected** sends `grab - --expand --selected` to resolve a specific `#item=N` entry. Drop a UTF-8 link list, HTML file or Windows `.url` file onto an idle window to append it for review. Dropping does not start a download. The editor shows query strings and fragments; avoid pasting secrets. You can edit and submit another batch while a collection or download is running. Check the inbox before queueing; resolving file pages can also contact the site.
- **CyberFile passwords:** when Grab all or Queue reports a protected CyberFile link, a password field (masked) appears under the error. The password is kept in memory for this app session only, scoped to that CyberFile link, sent to `jd-cli` on stdin and never saved; files found in an unlocked folder inherit it. Start the worker after entering passwords (a running worker keeps the passwords it started with).
- **Preview** is local. Search the inbox, select rows and queue or remove the selection. Check remote metadata and edit the destination or package for a single link.
- **Queue** promotes one link. Queue all and Clear inbox require a CLI with `add-links all` and `remove-links all`. Clearing needs a second click. An active run picks up newly queued jobs as slots open. If the queue has stopped, press Start queue.
- **LinkGrabber selections:** filter by host, type or availability. Duplicate flags are hints, not content comparisons. Check availability contacts sites (four concurrent checks at most). Preview names with `{n}`, `{host}`, `{name}`, `{ext}` or `{file}`. Earlier promotions remain queued if a later rename fails.
- **Downloads:** group by folder or file type, toggle columns, inspect the focused row, or use Shift/Ctrl selection. The Columns panel lists shortcuts. Delete cancels eligible jobs. You can also filter by file, state or `#ID`, sort, change pages, use row menus or select jobs for bulk actions. Start queue runs `start`. The GUI polls `status` once a second during its run. Pause and Cancel are cooperative requests; wait for confirmation in the job state. After the run exits, Resume requeues paused or failed jobs; press Start queue again. Closing the window is not a stop request. With close-to-tray enabled and tray support available, it hides instead. While a run or change is in progress, the first close shows a warning and a second close exits; the CLI run keeps going.
- **Packages:** create, edit, rename or remove packages, browse folders, set priority and unbind jobs. Refresh reloads the catalog, inbox and packages while idle. Avoid concurrent catalog changes from another process. Raw CLI diagnostics are suppressed to keep sensitive input out of errors.
- **Live monitor:** Activity shows the speed history, aggregate ETA and space on the state volume, which may differ from the destination. A running file’s details show progress by segment and the configured connection limit, not a live socket count. Unknown sizes can prevent an ETA.
- **Layout and shortcuts:** adjust widths in Columns. The window geometry and widths are saved in `desktop-layout.json`. Use F5 to refresh, Ctrl+1–6 to change tabs, Ctrl+S to start, Ctrl+G to collect locally in LinkGrabber, Ctrl+M to hide or minimize and Ctrl+Q to quit (Command on macOS).
- **Activity:** start the background CLI worker, check its status or request a graceful stop after its current batch. This worker uses saved limits and extraction preferences, and is intended to outlive the window. On launch the desktop checks the worker and, while it runs or stops, polls its status and job progress every two seconds, refreshing the catalog once it stops. No OS service is installed. Check status after stopping and refresh the catalog. In history, confirm removal twice to release a completed or cancelled job, preserving the output file and history.
- **Desktop integration:** right-click a download and choose Open folder. In Settings, notifications and the Linux tray are opt-in, saved immediately in `desktop-integration.json`. Notifications can show filenames. The tray needs a StatusNotifierItem host and offers Show, Start queue and Quit. Use Quit to exit the UI without stopping the worker.
- **Logs:** inspect job outcomes, filter failures and copy sanitized diagnostics.
- **Extraction:** the persistent archive queue with status, progress, retry, cancel and remove, a parallel-jobs picker (default one) and the after-success cleanup policy (keep by default). Password-protected archives ask for a password in a masked field and remember it for that archive, package or session in memory only; it is passed to `jd-cli extraction run --passwords-stdin` and never saved.
- **Settings:** save bandwidth, connection and stall timeouts, attempts and retry budget. Bandwidth applies immediately; other network changes apply to the next batch. Import and reset fill the form; Save applies changes. Export requires a new file. You can also preview light or dark mode and save it with job, host and connection limits, a default destination and optional archive extraction for foreground and background starts. Revert discards unsaved changes. The settings file is `desktop-settings.json` inside the state directory.

## Headless checks

From `rust/desktop/`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
JD_DESKTOP_TEST_CLI="$PWD/../target/debug/jd-cli" cargo test --workspace -- --include-ignored
```

The last command also exercises the built CLI with synthetic links, an isolated temporary working directory and private state. It does not start transfers. These are custom checks, not a GUI session, Java replay or migration gate.
