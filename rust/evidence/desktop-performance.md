# Desktop click latency — 2026-12-18

`feature/desktop-performance` versus `18df29a5`, not promoted. [All 44 matched runs](desktop-performance.csv) · [private Wayland harness](../tools/desktop-perf.py) · [acceptance criteria](../FEATURE_ROADMAP.md#desktop-responsiveness--permanent-acceptance-criteria).

## Reference and diagnosis

Read before implementing, under `svn_trunk/src/`:

- `jd/gui/swing/jdgui/MainTabbedPane.java` `stateChanged` hides/shows retained panels, fires `TAB_SWITCH` and revalidates. Under `org/jdownloader/gui/views/`, `downloads/DownloadsView` creates the panel eagerly, `linkgrabber/LinkGrabberView` at `GUI_COMPLETE` or `onShow`.
- `svn_utils/src/org/appwork/swing/exttable/ExtTable.java` routes mouse and context events. `views/components/packagetable/PackageControllerTable` supports multi-interval selection and avoids selecting on the expander. `onSingleClick` calls `PackageControllerTableModel.toggleFilePackageExpand` (current, Ctrl below, Ctrl+Shift above); the model maps selection and includes children only for open packages. `downloads/table/DownloadsTable` and `linkgrabber/LinkGrabberTable` supply distinct menus.
- Behavioral reference only, no copying from restricted AppWork code. No packaged Java application found locally; no Swing timings, UI replay or parity claim. Rust retains its existing Downloads folder/type grouping, 25-item page, shortcuts and context menu, LinkGrabber host groups, checkboxes and queue actions, not Java's modifier policies or new menus. The Packages editor lists labels, not clickable expanders (`folders.rs`).

`desktop/src/main.rs` `Message::Select` sets local state for these tabs. No disk, CLI, lock or network wait here. `cli.rs::refresh` loads full data after changes; `Tick` during a run spawns `status` at most once per second with a polling guard. `model.rs::snapshot` merges jobs, not links. The same stalls occur at rest. Sorting, page construction (`table.rs`), aggregate metrics and progress still have work proportional to queue length, but only the existing page of Downloads widgets is built. No evidence to justify IPC, new polling or a queue rewrite.

Separate temporary builds timed iced 0.14 `iced_winit` interaction, program update/view, `UserInterface::build`, draw and present, and `iced_tiny_skia` compositor `renderer.draw` inside present. Example first Downloads → LinkGrabber at 67, **one observation each**, ms, not click latency. Present includes paint and buffer submission, **not** compositor delivery. Draw does not include every redraw event or deferred row materialization.

| Build | event | update | view | build/layout | draw | paint | present |
|---|---:|---:|---:|---:|---:|---:|---:|
| debug before | .468 | .007 | 3.003 | 47.214 | .198 | 989.241 | 989.840 |
| debug after | .606 | .005 | .708 | 11.812 | .096 | 29.790 | 29.961 |
| release before | .123 | .002 | .169 | 3.580 | .048 | 53.329 | 53.447 |
| release after | .095 | .002 | .068 | 1.027 | .045 | 4.662 | 4.730 |

A separate primitive probe counted **57** grouped damage regions on a switch and again on the next buffer. Software raster replays intersecting layers per region, including expensive large backgrounds. Subsequent input can queue behind the previous paint (e.g. 902 ms debug present on moving to the first link). `view.rs::panel` puts the original content over an empty underlay so iced creates a clipped layer for it. Different panel bounds invalidate panels together instead of comparing unrelated primitives. Pilot at 67: release median into Links ~55 ms baseline, ~30 with just inbox/media layers, ~37 with both tabs but unclipped, ~16 with both clipped. Only dev `tiny-skia` and `iced_tiny_skia` compile at opt-level 3; desktop logic remains debuggable. Extra dependency build cost, not a faster compiler.

`inbox.rs` formerly rebuilt every card, host list and duplicate/mirror index. `inbox/sift.rs::Catalog` is lazy, dropped with heights by `sync_links` at both successful link replacements (load and clipboard collection); search is normalized once per traversal. `inbox/rows.rs` keeps the native scrollable and exact offsets, binary searches the translated viewport plus one neighbor each side, and forwards native checkbox/button interactions using identity-checked trees. Width changes invalidate all measurements; status text, selection mode, group count and fold state key heights. Initial full native measurement still cost 218 ms release / 3281 ms debug at 10k in a pilot. Short plain ASCII labels now share a measured card when a conservative widest-glyph bound including the maximum ID fits with basic shaping. Other cards use actual native layout, not estimates. Cold long/duplicate-heavy lists, many unique hosts and repeated resizes can still be expensive. Filtering, grouping and offset construction are not constant-time. No new pages or row truncation.

## Method and results

Ryzen 9 8945H, NixOS 26.11, rustc 1.99.1, locked iced tiny-skia, nested niri 26.04 with animations off in a new authenticated 1440×1080 Xvfb per case, software compositor (three llvmpipe threads requested). No user display, clipboard or state. XTEST button press/release or key injection through first changed pixels in a target region on the **private compositor output**, polled about every ms. Startup is spawn to first header, not loaded data. Pointer moves settle 75 ms; 35 ms after feedback. Region changes are proxies, not physical scanout, semantic completion or guaranteed attribution under queued redraws or concurrent updates. Machines, fonts, paths, scale and background load matter. Some builds/checks overlapped sampling. Results are not controlled hardware isolation.

CSV: one process per row. Equal numbers of jobs and links, 25 links per host, CLI protocol fixture with `start` and one changing `Running` job during active tests. Active zero is undefined. Rest is two seconds before clicks, work includes input spacing and scroll, CPU is desktop process ticks as % of one core, peak RSS from VmHWM (not child processes or compositor). One warmup per repeated action excluded, first Links reported separately. Nearest rank **p50/p95/p99 ms**, debug 2 and release 6 repeated samples per action; for small n both tails are maxima. Empty cells are inapplicable. Frame column uses its own count. Idle across 11 fresh starts per profile (mixed sizes and subsequent activity), startup p50/p95/p99 debug 200/231/231 → 158/188/188 ms, release 98/116/116 → 94/104/104. Non-running rest measured 0% throughout, and separate 6 s settled probes at 67 recorded zero draw/present calls in all four builds. Active release rest measured 0.5% after, not idle.

Higher-count matched repeats, same mechanism, each cell before → after. `focus` is a Downloads row click; `link` toggles a LinkGrabber checkbox via its label. `type` inserts f in search (all names still match); the marker is the toolbar change. `collapse/expand` are LinkGrabber package buttons.

| Case | Links | Downloads | focus | link | collapse | expand | menu | type |
|---|---|---|---|---|---|---|---|---|
| 67 debug idle n=6 | 1153.9/1163.2/1163.2 → 37.0/38.7/38.7 | 1141.8/1152.1/1152.1 → 40.9/42.5/42.5 | 21.5/54.2/54.2 → 15.6/18.9/18.9 | 58.9/62.1/62.1 → 30.3/32.7/32.7 | 3.4/6.7/6.7 → 18.8/19.4/19.4 | 13.9/15.4/15.4 → 18.8/20.1/20.1 | 153.0/153.5/153.5 → 45.1/46.1/46.1 | 18.9/21.9/21.9 → 11.8/12.7/12.7 |
| 67 release active n=30 | 57.4/59.5/63.7 → 17.2/20.4/22.9 | 36.2/42.7/42.9 → 18.6/24.6/26.5 | 14.1/24.9/25.2 → 14.9/27.8/40.1 | 21.0/45.4/49.7 → 18.8/21.6/32.2 | 14.9/15.9/16.0 → 14.3/16.7/17.1 | 15.5/16.9/19.6 → 14.1/16.0/16.7 | 21.8/23.1/30.0 → 23.6/26.4/28.6 | 9.8/25.6/40.8 → 9.1/10.2/12.7 |
| 10000 release active n=30 | 274.5/282.8/283.6 → 18.7/23.3/26.0 | 75.9/107.9/114.4 → 18.6/20.7/23.5 | 15.1/26.2/37.8 → 14.5/27.1/45.6 | 99.6/103.5/158.7 → 18.4/21.6/27.7 | 248.5/264.9/289.6 → 15.2/17.3/17.7 | 246.7/258.9/290.5 → 15.3/16.1/16.2 | 23.9/27.6/42.0 → 23.7/26.7/42.4 | 93.3/158.6/176.4 → 9.8/10.7/11.3 |

**Real CLI** (not the protocol fixture): fresh 67/67 local queue and links, folder grouping in Downloads, release, n=20 after one warmup. `Queue` was timed once per run to visible button feedback and separately checked for a persisted 68th job with the right filename. No start in this mode.

| Action | Before | After |
|---|---:|---:|
| links | 55.0/59.6/60.5 | 16.6/17.6/18.3 |
| downloads | 35.5/36.8/36.9 | 17.4/18.5/18.9 |
| focus | 14.9/15.6/16.0 | 14.4/15.2/15.8 |
| check_job | 15.0/15.3/15.5 | 14.0/14.9/15.5 |
| uncheck_job | 15.0/15.7/15.9 | 14.4/15.5/16.8 |
| menu | 23.8/25.9/26.3 | 24.2/24.7/25.0 |
| fold | 14.3/17.0/17.0 | 14.3/15.4/15.9 |
| unfold | 28.2/29.9/31.0 | 29.0/30.2/30.7 |
| link | 20.0/20.9/35.4 | 18.1/19.4/19.6 |
| uncheck | 19.1/21.9/24.2 | 16.9/18.4/18.7 |

- Real CLI Queue feedback 23.17 → 15.53 ms (one each); work 21.11 → 9.71% core. Separate real CLI + ephemeral loopback server, one slow job and 67 inbox links: start, six round trips, select/deselect, queue during transfer, confirm running, wait for two completions, byte-compare both synthetic 1 MiB files. Both builds passed. First trip excluded, five remaining p95 into Links 75.23 → 17.57 ms, return 31.72 → 18.45 ms. No remote services. These short checks do not establish a general operation p95. No real disk queue at 10k.
- 10k idle release first Links 356 → 26 ms, desktop peak 223.1 → 37.9 MiB and work 68.94 → 11.33% core. Active 30-repeat peak 223.5 → 38.3 MiB, work 73.22 → 10.70%. 120 wheel events at 60 Hz, reversing every six, sampling for 2.3 s: 83 → 120 changed-region observations; intervals 19.9/53.3/131.9 → 16.7/22.8/24.1 ms (includes initial feedback). At 67 debug idle repeat 8 → 120, 266/287/287 → 16.6/22.3/34.8 ms. This is not a presentation counter: coalescing, repeated buffers and hitting the ends (especially 10 rows) affect it. Smooth minimum 60 FPS **not** established.
- **Misses/regressions:** warm release tabs and menus within 33 ms here; group buttons generally within 33, but another 20-sample CLI run during compilation saw folder unfold p95 36.0. At 67 active, focus, menu and collapse p95 increased (24.9 → 27.8, 23.1 → 26.4, 15.9 → 16.7). Smaller debug collapse/expand was sometimes worse, including the repeat above; unusually fast baseline values after a slow group repaint may also reflect pending frames. Link check/uncheck misses 16 ms, job focus/check tails sometimes miss too. Search generally met 16, not every run (100 active 16.1). Startup varied, e.g. 67 active repeat 92 → 97 ms. Debug is much better but still slower than release. Investigate timing around progress updates and remaining damage in selection panels before changing refresh or rendering architecture.
- Layout tests compare every offset and total size to native column layout through wrapping, width, selection, duplicate, status and snapshot changes. Private UI checks: arrow/Space selected job 5, link 1 stayed checked after scrolling to and selecting 128 and returning, search cleared selection as before. Twelve frame comparisons through tabs, checks, collapse and scroll showed the same controls and geometry but not bit identity (up to 12,512 changed channel bytes of 6,220,800). After full resize at 900×634, 1024×740, 1280×800 and 1440×1080 the selected views matched pixel for pixel. Very short windows can already lose inbox space to media on **both** builds. No accessibility technology or cross-platform replay.

## Reproduce

Use trusted matching binaries. From repo root, cached Linux tools only, `niri`, `Xvfb`, `prlimit`, Python 3, libX11, libXtst and Wayland/xkbcommon available. Avoid an existing output file. The harness runs only against its private display and fresh state, caps the desktop at 6 GiB address space and 180 CPU seconds, and shuts down the session. Fixed coordinates require the same font metrics, scale and geometry; verify target regions on changes. Repeat against saved unmodified baseline binaries. For the full matrix omit `--sizes`; repeat with `--active` for nonempty sizes, use `--samples 2` for debug and 6 for release. Use `--samples 30 --sizes 67 10000 --active` for tails. The CLI mode below instead uses offline collection and the actual queue, then quits. JSONL keeps warmups and resource data; stdout summarizes nearest ranks. Raw local runs outside git: `../logs/base2-*`, `final-debug*`, `locked-release*`, `dev-*`, `tail-*`, `realclick-base2`, `locked-cli`, `phases-*`, `live-wayland`.

```sh
export CARGO_NET_OFFLINE=true CARGO_TARGET_DIR="$(realpath ../target)" CARGO_BUILD_JOBS=6
(cd rust && cargo build --release --locked -p jd-cli)
(cd rust/desktop && cargo build --locked && cargo build --release --locked)
```

Tested NixOS private Wayland release preview on this host (`../tmp` and `../logs` already exist; substitute equivalent cached store paths elsewhere):

```sh
set -e
export PATH=/nix/store/bkvwkiz210ad06knwbfmpfhvsv6s7hi3-xvfb-21.1.24/bin:$PATH
export LD_LIBRARY_PATH=/nix/store/md555jfqdvwxhzm93mv3yl1ki6a2yd3g-wayland-1.26.0/lib:/nix/store/2crlnsk5l7xhmig18drssz3n1hfvk3x5-libxkbcommon-1.13.2/lib:/nix/store/i38ws0wpymdl286mmc30fm0nrbqnri65-libx11-1.8.14/lib:/nix/store/2nxx4nyf7i5a9gbcq7wm6qy9bhx5c6by-libxtst-1.2.6/lib:/nix/store/xdhsgrs36hixqm9zljc5wpc6vyg9niaf-ffenv/lib
export TMPDIR=$(realpath ../tmp)
python3 rust/tools/desktop-perf.py ../target/release/jd-desktop "../logs/preview-$$.jsonl" --cli ../target/release/jd-cli --sizes 67 --samples 20
```

Final locked release SHA-256 prefixes: desktop `b5f39e8d4cc7`, CLI `9f973018a1bb`; baseline release `ca8914cb2c70`, baseline debug `5e5f22924616`, final debug `e0d8e9cfb46d`. Rebuilt after adding tests and reran the release matrix, not the patched probe binaries. The exact preview above gave 18.34/19.18 ms p95 tabs, folder expand 30.55, link check 19.56, job focus 16.30; 68 jobs verified.

Offline `iced/wgpu` resolution failed: `no matching package named iced_wgpu found`. No GPU timings, VRAM, Wayland adapter, startup, fallback or packaging comparison; software compositing is not a GPU result. Nix wrapper already lists Vulkan and GL libraries but does not guarantee a functioning adapter. No Nix package build. Keep tiny-skia. Future isolated dual-backend trial needs cached locked dependencies, a real adapter, matching matrix and tested software-only launch before any default decision. No toolkit change warranted.

Root fmt, strict Clippy, 895 tests; separate desktop fmt, strict Clippy, 86 tests plus 10 opt-in with matching release CLI. `verify-ports.sh` passed all 12 (6,564 recorded cases; Java held-out not supported by the gate). `daily-queue-java.sh` and `daily-collection-java.sh` matched unchanged fixtures; custom comparisons only, not Swing or provider replay. No decisions on T1/T2.

LinkGrabber parity follow-up: the Java-density table, its layered drawing and the retargeted LinkGrabber probes are measured against `1ee235d0` in [LinkGrabber parity evidence](linkgrabber-parity.md#performance-10k-release-private-xvfbniri-tiny-skia). The harness defaults and the measurement method are unchanged.
