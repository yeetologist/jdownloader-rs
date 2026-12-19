# XFileSharing (Wave 1): UploadRAR, KatFile, LuluStream

Branch `families/xfs-2jAsnFPf` from `faf84fc7`, local only, not promoted.

## Scope and Java sources

All five Java sources are unmodified `svn_trunk` files (GPLv3), compiled and replayed by `bash rust/tools/javafirst-providers.sh` (`XfsCases`):

| Java | Revision | Rust |
| --- | --- | --- |
| `XFileSharingProBasic` | 54355 | [`xfs`](../crates/jd-download/src/xfs.rs), [`xfs/page`](../crates/jd-download/src/xfs/page.rs), [`xfs/file`](../crates/jd-download/src/xfs/file.rs) |
| `GenericXFileShareProFolder` | 54283 | [`xfs/crawl`](../crates/jd-download/src/xfs/crawl.rs) |
| `UploadrarCom` | 54217 | `UPLOADRAR` in [`xfs/sites`](../crates/jd-download/src/xfs/sites.rs) plus `Flavor::Uploadrar` arms |
| `KatfileCom` | 54010 | `KATFILE` plus `Flavor::Katfile` arms |
| `LulustreamCom` | 54324 | `LULUSTREAM` plus `Flavor::Lulustream` arms |

The shared scoped anonymous session (cookie jar, https-only page hosts, 4 MiB page limit, 5 redirects, 32 cookies, cancellation, loopback test hook) moved from CyberFile into [`hostweb`](../crates/jd-download/src/hostweb.rs); CyberFile now uses it through a 51-line adapter. Registry entries are one `Spec` each in [`providers`](../crates/jd-download/src/providers.rs) built by `xfs_spec`, plus one contract `Case` each in [`provider_cases`](../crates/jd-download/tests/support/provider_cases.rs).

## Behaviour

- **URL forms**: NORMAL `/fuid[/name[.html]]`, SHORT `/d/<12`, official `/d/fuid`, `/e/fuid`, `/embed-fuid.html` (LuluStream: `embed-fuid` and `embed/fuid`, no `.html`), case-insensitive, `www.` aliases, dead-domain rewrite to the main host, `killcode` removal. Link ID is `<main host>://<fuid>`, as Java `getLinkID`. Explicit ports, user info, fragments, queries and subdomains other than `www.` are rejected (Java accepts ports; Rust rejects them by design).
- **Metadata**: Java scan order (`fname` input, `dfilename`, sharebox textareas, "You have requested", tables, `statd`/`fsize`, generic size with the file name removed), kibi units, UploadRAR `<p>size:` override, LuluStream `og:title`/`h1.h5` names with forced `.mp4`, abuse-page name fallback for UploadRAR/KatFile, truncated `&#133;` names replaced.
- **Public forms**: `download1` (KatFile builds it from `FILE_ID`/`FNAME`/`REFERER`/`USR_LOGIN`), up to three `download2` rounds, `device_id` UUID for KatFile, `adblock_detected=0`, Java direct-link regexes; UploadRAR treats a direct link as fake while a `download2` form is present.
- **Delays**: Java countdown regexes and KatFile `estimated_time` (tenths), applied before `download2` only; UploadRAR skips them (`isPreDownloadWaittimeSkippable`). Waits over 600 s become `RateLimited` deferrals instead of sleeping. LuluStream official download waits 5 s.
- **Errors** (`checkErrors`, `checkServerErrors`, `checkResponseCodeErrors`, last resort): download limit parsed d/h/m/s (+1 s, default 1 h), 20-files limit 15 min, IP slots 5 min, generation/expired session/processing 10 min, maintenance 30 min, HTTP 403/404/416/500 5 min, 503 15 min, `Wrong IP`/`Expired` 2 h, `No file` 30 min. Typed as `RateLimited(s)`/`Unavailable(s)` and fed to the engine's host/file deferrals.
- **Restrictions are shown, never solved**: CAPTCHA (reCAPTCHA/hCaptcha/Turnstile/image), Cloudflare challenge, premium-only, account required, password, refused downloads. `xfs::Info` keeps the name and size beside `restriction`; CLI `check`, `add-link` and downloads exit with typed codes (81 account/premium, 82 CAPTCHA, 75 password, 84 refused) shown as desktop messages and row restrictions.
- **Renewal and resume**: a stale or HTML media response re-runs the public flow once; HTML is never saved as content. UploadRAR and LuluStream resume with ranges; KatFile strips `Range`/`If-Range`, so interrupted jobs restart from zero as Java `isResumeable=false`. Chunks: KatFile 1 connection / 1 job; UploadRAR and LuluStream follow Java unlimited (0) capped at the direct cap of 20.
- **Folders** (KatFile `.com/.vip/.online/.cloud`, `users/`, `folder/`, `f/`): Java row parsing, package name from the folder title, `paging` links and `setPagination` POST pagination, stopping on a page with no new items. Subfolders are child-only and crawled in place with bounds: depth 8, 64 folders, 100 pages per folder, 5000 files. Missing → not found, `Guest access not possible` → account, empty → empty; a failed subfolder keeps sibling rows and returns a partial failure (exit 83).
- **Video**: local yt-dlp 2026.10.26 has no LuluStream, XFileShare or Dood extractor (generic only), so LuluStream uses the native official `/d/` download. Variants `l/n/h/o/x` are parsed with resolution and size; the best one is chosen and recorded as the job variant (for example `original 1920x1080`), never silently downgraded. HLS-only (`.m3u8`) pages fail as unsupported, as Java treats HLS as DRM.

