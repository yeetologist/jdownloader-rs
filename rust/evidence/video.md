# Wave 2 Video: KVS Demo, StreamCash, My3Cloud

Branch `families/video-2jAsnFPf` from `0681b49d`, local only, not promoted.

## Scope and Java sources

All five Java sources are unmodified `svn_trunk` files (GPLv3), traced first and replayed by `bash rust/tools/javafirst-providers.sh` (`VideoCases`, 42 recorded rows, 0 existing lines changed):

| Java | Revision | Rust |
| --- | --- | --- |
| `KvsDemoCom` | 53511 | [`kvs`](../crates/jd-download/src/kvs.rs) |
| `KernelVideoSharingComV2` | 53996 | [`kvs`](../crates/jd-download/src/kvs.rs) |
| `StreamcashTo` | 52897 | [`streamcash`](../crates/jd-download/src/streamcash.rs), HLS via [`jd_media::ffmpeg::download_hls`](../crates/jd-media/src/ffmpeg.rs) |
| `DoodstreamCom` (extends `XFileSharingProBasic`) | 52693 | [`xfs/dood`](../crates/jd-download/src/xfs/dood.rs) + `Flavor::Dood` / `Content::DoodVideo` / `MY3CLOUD` in [`xfs`](../crates/jd-download/src/xfs.rs) |

Local `yt-dlp` 2026.10.26 has no KVS, KernelVideoSharing, StreamCash, Doodstream or My3Cloud extractor (`generic` only), so native adapters are used. `my3cloud.com` is absent from `DoodstreamCom.getPluginDomains()` in `svn_trunk`; bounded live smoke proved it serves the Doodstream `/pass_md5/` + `&token=` player template, so ONLY `my3cloud.com` is enabled via the reusable XFS Dood specialization (unrelated KVS and Dood domains are not enabled).

## Behaviour

- **KVS Demo (`kvs-demo.com`)**:
  - URL forms: singular `/video/<id>/<slug>/`, plural `/videos/<id>/<slug>/`, optional 2-letter language prefix, `/embed/<id>/`, `/videos/<slug>/`, `www.` alias; rejects explicit ports, userinfo, fragments and other subdomains. Link ID is `kvs-demo.com://<id>` when numeric ID is present.
  - Metadata & variants: Java `getFileTitle` / `removeUnwantedURLTitleStuff` with `.mp4`, deterministic pure-Rust `decryptHash` / `calcSeed` for `function/0/` + `license_code` URLs, `KvsDemoCom` `premium_trailer` override, highest quality selected (never silently downgraded), bounded `Range: bytes=0-0` size probe.
  - Restrictions & errors: offline (403/404/410, `/` redirect, DMCA/deleted) -> `Missing`; private video markers -> `Private` (surfaced at check and refused at download); Cloudflare challenge -> `Captcha`; HTML media bodies rejected and renewed once.
  - Policy: resumable, up to 2 chunks (Java `-2`), unlimited simultaneous (global cap), `Referer` + `X-Requested-With: XMLHttpRequest`.
- **StreamCash (`streamcash.to`)**:
  - URL forms: `/watch/<10 alnum>` and `/embed/<10 alnum>` (canonicalized to `/watch/`), `www.` alias; rejects other lengths, paths, ports, queries and fragments. Link ID is `streamcash.to://<fuid>`.
  - Metadata & HLS: `class="video-title"` + `.mp4` (fallback `<fuid>.mp4`), 404 -> `Missing`, `Video is being processed` -> `Unavailable(300)` (Java 5 min), missing static `.m3u8` -> `Unsupported` (never executes page JS). When `.m3u8` is present, validates `#EXTM3U` (rejects HTML and `#EXT-X-KEY` DRM), picks highest-bandwidth master variant, and downloads via `jd_media::ffmpeg::download_hls` into staging with atomic publication (fails clearly if `ffmpeg` is unavailable).
  - Policy: resumable, up to 20 chunks (Java `0`), unlimited simultaneous.
- **My3Cloud (`my3cloud.com`, Dood specialization in `xfs`)**:
  - URL forms: `/e/<lower alnum>` and `/d/<lower alnum>`, `www.` alias; rejects explicit ports, queries, fragments and other paths. Link ID is `my3cloud.com://<fuid>`.
  - Metadata & flow: reuses `xfs` `Site`/`Flavor::Dood`/`Content::DoodVideo`, `hostweb` session, limits, diagnostics and CLI/desktop plumbing. Extracts `og:title` / `videoInfo.title` / `<title>` (stripping ` - DoodStream` / ` - PoopHD`, enforcing `.mp4`) and `/d/` size (`class="size"`). Follows `/d/` `<iframe src="/e/...">` -> `/pass_md5/...` (with `X-Requested-With: XMLHttpRequest` + `Referer`) -> appends `?token=<token>&expiry=<ms>`. Never executes `doodExe` JS or solves Turnstile/CAPTCHA (`op=validate&gc_response=` and CF challenges surface `Captcha`).
  - Policy: resumable, up to 2 chunks (Java `-2`), up to 10 simultaneous (Java `10`).

