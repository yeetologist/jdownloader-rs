# Reusable providers: reviewed local integration

`families/integration-2jAsnFPf`, not promoted. Starting [foundation](provider-foundation.md) `faf84fc7`; reviewed [video](video.md) `38055cd3` **including** [XFS](xfs.md) `0681b49d`, [cloud](cloud-providers.md) `69646684`, [API](api-families.md) `cec74b25` and [RapidGator](rapidgator.md) `676014eb` against their common base and verification reports. One staging merge, no duplicate XFS parent. The linked pages describe their own tips. This page supersedes them where they disagree. No new dependencies, performance defaults or changes to Java or recorded expectations during integration.

## Acceptance and reference

Before integration I traced `svn_trunk/src/jd/controlling/linkcrawler/LinkCrawler.distribute` (crawler → host → generic), `jd/plugins/PluginForHost` (default one free job, no resume, assigned ID or URL), `LinkCollector` (ID duplicate map; `linkCheckDone` file filter before variants and Packagizer), the plugin overrides in the linked tables and the [single Add links workflow](linkgrabber-parity.md). In particular `StreamcashTo` looks for static HLS and defers processing for five minutes; `DoodstreamCom` is a template reference, **not** a Java domain match for My3Cloud. JD plugin sources: GPLv3 family per headers or tree license; AppWork utilities such as `svn_utils` SizeFormatter have separate AppWork terms, used as references, not shipped. No Java classes, external tools or extra assets vendored into the application.

Replay separately from native tests, from repository root: `bash rust/tools/javafirst.sh` and the `javafirst-{providers,cloud,api,rapidgator}.sh` scripts. 521 recorded rows reproduced: 73 original, 358 providers (196 existing + 120 XFS + 42 video), 24 cloud, **45** API, 21 RapidGator. Also `daily-collection-java`, `daily-queue-java`, `event-actions-java`, `mirrors-java` scripts. These compare original behavior on synthetic cases. Matching Rust assertions and intentional differences are in the linked pages and adapter tests. They are not 521 claims of full Rust equivalence, Swing tests or native port gates. `bash rust/tools/verify.sh` checks the separate form/range replays and supported ports.

## Application path and integration defects

- 16 native specs. `jd-download/src/providers.rs` and `jd-cli/src/unified.rs` keep native priority, stable file keys, scoped hosts and shared alias scheduling. Unknown hosts retain Direct/media behavior; malformed pages on these providers are not trusted files. `/e/` alone authorizes nothing. `provider_contract` tests exercise invalid patterns, synthetic clipboard, Folder Watch, history identities, diagnostics and limits; `jd-browser-host/tests/host_bridge.rs` uses actual framed ingress, not an installed browser.
- The tips did not all check single files on Add. `jd-cli/src/queued.rs::expand_online` and `queued/providers.rs` now enrich rows, keep errors beside good files, use file filters and preserve folder context across explicit checks. Read the batch failures and row restrictions, not just process exit status. Plain `grab -` remains offline. Estimates show `~` in `desktop/src/inbox` rows, aggregates and details; they don't drive exact size rules. No second editor or change to table geometry. RapidGator exit numbers overlapped XFS; RapidGator now uses 85–93 (CAPTCHA 89, rate limit 91). The desktop recognizes the new codes.
- Page two failing could discard earlier rows, or leave no retry target. Cloud and API crawls retain earlier pages and emit failed containers. KatFile truncation is visible. Stable keys keep retries from removing their own error row. Depth/folder/page/file bounds: KatFile 8/64/100/5,000; cloud 10/256/200/10,000; API 16/256/200/20,000. No unbounded subfolder walk.
- `jd-cli/src/transfer.rs::ProviderFailure` retains typed probe/range failures through generic I/O. In a synthetic K2S media 429, a 90,000 s Retry-After used to become a ~14 s job retry. Now the host wait survives early resume and another start without re-request. XFS respects countdowns even where Java permits skipping; no synthesized device/adblock signals. The concurrent XFS interruption test now waits for a ranged body, not a faster non-resumable response; the unsupported row enters at restart so it cannot fail before the kill. Exact content, offsets and failed restart assertions remain.
- Provider checks apply to full and segmented transfers and one-shot downloads where supported. Tests include renewal, wrong MD5, HTML with attachment headers, challenge alongside a player, and quality change. Promotion pins the listed native quality for LuluStream, KVS and StreamCash when available. A different resolution at start is not substituted. This is **not** a manual native quality/subtitle chooser. Existing yt-dlp choices remain separate within the same table.
- `jd-download/src/streamcash.rs::Resolved::stage` validates scoped, same-host playlist children and at most 10,000 TS segments. `jd-media/src/ffmpeg.rs::remux_transport_stream` receives staged local MPEG-TS only (`file` protocol), not remote playlist instructions. Only queued, finite, clear TS HLS is supported. No live playlists, encrypted sources, alternate tracks, arbitrary child redirects or JS. Restart rebuilds this output; it is not byte resume.

