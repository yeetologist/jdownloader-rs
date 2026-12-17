# JDownloader Rust — portable preview

Unofficial native migration, not the original JDownloader application. No Java or installer required. These internal staged artifacts have no release signature. A checksum detects corruption, not a malicious replacement.

## Variants and target naming

Host-target portable archives follow `jdownloader-rs-<rev12>-<target>[-media][-debug].{tar.gz|zip}`:

- **Standard** (`--variant standard`): paired `jd-cli` and `jd-desktop`, portable launcher (`jd-portable.sh` or `jd-portable.cmd`), diagnostics (`jd-doctor.py`), `MANIFEST.json`, `PROVENANCE.json`, `THIRD-PARTY.txt`, `BUILD.txt` and license/notice texts.
- **Media-enabled** (`--variant media`): adds `MEDIA-TOOLS.md` and declares optional external media tool expectations (`yt-dlp`, `ffmpeg`, `ffprobe`) in `MANIFEST.json` and `BUILD.txt`. Portable archives do **not** redistribute third-party media binaries; see `MEDIA-TOOLS.md`.

Supported host targets: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`.

## Verify checksums

If downloaded from Actions, unpack the outer artifact first. From the directory containing the archive and its `.sha256` sidecar (or `SHA256SUMS`), substitute the actual archive name:

- Linux: `sha256sum -c NAME.tar.gz.sha256` (or `sha256sum -c SHA256SUMS`)
- macOS: `shasum -a 256 -c NAME.tar.gz.sha256`
- Windows PowerShell: compare `(Get-FileHash NAME.zip -Algorithm SHA256).Hash` with the first field of `Get-Content NAME.zip.sha256` (case insensitive).

## Clean install and portable launch

Extract the verified archive into a new, clean directory. Keep `jd-desktop` and `jd-cli` together, leave `JD_CLI` unset unless overriding with an absolute path to a trusted matching `jd-cli`, and use the binaries for your OS and architecture. Windows names end in `.exe`. Linux needs a compatible glibc, X11 or Wayland, system fonts and libxkbcommon. OS security policies may block untrusted applications.

- **Direct launch (isolated state outside the bundle):** from a dedicated downloads directory, run `/path/to/jd-desktop --state /private/path/queue` or `/path/to/jd-cli --state /private/path/queue list`. On Windows use e.g. `C:\Tools\jd\jd-desktop.exe --state C:\Private\queue`.
- **Portable launcher:** run `./jd-portable.sh` (Linux/macOS) or `jd-portable.cmd` (Windows) from inside the extracted bundle. It resolves the paired sibling `jd-cli` automatically and defaults `--state` to `<bundle>/portable-state` unless `--state` is passed. Pass `--cli ...` to invoke the paired `jd-cli`.

Use absolute paths and a private writable state directory outside downloads. URLs and paths can be stored in plaintext. Do not use secrets. See `CLI.md` and `Desktop.md` for command and workflow details; their build instructions refer to the source checkout.

## Dependency diagnostics

Run `python3 jd-doctor.py` (or `python jd-doctor.py` on Windows) inside the extracted bundle directory to verify:

- Every file against `MANIFEST.json` SHA-256 digests
- Paired `jd-cli` and `jd-desktop` presence, permissions and `JD_CLI` override validity
- Linux shared library availability (`ldd`) and display environment hints
- Optional external media tools (`yt-dlp`, `ffmpeg`, `ffprobe`) on `PATH` or via `--yt-dlp`, `--ffmpeg`, `--ffprobe`

Missing media tools are reported as warnings and do not fail core readiness; pass `--require-media` to require all three media tools and `--json` for machine-readable output.

## Upgrade and rollback

Keep your state directory (`--state DIR` or OS default user data directory) separate from the extracted bundle directory.

1. **Before upgrading:** close `jd-desktop` and stop any background worker (`jd-cli --state DIR daemon-stop`). Wait until `daemon-status` reports stopped.
2. **Back up state:** copy the state directory to a timestamped private backup outside the bundle.
3. **Install side-by-side:** verify the new archive's `.sha256`, extract it into a new directory (do not overwrite an in-use directory in place), and run `python3 jd-doctor.py --state DIR` inside the new directory.
4. **Verify:** run `new-bundle/jd-cli --state DIR list` to confirm the queue and history load cleanly before removing the previous bundle directory.
5. **Rollback:** if the new bundle fails to launch or behaves unexpectedly, stop any running worker, switch back to the previous bundle directory, and—if the new bundle modified state incompatibly—restore the pre-upgrade state backup directory before relaunching the previous bundle.

## Attribution and provenance

JDownloader Rust is GPL-3.0-or-later, without warranty; see `LICENSE.txt`. Credits to the JDownloader project and JD-Team. See `jd-distance.NOTICE` and `jd-form.NOTICE` for original sources and copyrights. The Rust entity decoder adapts HTMLEntities.java, copyright (c) 2004–2005 Tecnick.com S.r.l., Nicola Asuni, changes by JD-Team (LGPL, see `LGPL-2.1.txt`), with data based on the [W3C HTML 4 character references](https://www.w3.org/TR/html401/sgml/entities.html).

`THIRD-PARTY.txt` lists Cargo dependency metadata, a summary of crates lacking embedded license text files, and available top-level license/notice texts. `PROVENANCE.json` records exact commit, target, rustc version, Cargo crate inventory, external media tool policy and pinned `nixpkgs` lock metadata. Before redistribution, review dependency and upstream terms, complete any missing notices and provide corresponding source. `BUILD.txt` identifies the checkout commit in `yeetologist/jdownloader-rs`, native target, variant and Rust compiler; debug inputs are supplied by the tester and not verified against that commit.

## Rebuild from source

Use a clean Git checkout including `rust/` and `svn_trunk/ressourcen/{license.txt,licenses/lgplv2.txt}`, Python 3.11+, Git and stable Rust with the native linker. From the repository root on each host:

```sh
python3 -B rust/packaging/test_bundle.py
python3 -B rust/packaging/test_workflows.py
python3 rust/packaging/bundle.py --variant all --write-checksums
```

Use `python` on Windows. Both native release builds use their own Cargo lockfiles. For offline builds cache the target dependencies for both workspaces first and set `CARGO_NET_OFFLINE=true`. Archives, sidecar `.sha256` files and `SHA256SUMS` go to `rust/target/bundles/` or `--out DIR`. The packer uses fixed timestamps, owners, modes and sorted order for repeatable archives given identical inputs, Python and compression libraries. This does not guarantee bit-identical compiler output across machines.

For an offline smoke check with cached dependencies, build `cargo build --locked --bin jd-cli --manifest-path rust/Cargo.toml` and `cargo build --locked --manifest-path rust/desktop/Cargo.toml`. Copy both debug executables to one temporary directory and pass `--debug-dir DIR` to the packer. Debug archives have a `-debug` suffix. Only the named binaries and explicit documentation are included.

## Nix

From a checkout with flakes enabled:

- Standard: `nix run .#jd-desktop -- --state /private/path/queue` or `nix run .#jd-cli -- --state /private/path/queue list`
- Media-enabled (wraps `PATH` with `yt-dlp` and `ffmpeg` from pinned `nixpkgs`): `nix run .#jd-desktop-media -- --state /private/path/queue` or `nix run .#jd-cli-media -- --state /private/path/queue list`
- Media dev shell: `nix develop .#media`