## Java replay

`XfsCases` (120 `RESULT` lines in [javafirst-providers.txt](../fixtures/javafirst-providers.txt), recorded from Java, 0 existing lines changed) drives the unmodified plugins against [synthetic fixtures](../fixtures/xfs). The fixtures and [error texts](../fixtures/xfs/error_texts.txt) are shared with the Rust tests:

| Java section | Rows | Rust test |
| --- | --- | --- |
| policy (domains, rewrite, resume, chunks, max, content URL, fallback name, link ID) | 3 | `xfs::tests::policy_matches_java` |
| pattern (host and folder crawler match, link ID) | 41 | `patterns_match_java_except_explicit_ports` |
| info (linkcheck) | 12 | `link_checks_match_java_with_restrictions_surfaced` |
| flow (download1/2, waits, password, reCAPTCHA, limits, official video) | 8 | `downloads_follow_java_flows` |
| errors × 3 hosts, HTTP codes, server bodies | 27 + 5 + 9 | `error_table_matches_java` |
| crawl (rows, sizes, packages, pagination, subfolders, errors) | 15 | `folders_match_java_with_bounded_recursion`, `folder_errors_and_partial_failures_match_java` |

Recorded differences, all asserted explicitly in the tests:

| Case | Java | Rust |
| --- | --- | --- |
| Cloudflare challenge (HTTP 403) on check | online, fuid name | `Captcha` restriction (exit 82) |
| Maintenance page with HTTP 500 on check | online, fuid name | `Unavailable(1800)` |
| Premium-only file (login redirect or message) on check | online with name | online with name **and** `Premium` restriction |
| Explicit port in URL | matched | rejected |
| Subfolders | emitted as links, crawled later, no depth limit | crawled in place, child-only, bounded, nested packages |

The first Java run exposed that a single-quoted `paging` href makes Java's `/users/` folder regex produce a null path (NPE); the fixture uses double quotes as served by the sites.

## Application integration