## Combined offline proof

Run `python3 -B rust/tools/provider-integration.py CLI DESKTOP` with the paired absolute binaries, FFmpeg/FFprobe, Xvfb and niri on PATH. It uses the [existing harness](../tools/desktop-perf.py) to create isolated sessions, XTest keyboard entry instead of clipboard access, ephemeral state and loopback providers. Debug and release:

1. One 12-input editor submission with Ctrl+Enter → 16 distinct native rows across 11 providers (including nested KatFile), 14 online, one premium and one CAPTCHA; no queue action. Checked variants, alias re-add, size filter, explicit check and priority. Searched, selected and queued just the RapidGator row through the actual desktop. A separate blocked KatFile crawl was cancelled from the desktop; previously saved offline row remained and queue stayed empty.
2. CLI pause, diagnostics, resume, bandwidth edit while running, daemon kill and auto restart → verified offset, bytes and history. Five-folder page failure/bound probe → five retained files and five typed container rows; KatFile stopped at nine requests on the synthetic chain.
3. Process interruption with no premature output, exact 8 MiB output after restart on ten providers (nine positive checkpoint offsets after probe, KatFile from zero). StreamCash interruption restarted from zero; FFprobe verified 25 generated frames at 1920×1080. No real media or live transfers. `daily-e2e.py` and existing GoFile, Bunkr, Pixeldrain, Filester, CyberFile, Direct and media suites remain separate regression checks.

## Support and marginal cost

All rows have L0 native recognition, L1 synthetic metadata/restrictions and L5 application coverage as above. L2–L4 below are public anonymous **synthetic** paths. L6 is inherited bounded landing evidence only, never a live resolver or transfer. L7 identifies Java cases, not overall parity. LOC = formatted production module lines including whitespace, excluding dedicated tests/fixtures. Numbers exclude common dispatch, tests and docs. XFS sites count declarations plus domains; flavor-specific branches remain in the family, so the declaration cost is a lower bound.

| Adapter | L2 | L3 and overrides | L4 restart | L6 | L7 reference | Adapter LOC / modules; unit tests |
|---|---|---|---|---|---|---|
| UploadRAR | N/A | public forms, name fallback | Range | form | UploadrarCom | 16 / sites; XFS suite |
| KatFile | user tree | public forms, tenths timer, 1 job | zero | file and folder 403 | KatfileCom, GenericXFileShareProFolder | 34 / sites + 253 crawl; XFS suite |
| LuluStream | N/A | official best variant only | Range | landing only | LulustreamCom | 35 / sites; XFS suite |
| Google Drive | nested | public quick check, confirm, up to 6 chunks | Range | file HTML | GoogleDrive + crawler, 12 | 1,830 / 2; 5 |
| MediaFire | nested, multi-ID | public API/button, up to 15 chunks | Range | file HTML | MediafireCom + folder, 12 | 1,386 / 2; 4 |
| Keep2Share | nested | free API, 50/page, 1 job/chunk | Range | SPA shell only | K2sCases, 27 | 1,078 / 2; 6 |
| Turbobit | nested | free V2, 100/page, 1 job/chunk | Range | SPA shell only | TurbobitCases, 18 | 1,142 / 2; 4 |
| RapidGator | unsupported | hotlink or free timer, 1 job/chunk | hotlink Range | timer HTML | RapidGatorNet, 21 | 1,208 / 4; 8 |
| KVS Demo | N/A | best progressive, trailer override, 2 chunks | Range | player | KvsDemoCom + base | 842 / 1; 3 |
| StreamCash | N/A | static TS HLS only | zero | no static source | StreamcashTo | 462 / 1; 3 |
| My3Cloud | N/A | scoped Dood template only, 2 chunks/10 jobs | Range | challenge | DoodstreamCom template only | 16 / sites + 182 Dood; XFS suite |

