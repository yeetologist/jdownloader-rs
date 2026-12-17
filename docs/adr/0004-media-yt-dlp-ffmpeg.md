# Delegate media extraction and muxing to yt-dlp, FFmpeg and FFprobe

Use external `yt-dlp`, `ffmpeg` and `ffprobe` processes for supported media sites, playlists, HLS/DASH manifests, stream muxing, transcoding and media verification instead of porting per-site Java extractors or reimplementing codecs in Rust. Existing native GoFile, Bunkr and direct HTTP paths remain owned by `jd-download`, as do the persistent Turso queue, scheduler, staging, disk preflight and atomic file publication.

## Considered Options

- **Port Java hoster/decrypter extractors and media muxing directly**: rejected because maintaining hundreds of site extractors, signature solvers and streaming manifest parsers duplicates `yt-dlp` and cannot keep pace with upstream site changes.
- **Embed Python or link libav/FFmpeg C libraries**: rejected to avoid runtime embedding, unsafe FFI bindings and license/redistribution complexity.

## Consequences

- Media functionality lives in a dedicated `rust/crates/jd-media` crate invoked via direct async process arguments (`--ignore-config`, `--no-config-locations`, `--no-plugins`), never shells, with bounded drained logs, redaction and full child termination on cancel/timeout.
- Tool discovery follows `explicit path > managed user-local > PATH`, validating versions and capabilities; missing tools degrade only media features with clear diagnostics and never claim fake verification.
- Java references (`svn_trunk/src/org/jdownloader/controlling/ffmpeg/`, `svn_trunk/src/org/jdownloader/downloader/hls/HLSDownloader.java`, `svn_trunk/src/jd/plugins/hoster/YoutubeDashV2.java`, plus queue and disk space policies) define muxing, probing, temp isolation and cleanup expectations; official `yt-dlp`/`ffmpeg`/`ffprobe` behavior is authoritative where Java has no equivalent.
- Persistent Turso state stores only stable public media identity, sanitized versioned metadata and user preferences—never expiring signed URLs or raw extractor JSON.
