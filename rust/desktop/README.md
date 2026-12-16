# jd-desktop

A native iced 0.14 front end using tiny-skia (no wgpu). The GUI is a separate Cargo workspace. It launches the matching [jd-cli](../crates/jd-cli/README.md) directly, without a shell, and does not open the databases itself.

## Build and run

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

Alternatively, install `jd-cli` beside `jd-desktop` and leave `JD_CLI` unset. The override must be an absolute path to a trusted executable. On Windows use the `.exe` binaries. The default state directory is `.jd-state` in the working directory. For persistent use, choose a dedicated private directory outside the downloads folder and pass the same `--state DIR` to both programs. Unpackaged downloads go to the **working directory**, not the executable directory. The CLI stores URLs and paths in plaintext; never enter secrets.

## Workflow

- **LinkGrabber:** type a URL or use Paste to replace the masked input with text or HTML (up to 1 MiB). Collect sends it to `grab -` over stdin for local extraction. Fetch Bunkr instead passes a single public album or file address to `grab` on the command line and contacts the site. Query strings and fragments are not displayed. Check the inbox before queueing; resolving file pages can also contact the site.
- **Queue** promotes one link. Queue all and Clear inbox require a CLI with `add-links all` and `remove-links all`. Clearing needs a second click. Promotion and starting transfers are separate operations.
- **Downloads:** Start queue runs `start`. The GUI polls `status` once a second during its run. Pause and Cancel are cooperative requests; wait for confirmation in the job state. After the run exits, Resume requeues paused or failed jobs; press Start queue again. Closing the window is not a stop request. Wait for the run to finish before exiting.
- **Packages:** inspect priorities, names and folders. Use the CLI to create packages and assign jobs. Refresh reloads the catalog, inbox and packages while idle. Avoid concurrent catalog changes from another process. Raw CLI diagnostics are suppressed to keep sensitive input out of errors.

## Headless checks

From `rust/desktop/`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
JD_DESKTOP_TEST_CLI="$PWD/../target/debug/jd-cli" cargo test --workspace -- --include-ignored
```

The last command also exercises the built CLI with synthetic links, an isolated temporary working directory and private state. It does not start transfers. These are custom checks, not a GUI session, Java replay or migration gate.