`hostweb` (484 lines, 2 modules) shares real session/parsing code across CyberFile, XFS, KVS and StreamCash; RapidGator uses text helpers, not that session. XFS totals 2,597 lines in 6 modules including the declarations, KatFile crawler and Dood above. The remaining 2,061 include shared forms, resolution, routing **and** flavor branches. Dood reuses policy, session and transfer, not the normal free form flow. API families share `providers/api_tree` (116 lines of traversal, limits, dedup and partial failure handling) and `api_response` (38 lines of response/wait handling); their request protocols differ. Cloud and RapidGator share registry, metadata, queue, integrity and engine infrastructure, **not** a generic extractor. XFS has 15 unit tests including Dood. Dedicated CLI tests: XFS 1, video 3, cloud 4, API 2, RapidGator 5, in addition to contracts and the combined script. No claim that a new site costs only a spec.

Probe accounting from approved reports: 4 XFS + 2 cloud + 2 API + 1 RapidGator + 3 video = 12 reservations × 2.5 MB = 30 MB, at most 12 MB metadata payload, not a measured wire total. Foundation and integration zero. No retry or new access. Unverified: authenticated, private, password or premium transfers, challenge solving, dynamic players and live folder/transfer behavior. Leave outside the public subset; review scope before further work.

## Responsiveness and verification

Linux x86_64, Rust 1.99.1, private 1440×1080 Xvfb + niri, tiny-skia. `tools/desktop-perf.py` compares foundation → staged desktop on identical synthetic lists. Active here means updating status fixture, not live bandwidth. Debug and release 0/10/67/100/1k/10k idle and updating (no active job at zero). One cold launch per case; warm-up excluded. Initial three-sample sweep (six for release 10k) had long tails including 55 ms active 10k expansion. Repeated 10k in base/staging idle, staging/base active order; 20 optimized samples per repeated action. No defaults changed.

| 10k optimized, ms | idle base → staging p95 | updating base → staging p95 |
|---|---:|---:|
| Cold launch (single) | 88.71 → 91.62 | 90.25 → 94.76 |
| LinkGrabber tab | 23.22 → 24.76 | 23.89 → 25.55 |
| Context menu | 27.28 → 25.85 | 27.60 → 29.20 |
| Select row | 21.89 → 20.76 | 23.23 → 25.87 |
| Collapse / expand | 30.23 / 29.71 → 30.45 / 29.90 | 32.26 / 31.43 → 30.46 / 31.30 |
| Type | 14.90 → 15.29 | 21.20 → 17.94 |
| Scroll interval (120/120 transitions each) | 19.31 → 19.37 | 19.67 → 20.00 |
| Rest / work % of one core | 0 / 11.92 → 0 / 11.96 | 0.5 / 13.72 → 0.5 / 13.70 |
| Peak KiB during work | 46,388 → 45,316 | 46,384 → 46,132 |

Active frame p50/p95/p99 = 16.83/19.67/24.77 → 16.59/20.00/27.84. Not a guarantee of 60 FPS. Idle surface commits over five seconds: 0 on both. Active scroll → resize to 1090×826 → restore → select succeeded on both; restored sampled rows matched pixel for pixel. The 16 ms selection and updating typing targets remain missed. Active smaller-queue menu tails persisted on repeat (20 samples, 10 rows p95 25.47 → 74.57, 1k 30.59 → 43.17); both builds also have slow individual dismiss/open samples. A debug 10k repeat (8 samples) did not reproduce the initial idle collapse median jump (80.54 → 119.10; repeat 78.17 → 79.20), but active debug had only 116 transitions on both and staging typing p95 81.41 vs 44.40. Real paired CLI 67 → 68 jobs verified: queue feedback 14.16 → 15.18, menu p95 32.70 → 34.02, unfold 39.51 → 34.63 ms. No GPU/VRAM measurement. Full distributions in the local verification report.

Custom **release CLI**, fresh state and 50 rules, three runs per build (medians in ms): paste 100 41.21 → 42.52, import 1k 59.24 → 63.63, repeat 100 36.64 → 37.80 (zero added), import remaining 8,900 in three batches 348.53 → 397.52. Verified 10,000 rows each: plain links 21.39 → 21.48, JSON 32.57 → 39.69, collection state 54.20 → 80.96. Route/identity-heavy paths regress more than plain listing; the expanded registry tests more patterns per URL. Profile repeated classification and updating menu redraws separately before optimizing. No attribution of all tail latency to the adapters.

Local gates: formatting, Clippy with warnings denied and workspace tests (1,096 passed plus 10k extraction separately); desktop 118 + 19 paired opt-ins; daily replay 42/42 on both profiles. Packaging covers Linux standard/media portable previews only; no Nix rebuild, other OS, live transfer or distribution claim. No new Java export or policy exception. Keep this staging result separate until reviewed.