## Java replay

`VideoCases` (42 `RESULT` lines in [javafirst-providers.txt](../fixtures/javafirst-providers.txt), recorded from unmodified Java before Rust implementation, 0 existing lines changed) drives `KvsDemoCom`, `StreamcashTo` and `DoodstreamCom` against [synthetic fixtures](../fixtures/video):

| Section | Rows | Rust verification |
| --- | --- | --- |
| Policies (resume, chunks, max simultaneous, link ID) | 3 | `providers::tests`, `provider_contract` |
| Patterns & link IDs (singular `/video/`, `/videos/`, `/embed/`, `/watch/`, `/e/`, `/d/`, invalid) | 17 | `kvs::tests::patterns_and_link_id_match_java`, `streamcash::tests::patterns_and_link_id_match_java`, `provider_contract` |
| KVS Demo linkcheck, `decryptHash`, variants, `premium_trailer`, embed, private, offline | 8 | `kvs::tests::decrypt_hash_matches_java_exact`, `kvs::tests::check_and_resolve_match_java_fixtures` |
| StreamCash linkcheck, processing wait (300 s), missing `.m3u8`, 404 | 8 | `streamcash::tests::check_and_resolve_match_java_fixtures` |
| Doodstream linkcheck, `/d/` size, offline iframe/title, Turnstile fatal | 6 | `xfs::tests::my3cloud_dood_matches_java_fixtures` |

Recorded differences:
- Rust surfaces KVS private videos, StreamCash processing/missing-src, and Dood Turnstile/challenge as typed `Restriction` values during `check` (keeping extracted filenames), whereas Java reports `AvailableStatus.TRUE` on check and fails only on download.
- Rust rejects explicit URL ports and never executes third-party `doodExe` JavaScript.

## Application integration

- Contract kits ([jd-download](../crates/jd-download/tests/provider_contract.rs), [jd-cli](../crates/jd-cli/tests/provider_contract.rs)) verify all 11 registered native providers (`KvsDemo`, `Streamcash`, `My3cloud` added) across dispatch, aliases, distinct IDs, invalid/lookalike URLs, Folder Watch, limits and diagnostics.
- [CLI e2e](../crates/jd-cli/tests/video.rs) runs on loopback servers (`JD_VIDEO_LOOPBACK_PORT`, `JD_XFS_LOOPBACK_PORT`): alias dedupe across singular `/video/`, `/videos/`, `/embed/`, `/watch/`, `/e/`, `/d/`; typed restriction exit codes (81 private/account, 78 processing/unavailable, 73 unsupported, 82 CAPTCHA); `SIGKILL` interruption and ranged resume for KVS Demo and My3Cloud; synthetic 1.0 s MPEG-TS HLS download and atomic `.mp4` publication via `ffmpeg` for StreamCash (plus clear failure when `JD_FFMPEG` is missing); `history --provider kvs-demo|streamcash|my3cloud`.
- Desktop: history filter chips added in `desktop/src/insights/history.rs`; LinkGrabber routing, restrictions, details and diagnostics come from the CLI JSON without layout changes.

## Live bounded smoke

One probe per allocated input index via `probe.py`, never repeated, sanitized structure only (temporary response files removed immediately):

| Input | Result |
| --- | --- |
| 1 KVS Demo (`/video/<digits>/<slug>/`) | HTTP 200 (179,816 B): `license_code`, `kt_player`, 2 `video_url*` + `_text` variants, 21 `/get_file/`, 27 `.mp4`, `h1`/`title`/`og:title` |
| 2 StreamCash (`/watch/<10 alnum>`) | HTTP 200 (24,077 B): `class="video-title"`, `video-js`, `<title>`; 0 static `.m3u8`/`.mp4` in initial HTML (dynamic/unsupported without JS execution) |
| 3 My3Cloud (`/e/<12 alnum>`) | HTTP 200 (139,098 B): `/pass_md5/`, `&token=`, Doodstream branding, `<video>`, `video-js`, `h1`/`title`, plus Cloudflare challenge/Turnstile markers |

## Limits and follow-up

- StreamCash live landing HTML did not contain a static `.m3u8` URL; static-HTML HLS extraction works per Java `StreamcashTo`, and pages without static `.m3u8` fail clearly as `Unsupported` without executing page JS.
- My3Cloud live landing HTML contained Cloudflare challenge/Turnstile markers alongside the Dood player template; challenges are surfaced as `Captcha` and never bypassed.
- No folder crawlers are enabled for these three providers (Java has none for KVS Demo or StreamCash; My3Cloud folder support was not in scope).