`nix build .#jd-desktop` installs both binaries side by side, plus `share/applications/jd-desktop.desktop` and a scalable icon. On Linux the desktop wrapper adds libxkbcommon, Wayland, X11, libglvnd, Vulkan, fontconfig and freetype to `LD_LIBRARY_PATH`. `nix flake check` validates the entry, icon, standard and media wrappers and offline queue commands. The flake does not install anything system-wide; for menu integration, add the package to your own profile or configuration.

## Offline checks

`python3 -B rust/packaging/smoke_bundle.py ARCHIVE [--jobs N] [--upgrade-from OLD_ARCHIVE]` verifies the sidecar checksum, extracts into a clean temporary directory with spaces, checks documentation and `PROVENANCE.json`, runs `jd-doctor.py` with both missing and synthetic media tools, checks paired desktop/CLI discovery and portable launcher behavior, executes an offline synthetic loopback ZIP download and extraction, exercises a clean install → upgrade → rollback cycle, and runs the stress harness against the bundled CLI. `python3 -B rust/tools/stress.py PATH/TO/jd-cli [--jobs 1000] [--parallel 16] [--repeat 2] [--seed TEXT]` grabs and drains N synthetic jobs (1 byte–8 KiB, derived from the seed) from a loopback server in fresh temporary state.
