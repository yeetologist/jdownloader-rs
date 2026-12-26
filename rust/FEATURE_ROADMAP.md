# JDownloader Rust feature roadmap

Track usable workflows here. [Formal migration](PROGRESS.md) measures Java package and export coverage, not application readiness. See [port map](PORT_MAP.md), [handoff](HANDOFF.md) and [Java-first audit](evidence/java-first-audit.md) for evidence and limitations. Do not convert feature counts into a percentage.

Status: **Planned** = approved, not started; **In progress** = active implementation; **Partial** = some workflows work; **Implemented** = native tests pass; **Java verified** = specified behavior matched Java; **End-to-end verified** = named application workflow passed; **Deferred** = intentionally later; **Blocked** = name the dependency. Record tested paths, commit and evidence when advancing a row. A branch milestone does not imply integration.

## Desktop responsiveness — permanent acceptance criteria

**Partial** (`feature/desktop-performance`, [baseline, harness and misses](evidence/desktop-performance.md)). For every desktop release and change to tables, rendering or refresh, compare matched private-session input-to-visible distributions with the previous build. Include debug and optimized, cold and warm, idle and updating queues at 0/10/67/100/1,000/10,000 items. Keep real CLI coverage and review regressions, not just medians. Report sample counts, p50/p95/p99, startup, CPU, peak RSS, idle redraws, frame intervals and GPU memory where available. Recheck correctness after scrolling, resizing, filtering, grouping, selecting and refreshing during transfers.

Optimized p95 targets: tabs, expand/collapse and context menus ≤33 ms; selection, typing and checkboxes ≤16 ms; visible operation feedback ≤50 ms. Sustain smooth ≥60 FPS scrolling, idle <1% of a core with near-zero unnecessary redraws. Investigate reproducible same-host regressions and record misses; do not gate CI on machine milliseconds. Gate on deterministic visible-window bounds, native geometry and workflow results. Preserve the software fallback, safety, controls and density.

## Current work

