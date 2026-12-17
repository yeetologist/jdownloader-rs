# Media Integration Progress (`yt-dlp` + `FFmpeg` + `FFprobe`)

Branch: `feature/media-yt-dlp-ffmpeg` (based on `rust-migration`).
Decision record: [ADR 0004](../docs/adr/0004-media-yt-dlp-ffmpeg.md).

## Java-First Reference Summary

| Capability | Java Reference | Rust Ownership & Behavior |
| --- | --- | --- |
| FFmpeg/FFprobe discovery & commands | `svn_trunk/src/org/jdownloader/controlling/ffmpeg/{FFmpeg,FFprobe,AbstractFFmpegBinary,FFmpegSetup}.java` | `jd-media::tools`, `jd-media::ffmpeg`, `jd-media::probe` (`explicit > managed > PATH`, version/capability check, `-show_format -show_streams -of json`) |
| HLS manifest & stream handling | `svn_trunk/src/org/jdownloader/downloader/hls/HLSDownloader.java` | Delegated to `yt-dlp` via `jd-media::transfer` with isolated per-job staging and FFprobe verification |
| DASH muxing & metadata | `svn_trunk/src/jd/plugins/hoster/YoutubeDashV2.java` | Stream-copy muxing (`-c copy`), metadata/chapter preservation, no unnecessary re-encoding |
| Queue, disk preflight, publication | `jd-download::{catalog,scheduler,space,publish,staging}` | Reused directly; `jd-media` never duplicates scheduler or bypasses atomic publication |

## Phase Status

| Phase | Scope | Status | Verification |
| --- | --- | --- | --- |
| 1. Governance & ADR | `AGENTS.md`, `ADR 0004`, `MEDIA_PROGRESS.md`, `HANDOFF.md`, `PORT_MAP.md` | Done | Committed (`4902dfce`) |
| 2. `jd-media` Core Crate | Tool discovery (`explicit > managed > PATH`), managed SHA-256 install/rollback/active-job guard, supervised async process runner (no shell, `--ignore-config --no-config-locations --no-plugin-dirs`, bounded redaction, cancellation), routing (preserves GoFile/Bunkr/direct, routes media/playlists/manifests, manual override), sanitized versioned JSON metadata (`schema_version: 1`), quality/audio/subtitle/metadata selection, FFmpeg/FFprobe, isolated transfer/staging/collision/disk preflight, bounded thumbnail cache | Done | 8/8 real-tool synthetic tests passing, strict clippy & fmt clean (`80fc73e6`) |
| 3. Persistent Queue & CLI | Turso v2→v3 `catalog_media` migration (public identity + sanitized prefs only, `extractor+media_id+variant` dedup, `forget` cleanup), `tools status/doctor`, `media inspect/formats/playlist/probe/add/list/local`, unified `start`/`daemon`/`history`/controls sharing existing queue slots & rate limits | Done | Full workspace tests + 2/2 CLI media end-to-end tests + 8/8 catalog tests passing, strict clippy & fmt clean (`567d0565`) |
| 4. Desktop End-to-End | `jd-desktop` Media Grabber in LinkGrabber (analyze, preview, quality/audio/subtitle/collision/package controls, bulk edits, mixed URL prompt, queue), Settings tool path overrides & `auto_analyze_paste`, Tool Doctor diagnostics panel, unified Downloads & History | Done | 65/65 desktop unit tests + `desktop_media_end_to_end_via_cli` passing, strict clippy & fmt clean (`f4c5e976`) |
| 5. Packaging, Synthetic Benchmark & Authorized Live Check | Optional `jd-cli-media` / `jd-desktop-media` Nix packages and `media` devShell; synthetic loopback benchmark; single authorized public live video test | Done | `flake.nix` committed (`c50586d5`); benchmark & live outcomes below |

## Synthetic Like-for-Like Benchmark (Local Loopback)

Workload: locally generated 10 s 1280×720 H.264/AAC MP4 (`532,923` bytes) served over ephemeral `127.0.0.1` loopback HTTP.

- Standalone `yt-dlp` + `ffprobe`: `0.840 s`
- Integrated `jd-cli media add` + `jd-cli start` (tool discovery + `inspect` + Turso enqueue + `yt-dlp` transfer + metadata/chapter embed + `ffprobe` verify + atomic publish + history commit): `2.934 s` (`+2.094 s` overhead from extra `yt-dlp` inspect/probe invocations and default metadata embedding; steady-state transfer throughput is governed by `yt-dlp`)

## Authorized Public Live Media Test (Sanitized)

Single user-authorized public video (`--no-playlist`), fresh isolated temporary state and output directories, no personal configuration, cookies, credentials, or workarounds. All temporary files deleted immediately after test.

| Check | Standalone `yt-dlp` Baseline | Integrated `jd-cli` Workflow |
| --- | --- | --- |
| Inspection | PASS (`8.79 s`, `extractor=Youtube`, `duration=1035 s`, `48` formats) | PASS (`4.83 s`, `schema_version=1`, `extractor=Youtube`, `duration=1035 s`, `48` formats, sanitized JSON) |
| Transfer (`360p` preset) | PASS (`9.88 s`, `36,860,394` bytes) | PASS (`19.30 s` incl. inspect + enqueue + metadata/chapter embed + verify + publish, `36,860,772` bytes) |
| Verification (`ffprobe`) | PASS (`2` streams: `audio`, `video`, `duration=1034.981 s`) | PASS (`2` streams: `audio`, `video`, `duration_ms=1034981`, Turso `Completed` history recorded) |

## Open Items, Platform Limits & Overlap Notes

- **Platform limits**: Verified on Linux (`x86_64`) with real `yt-dlp 2026.10.26` and `ffmpeg`/`ffprobe 9.0.2`. Windows and macOS native builds/GUI and Nix macOS evaluation remain CI-only until hosted runners execute them.
- **Deferred / follow-up**: Livestream recording (deferred per approved plan); interactive desktop collision resolution modal when `Ask` triggers during background daemon execution (currently surfaces actionable error without overwriting); thumbnail image rendering widget in desktop rows (bounded disk cache implemented in `jd-media::thumb`).
- **Parallel worker overlap**: Coordinator should review merge overlap in `AGENTS.md`, `rust/HANDOFF.md`, `rust/PORT_MAP.md`, `rust/Cargo.toml`, `rust/crates/jd-download/src/catalog.rs`, `rust/crates/jd-cli/src/{main,queued}.rs`, and `rust/desktop/src/{cli,main,settings,view}.rs`.
