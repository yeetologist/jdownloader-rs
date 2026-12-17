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
| 1. Governance & ADR | `AGENTS.md`, `ADR 0004`, `MEDIA_PROGRESS.md`, `HANDOFF.md`, `PORT_MAP.md` | Done | Docs reviewed |
| 2. `jd-media` Core Crate | Tool discovery, supervised async process runner, routing, sanitized metadata, format selection, playlists, FFmpeg/FFprobe, transfer, thumbnail cache | In progress | Pending |
| 3. Persistent Queue & CLI | Turso versioned migration + rollback, `tools status/doctor`, `media inspect/formats/add/playlist/probe/local`, unified `grab/start/daemon/list/controls` | Pending | Pending |
| 4. Desktop End-to-End | LinkGrabber media preview/variants/bulk edit, unified queue/progress, tool settings/doctor, collision & error UX | Pending | Pending |
| 5. Packaging, Benchmarks & Authorized Live Test | Nix media option, synthetic integrated vs standalone benchmark, single authorized public live test | Pending | Pending |

## Commits & Overlap Notes

- Parallel worker note: another worker is fixing Java parity in the original checkout on `rust-migration`; overlap areas to review at coordinator integration time are `AGENTS.md`, `rust/HANDOFF.md`, `rust/PORT_MAP.md`, `rust/Cargo.toml`, `rust/crates/jd-download/src/catalog.rs`, `rust/crates/jd-cli/`, and `rust/desktop/`.

## Open Blockers / Limits

- None recorded yet.
