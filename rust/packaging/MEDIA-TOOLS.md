# Optional Media Tools (`yt-dlp`, `FFmpeg`, `FFprobe`)

JDownloader Rust delegates media site extraction, playlists, HLS/DASH manifests, stream muxing and media verification to external `yt-dlp`, `ffmpeg` and `ffprobe` processes (see `docs/adr/0004-media-yt-dlp-ffmpeg.md` on the media integration branch). Native direct HTTP, GoFile, Bunkr, queue management and archive extraction do not require these tools.

## Redistribution and Provenance Policy

Portable release archives (`-media` and standard variants) do **not** bundle or redistribute third-party `yt-dlp`, `ffmpeg` or `ffprobe` binaries. This avoids unreviewed binary redistribution and platform-specific codec licensing conflicts.

| Tool | Upstream Source | License | Portable Archive | Nix `-media` Package |
| --- | --- | --- | --- | --- |
| `yt-dlp` | `https://github.com/yt-dlp/yt-dlp` | The Unlicense | External only (not bundled) | Built from pinned `nixpkgs` in `flake.lock` |
| `ffmpeg` | `https://ffmpeg.org/` | LGPL-2.1-or-later or GPL-2.0-or-later (build-dependent) | External only (not bundled) | Built from pinned `nixpkgs` in `flake.lock` |
| `ffprobe` | `https://ffmpeg.org/` | LGPL-2.1-or-later or GPL-2.0-or-later (build-dependent) | External only (not bundled) | Built from pinned `nixpkgs` in `flake.lock` |

## Installing External Tools for Portable Bundles

- **Linux:** install `yt-dlp` and `ffmpeg` from your distribution package manager, or use `nix run .#jd-desktop-media` / `nix run .#jd-cli-media`.
- **macOS:** install `yt-dlp` and `ffmpeg` via Homebrew (`brew install yt-dlp ffmpeg`) or MacPorts, or use the Nix media packages.
- **Windows:** install `yt-dlp` and `ffmpeg` via `winget` (`winget install yt-dlp.yt-dlp Gyan.FFmpeg`) or Scoop, and ensure `yt-dlp.exe`, `ffmpeg.exe` and `ffprobe.exe` are on `PATH`.

## Diagnostics and Graceful Degradation

Run `python3 jd-doctor.py` (or `python jd-doctor.py` on Windows) inside the extracted bundle directory:

- Default mode checks bundle integrity, paired `jd-cli` / `jd-desktop` binaries, runtime libraries and optional media tools. Missing media tools are reported as warnings and do not fail core readiness.
- Pass `--require-media` to verify that `yt-dlp`, `ffmpeg` and `ffprobe` are all discoverable and runnable.
- Pass `--yt-dlp PATH`, `--ffmpeg PATH` or `--ffprobe PATH` to test explicit tool locations without modifying `PATH`.