[CLI e2e](../crates/jd-cli/tests/xfs.rs) on a loopback server (`JD_XFS_LOOPBACK_PORT`, shared [loopback test server](../crates/jd-cli/tests/support/loopback.rs) now also used by the CyberFile e2e): paste with aliases, dead domains and embeds deduplicated to one row per file; a lookalike KatFile folder on an unsupported domain stays a direct row; `grab --expand` builds nested packages (`Synth Pack/Sub Pack`), keeps good rows beside a failed subfolder and a typed `account` row for a guest-blocked folder, and is idempotent on retry; `check` reports name and size without writing content and returns typed restriction codes; `add-link` rejects premium and gone files; `start` is interrupted mid-transfer and resumes from an offset; KatFile never uses more than one connection; the HLS-only video fails clearly while the others complete; `history --provider uploadrar|lulustream` filters.

Contract kits ([jd-download](../crates/jd-download/tests/provider_contract.rs), [jd-cli](../crates/jd-cli/tests/provider_contract.rs)) cover dispatch, valid/invalid patterns, aliases across inbox/identity/waits/history/limits and diagnostics. Providers without a Java folder crawler (UploadRAR, LuluStream) must now declare no containers and reject container routing; providers with `Feature::Folders` still need container cases.

Desktop: typed file-host messages for exit codes 72–84, history provider chips, and the hard-cap note. Rows, routes, restrictions and folders come from the CLI JSON, so the LinkGrabber table and layout are unchanged.

## Live bounded smoke

One probe per input index, never repeated, sanitized structure only (no identifiers kept):

| Input | Result |
| --- | --- |
| 1 UploadRAR file | HTTP 200, old XFS template: `op=download1`, `method_free`, `fname`, generic size units, "Direct Download Link" text; no CAPTCHA, password or XFS5 markers |
| 2 KatFile file | HTTP 403 — stopped, no retry; **no live evidence** |
| 3 KatFile folder | HTTP 403 — stopped, no retry; **no live evidence** |
| 4 LuluStream video | HTTP 200, `h1.h5` title, packed player script, `/e/` embed, no variants, `m3u8` or forms on the landing page |

## Shared versus provider code

| Part | Lines (non-test, after rustfmt) |
| --- | --- |
| Shared XFS core (`xfs.rs`, `page.rs`, `file.rs`, `crawl.rs`) | 2180, of which 56 are provider `Flavor` arms |
| Shared host session (`hostweb`), also used by CyberFile | 386 (CyberFile net/page −388 net) |
| UploadRAR adapter | site 16 + domains 1 + arms 15 + spec ~8 |
| KatFile adapter | site 25 + domains 10 + arms 21 + spec ~14 |
| LuluStream adapter | site 22 + domains 14 + arms 20 + spec ~8 |

A further plain XFS host costs one `Site`, one `Flavor` (only if it overrides behaviour), one `Spec`, one `Case` and a `ProviderKind` variant: about 40–60 lines plus fixtures.

## Dood extension point (design only)

`DoodstreamCom` extends `XFileSharingProBasic` but overrides 25 methods, including `doFree`, `requestFileInformationWebsite`, `getDllinkViaOfficialVideoDownload`, `isOffline` and `getFUIDFromURL`. It replaces both the linkcheck and the download flow and keeps only host, alias, link-ID and policy plumbing. Adding a hook now would be speculative, so no code was added. When Dood is ported:

1. Add `Flavor::Dood` and a `Site` (domains, dead domains, policy), plus a `Spec` and `Case`. Recognition, aliases, link IDs, limits, errors and the session come for free.
2. Add `Content::DoodVideo` and dispatch on it in exactly two places: `file::check_with` (replace `scan_info`) and `file::resolve` (next to `official_flow`/`file_flow`), with a `dood.rs` module for the pass token flow.
3. Keep the Dood folder crawler (`DoodstreamComFolder`) separate from `xfs::crawl`, as Java does.

My3Cloud was not implemented.

## Limits and follow-up

- No live KatFile evidence (HTTP 403 on both probes); KatFile support levels above L4 rest on Java replay only.
- XFS5 (`xfs-boot` JSON API) pages are recognised and fail as unsupported; no XFS5 host is in scope.
- Folder passwords are not supported (Java has none for these hosts); file passwords are surfaced as a restriction.
- Short `/d/` links resolve to the long ID only from the page URL or `F1` form, as Java.
