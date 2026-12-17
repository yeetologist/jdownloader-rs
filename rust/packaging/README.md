# JDownloader Rust — portable preview

Unofficial native migration, not the original JDownloader application. No Java or installer required. These internal test artifacts have no release signature. A checksum detects corruption, not a malicious replacement.

## Verify and use

If downloaded from Actions, unpack the outer artifact first. From the directory containing the archive and its `.sha256` file, substitute the actual archive name:

- Linux: `sha256sum -c NAME.tar.gz.sha256`
- macOS: `shasum -a 256 -c NAME.tar.gz.sha256`
- Windows PowerShell: compare `(Get-FileHash NAME.zip -Algorithm SHA256).Hash` with the first field of `Get-Content NAME.zip.sha256` (case insensitive).

Extract the verified archive into a new directory. Keep `jd-desktop` and `jd-cli` together, leave `JD_CLI` unset and use the binaries for your OS and architecture. Windows names end in `.exe`. Linux needs a compatible glibc, X11 or Wayland, system fonts and libxkbcommon. OS security policies may block untrusted applications.

From a dedicated downloads directory, run `/path/to/jd-desktop --state /private/path/queue` or `/path/to/jd-cli --state /private/path/queue list`. On Windows use e.g. `C:\Tools\jd\jd-desktop.exe --state C:\Private\queue`. Use absolute paths and a private writable state directory outside downloads. The working directory matters; state is not stored in the bundle. URLs and paths can be stored in plaintext. Do not use secrets. See `CLI.md` and `Desktop.md` for command and workflow details; their build instructions refer to the source checkout.

## Attribution and source

JDownloader Rust is GPL-3.0-or-later, without warranty; see `LICENSE.txt`. Credits to the JDownloader project and JD-Team. See `jd-distance.NOTICE` and `jd-form.NOTICE` for original sources and copyrights. The Rust entity decoder adapts HTMLEntities.java, copyright (c) 2004–2005 Tecnick.com S.r.l., Nicola Asuni, changes by JD-Team (LGPL, see `LGPL-2.1.txt`), with data based on the [W3C HTML 4 character references](https://www.w3.org/TR/html401/sgml/entities.html).

`THIRD-PARTY.txt` lists Cargo dependency metadata and available top-level license and notice texts. Some crates ship metadata only. Before redistribution, review dependency and upstream terms, complete any missing notices and provide corresponding source. `BUILD.txt` identifies the checkout commit in `yeetologist/jdownloader-rs`, native target and Rust compiler; debug inputs are supplied by the tester and not verified against that commit.

## Rebuild from source

Use a clean Git checkout including `rust/` and `svn_trunk/ressourcen/{license.txt,licenses/lgplv2.txt}`, Python 3.11+, Git and stable Rust with the native linker. From the repository root on each host:

```sh
python3 -B rust/packaging/test_bundle.py
python3 rust/packaging/bundle.py
```

Use `python` on Windows. Both native release builds use their own Cargo lockfiles. For offline builds cache the target dependencies for both workspaces first and set `CARGO_NET_OFFLINE=true`. Archives and sidecar SHA-256 sums go to `rust/target/bundles/` or `--out DIR`. The packer uses fixed timestamps, modes and order for repeatable archives given identical inputs, Python and compression libraries. This does not guarantee bit-identical compiler output across machines.

For an offline smoke check with cached dependencies, build `cargo build --locked --bin jd-cli --manifest-path rust/Cargo.toml` and `cargo build --locked --manifest-path rust/desktop/Cargo.toml`. Copy both debug executables to one temporary directory and pass `--debug-dir DIR` to the packer. Debug archives have a `-debug` suffix. Only the named binaries and explicit documentation are included.

## Nix

From a checkout with flakes enabled: `nix run .#jd-desktop -- --state /private/path/queue` or `nix run .#jd-cli -- --state /private/path/queue list`. `nix build .#jd-desktop` installs both binaries side by side, plus `share/applications/jd-desktop.desktop` and a scalable icon. On Linux the desktop wrapper adds libxkbcommon, Wayland, X11, libglvnd, Vulkan, fontconfig and freetype to `LD_LIBRARY_PATH`. `nix flake check` validates the entry, icon, wrapper and an offline queue command. The flake does not install anything system-wide; for menu integration, add the package to your own profile or configuration.

## Offline checks

`python3 -B rust/packaging/smoke_bundle.py ARCHIVE [--jobs N]` verifies the sidecar checksum, extracts into a temporary directory, checks the documents and desktop argument handling, queues one job and runs the stress harness against the bundled CLI. `python3 -B rust/tools/stress.py PATH/TO/jd-cli [--jobs 1000] [--parallel 16] [--repeat 2] [--seed TEXT]` grabs and drains N synthetic jobs (1 byte–8 KiB, derived from the seed) from a loopback server in fresh temporary state. It prints one JSON line per repeat. The `manifest_sha256` depends only on jobs and seed; timings vary. It exits nonzero unless every job completes byte-exact, no stray files remain and all repeats agree.