| Workflow | Status | Owner branch and acceptance criteria |
| --- | --- | --- |
| Reusable provider integration | End-to-end verified | `families/integration-2jAsnFPf`: [public subset, synthetic recovery and gaps](evidence/provider-integration.md). Local staging only; L6 is landing evidence, not live downloads. |
| Daily Driver staging integration | End-to-end verified | `daily/finalization-YwAFAtfb` ([evidence](evidence/daily-integration.md)): four approved fixes landed, all 67/10k desktop probes re-measured (virtualization intact, +7 MiB RSS explained/non-leaking), Rust 1.99.1 + 1.100.1, Nix offline package check, 42/42 `daily-e2e.py` (debug + 3× release), 24 port gates, and Wayland bundle preview verified. CyberFile left separate (unfinished). Not promoted. |
| Native direct HTTP, GoFile and Bunkr | Partial | `rust-migration`: preserve working transfers, fix [publication and provider gaps](evidence/java-first-audit.md). |
| Native Pixeldrain (incl. `pixeldrain.eu.cc`) and Filester | Java verified | `feature/pixeldrain-filester`: public files, lists/albums (`Grab selected` vs `Grab all`), filesystem/nested folders, SHA-256 verification, bounded live smoke; see [evidence](evidence/pixeldrain-filester.md). |
| Native CyberFile (YetiShare) files and collections | Java verified | `feature/cyberfile-yetishare`: public files, shared collections, folder hashes, legacy folders, session-only passwords, nested packages, resume and renewal, bounded live metadata smoke; see [evidence](evidence/cyberfile.md). |
| Native XFileSharing core: UploadRAR, KatFile files and folders, LuluStream video | Java verified | `families/xfs-2jAsnFPf`: shared XFS core and host session, public forms and waits, typed restrictions, bounded folder crawl, official video variants, resume and renewal, CLI and desktop wiring; live smoke for UploadRAR and LuluStream only (KatFile 403); see [evidence](evidence/xfs.md). |
| Native Wave 2 Video: KVS Demo, StreamCash, My3Cloud | Java verified | `families/video-2jAsnFPf`: KVS Demo (`decryptHash`, singular `/video/`, variants, resume), StreamCash (HLS via FFmpeg), My3Cloud (XFS Dood specialization); bounded live smoke for all three; see [evidence](evidence/video.md). |
| Provider foundation (shared registry and contract kit) | Implemented | `families/foundation-2jAsnFPf` ([evidence](evidence/provider-foundation.md)): one registry for existing native providers, typed routes/IDs/restrictions, alias dedupe and failed-folder rows fixed; contract kits gate new adapters. No new provider enabled. |
| Java-first remediation | In progress | `rust-migration`: essential and high-value items fixed or measured through `75f086d4`; T1/T2 performance defaults and B3/T6/G6/B4 remainders await decisions. See [status](evidence/java-first-audit.md#remediation-status). |
| Media | In progress | Integrated on `integration/unified`. `feature/media-yt-dlp-ffmpeg`: `567d0565` CLI checkpoint. Desktop preview → format selection → persistent download → merge → verify → publish → history. Exercise interrupted processing. |
| Smart collection | Partial | `daily/collection-59X4kHZJ`: duplicate identity tiers (trusted SHA-256, provider file ID, URL) across inbox, queue and history; name/size hints only; `collection state` read API; 10,000 entries/50 rules measured. Earlier: rules applied by the CLI, clipboard polling, synthetic tests only. Manual paste and offline collection stay available. |
| Packagizer and LinkGrabber | Partial | `daily/collection-59X4kHZJ`: by-URL and by-file passes in the CLI/desktop check path, ordered schema-2 rules (AND/OR, accept exceptions, captures, extraction, explicit auto-confirm), validated import/export with rollback, explanations, desktop Ordered rules tab (JSON plus enable/order, no condition form builder). [Evidence](evidence/collection-pipeline.md). Earlier: `feature/daily-collection` engine, editor and filtered area. |
| Live queue and controls | Partial | Integrated on `integration/unified`: activation honours live order, priority, stop marks and daemon controls. `feature/daily-queue`: live editing and ordering, priority, global pause, graceful stop, force start, stop marks, retry vs reset. Reuse the existing daemon; coordinate with audit Q1–Q5. |
| Unified desktop | Partial | Integrated on `integration/unified`: toolbar, tables, properties, shortcuts, filtered links, clipboard, automation rules and legacy import in one desktop over the shared CLI; no mirror, schedule or Folder Watch UI. Coordinator integrates shared CLI, toolbar, tables, properties, shortcuts, context menus, live bandwidth and concurrency controls after branch checks. |
| Engine waits, retries and daemon session | Implemented | `daily/engine-59X4kHZJ`: persistent host/file waits from Java tables, daemon wake and `--auto` restart, store locking fix; synthetic loopback only. Existing-file policy (Ask/Skip/auto-rename/verified reuse/confirmed replace) and forced-start allowance implemented with desktop controls; WAL compaction bounds store latency. See [evidence](evidence/daily-engine.md). |
| Hierarchical packages | Implemented | `daily/packages-59X4kHZJ`: consistent Downloads/LinkGrabber package tree, persisted expand/collapse, aggregate speed/progress/ETA, inline rename, drag/drop, merge/split, bulk destination preview, pending-only default, explicit safe partial migration, confirmed cancel/delete; preserves windowed rendering; see [evidence](evidence/daily-packages.md). |
| Mirror selection | End-to-end verified | `daily/automation-59X4kHZJ` ([evidence](evidence/daily-automation.md)): CLI, daemon, and dedicated desktop Mirrors screen (`Tab::Mirrors`) with logical grouping, proof badges, priority/manual selection, current source display, and outage fallback without unverified partial reuse or name-only equality. |

### Daily Driver acceptance

Use synthetic clipboard events, isolated application data, generated media and local servers. No personal clipboard or Java state. Compare Java decisions before implementation. Verify that the user can:

1. Collect mixed links, suppress duplicates, inspect matches, restore filtered items and edit package destinations without triggering unwanted downloads.
2. Promote selected entries while other jobs run, reorder, reprioritize, pause, adjust limits, set a stop mark and add more work without restarting the queue.
3. Restart, recover pending work and settings, verify files and review history through the desktop without a terminal.

Measure 100 pasted links, 1,000 imported links, 10,000 displayed entries, 50 active rules, repeated clipboard events, live edits and restart. Report baselines and regressions, not invented targets. Keep shared entry-point integration with the coordinator. No automatic merges.

## Approved follow-up work

| Milestone | Status | Boundary |
| --- | --- | --- |
| Browser companion | Implemented | Integrated on `integration/unified` (`feature/browser-bridge`): media intent queues through the media pipeline; offline Node and framed host tests only, no browser registration or live session. Brave/Chromium then Firefox; shared extension, Native Messaging, user-initiated collection, popup and optional handoff only after acknowledged acceptance. No credential collection. |
| Archive extraction queue | Implemented | `daily/archives-59X4kHZJ`: persistent queue beside transfers, default one job, waits for every part, cancel/retry/progress, restart recovery without clobbering, scoped session passwords, opt-in trash/delete after verified extraction, desktop Extraction tab. RAR blocked on a licensing decision; saved passwords need an approved OS secret store. See [evidence](evidence/extraction-queue.md). |
| Click’n’Load | Deferred | Optional validated local submission after the browser bridge; no arbitrary script execution. |
| Timed scheduler and Folder Watch | End-to-end verified | `daily/automation-59X4kHZJ` ([evidence](evidence/daily-automation.md)): dedicated desktop Automation tab (`Tab::Automation`) exposing next execution, timezone/missed runs, Insights speed-profile contract, manual scan, per-root destination, self-loop guard, LinkGrabber default staging with v1→v2 DirectQueue preservation, and safe history. |
| Event automation | Implemented | Integrated on `integration/unified` (`feature/event-actions`): runs after each batch; pause uses the live queue; desktop rule editor; power and conversion actions inert. Typed triggers, conditions and approved actions. Loop prevention; power actions require explicit consent, successful completion and a cancellable countdown. |
| Self-hosted web management | Deferred | Local-only first; require a separate security review, authentication, permissions and encryption before remote exposure. Do not expose the diagnostic listener. |
| Java data import | Implemented | Integrated on `integration/unified` (`feature/legacy-import`): imported rules drive live collection until rolled back; desktop wizard. Preview copies of lists, packages, preferences and compatible rules; validate, deduplicate and support rollback. No credentials or unverified partial reuse. |
| Cross-platform release | Partial | Integrated on `integration/unified` (`feature/release-platforms`): Linux x86_64 standard and media bundles reproducible and smoke-tested locally; other targets unverified. Verify Linux, Windows and macOS bundles, sustained resource use and recovery on actual target runners. |

Defer unrelated host plugins, obsolete Java behavior, unrestricted scripting, CAPTCHA integrations, reconnect automation, premium accounts and proxy rotation. Prefer existing native providers and approved media tools.

Wave 2 insights (`daily/insights-59X4kHZJ`): enriched persistent history, troubleshooting/diagnostics, disk overview and named speed/host profiles with automation interface ([evidence](evidence/daily-insights.md)).

Wave 1 shared API (`families/api-2jAsnFPf`): reusable `K2SApi` (Keep2Share) and `TurbobitCore` (Turbobit) public families wired through the provider registry ([evidence](evidence/api-families.md)).
