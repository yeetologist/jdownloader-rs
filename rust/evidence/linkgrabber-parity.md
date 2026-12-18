# LinkGrabber parity (Add links, metadata, Java-density table)

Branch `feature/linkgrabber-parity` (local, not promoted), based on Daily Driver finalization `724a2bee`, CyberFile tip `4a5637ac` reconciled in `1ee235d0`. Commits: `16bc50e5` (CLI/core metadata and one add pipeline), `ec9a88fe` (desktop LinkGrabber), `fa7c9dfb` (rendering cost and harness targeting), plus the docs/test commit carrying this file.

## Defect reproduced

On `724a2bee` the desktop's Ctrl+Enter ran offline `grab -`, so a GoFile share stayed one opaque `gofile.io/d/…` row. `links` printed only `ID URL`, and the desktop derived the name from host and path. GoFile `Entry` size, MD5 and folder were dropped during collection. Expanding required a separate *Grab all*, which crawled but kept no listing metadata. The UI had four action buttons (Preview, Collect, Grab selected, Grab all), card rows, a separate media section, and no columns, sizes, totals or availability.

## Java sources traced (read-only `svn_trunk`)

| Java | What Rust follows |
|---|---|
| `GoFileIoCrawler`, `GofileIo.parseFileInfo` | The folder listing is the metadata source: name, verified size (>0), MD5, folder path, availability. One `/contents` request per folder, not one per file. |
| `LinkCollector.linkCheckDone` → `addGenericVariant`, `PluginForHost.getGenericVariants` | Variant column defaults to *Original*. Java also offers `DEMUX_GENERIC_AUDIO` for video files. Rust shows *Original video* and does not offer the demux conversion (gap below). |
| `SubFolderByPackageRule` (default on), `LinkgrabberSettings` defaults | Save to = default folder + package name. Auto-confirm stays off. Grouping by package is on. |
| `PackageControllerTable`, `LinkGrabberTable` columns | Name, Variant, Save to, Size, Host, Availability. Package rows aggregate count, size and online. Sortable, resizable, hideable columns. |
| `AddLinksDialog` | One text area, one action. Resolution happens on add, and nothing is downloaded until the user confirms. |

## Real workflow (Rust)

1. LinkGrabber → **Add links…** (or Ctrl+V on the list) opens one editor. **Add links** / Ctrl+Enter runs `jd-cli grab - --expand --json`.
2. GoFile, Pixeldrain, Filester, CyberFile and Bunkr folders expand into child rows, with listing metadata stored in `link_meta.db`. Media pages and playlists on other hosts go through yt-dlp inspection into the same table. Direct links stay direct.
3. The editor collapses only if nothing newer was typed. The batch line reports added, duplicates, filtered, folders, media and failures. **Cancel** stops the CLI child; rows already saved stay.
4. Select rows (click, Ctrl/Shift click, keyboard, package header) → **Queue selected** / **Queue all**. Media rows queue through `media add` with their quality, audio and subtitle choice.

## Acceptance target: synthetic 21-file GoFile folder

Committed comparisons use the anonymous `Synth21` listing (`tools/javafirst/GofileListingCases.java`, 22 rows appended to `fixtures/javafirst.txt`). The Java crawler and hoster plugins run unmodified on the saved listing.

| Field | Java (`GofileListingCases`) | Rust CLI (`saved_gofile_listing_matches_java_crawler_metadata_and_survives_restart`) | Rust desktop (`gofile_listing_renders_one_package_…`) |
|---|---|---|---|
| rows | 21 | 21 | 1 package + 21 rows |
| names | `clip-01.mp4` … `notes-21.zip` | identical | identical |
| sizes | exact bytes | identical | `5.703 GiB` … (Java number format) |
| total | 154,518,518,259 B | identical | `143.907 GiB` |
| online | 21/21 | 21 `online` | `21/21 online` |
| MD5 | 21 | 21 | details panel |
| package / path | `Synthetic Pack 21` | identical | Save to `…/Synthetic Pack 21` |
| variants | `ORIGINAL,DEMUX_GENERIC_AUDIO` active `ORIGINAL` (videos), none for zip | `original` (videos) | `Original video`, blank for zip |

Private screenshots of the synthetic fixture were taken in a private Xvfb+niri session (outside git). They show the 26 px rows, sidebar counts, footer totals, context menu, details panel and failed media row.

## Single authorized live check

Public GoFile share (the one named by the user). One run of the real CLI path (`grab - --expand --json`, then `links --json`) on transient state that was deleted afterwards. Only anonymous `POST /accounts` plus `GET /contents` for the folder were sent: no downloads, HEAD/range requests, thumbnails or guessed IDs. Sanitized result: 1 folder → 21 rows, 21 sized, **130.927 GiB**, **21/21 online**, 1 package whose name matched the expected title, 21 MD5, 21 *Original* video variants, 0 flagged, 0 stored URLs with queries, no token in state, 0 jobs, 0 files. This matches the Java screenshot values supplied by the user. No names, codes or responses were kept.

## Tests added

- `jd-download`: `tests/linkmeta.rs` (round-trip and user variant kept; secrets and unsafe names never persist; media dedup/update; unknown schema rejected). `gofile.rs` unit tests (partial crawl keeps siblings; saved listing parses offline and rejects foreign codes).
- `jd-cli`: `tests/linkgrabber.rs`:
  - Java-matching 21-file listing survives restart.
  - Subfolders stay expandable rows, and offline `grab -` stays offline.
  - Mixed native and media links in one add and queue, with no file created.
  - Missing yt-dlp gives per-item errors without blocking native links.
  - Playlist entries stay *unknown* until checked.
- desktop:
  - `screen.rs`: 21 rows, aggregates and Java format; overlays and persisted prefs; selection, filters and flatten never mix media into native commands; editor collapse only without newer edits; keyboard selection; cancel keeps rows and queues nothing, duplicates flagged and filtered without removal.
  - `meta.rs`: JSON listing and legacy fallback; Java sizes.
  - `grid.rs`: Save to path shortening.
  - `adding.rs`: batch summary.
  - `keys.rs`: Ctrl+V on the list, not while typing.
  - `rows.rs`: scroll marker.
  - `layer.rs`: layer bounds.
- Active transfers: the existing opt-in `live::active_run_keeps_linkgrabber_and_queue_live` (JD_DESKTOP_TEST_CLI) passes against this CLI.

## Performance (10k, release, private Xvfb+niri, tiny-skia)

`tools/desktop-perf.py` was retargeted only where the layout moved: the group checkbox is now located in the toolbar, and probes click the row, package arrow and search box, plus *Queue selected*. Scrolling is skipped when the list fits. Baseline = `1ee235d0` release with the unmodified harness. New = this branch. Six samples per action, idle and active matrices, plus `--cli` preview at 67 with 20 samples.

| 10k idle (p50/p95 ms) | baseline | new |
|---|---|---|
| scroll frames | 120/120, 16.2/23.1 | 120/120, 16.6/19.6 |
| LinkGrabber tab | 18.5/19.3 | 21.4/22.2 |
| Downloads tab | 18.5/19.1 | 18.0/19.0 |
| select row | 18.8/20.8 (checkbox) | 17.1/25.2 (row click) |
| collapse / expand package | 18.4/20.2 · 18.4/19.2 | 27.7/30.6 · 27.9/29.5 |
| search type / erase | 11.2/11.3 · 10.0/10.8 | 13.7/14.4 · 13.4/14.0 |
| group toggle | 41.8 | 23.3 |
| rest RSS | 44,332 KiB | 43,780 KiB |

The 67-link CLI preview verified 68 queued jobs on both builds. Final release SHA-256 prefixes: desktop `19f0b01e4873`, CLI `b6d0e8318203`; baseline desktop `585558a46de8`, CLI `4d10d2107b50`.

Before `fa7c9dfb`, the new table cost 50 ms per scroll frame at 10k: tiny-skia diffed every text primitive of the denser rows. Rows now draw in their own layer whose height carries a sub-pixel, offset-dependent marker, and the LinkGrabber body is its own layer. Collapse/expand is ~9 ms slower than the old card list because a package toggle relayouts and redraws the full-width table. Search at 10k is ~3 ms slower (metadata-aware matching). Both stay below one 33 ms frame at p95. Raw logs: `../logs/m1-*` (baseline and first new), `m5-new-*` (final), `preview-*`.

## Intentional native differences and gaps

- No `DEMUX_GENERIC_AUDIO` (extract audio from video) variant for native files. Media rows offer yt-dlp quality, audio and subtitle choices instead.
- Selection is by row highlight, as in Java's default table. Java's Enabled/Disabled checkbox column (`EnabledDisabledColumn`, hidden by default) and per-link enable/disable are not ported. Package headers select on click and collapse on the arrow or a double click. Java's other optional columns (URL, Extract to, Password, Priority, Comment, Checksum, dates, counts) are not offered; checksum, source and reason show in the details panel.
- Availability comes only from the listing or an explicit check. Unknown stays *Not checked*, and nothing is pinged in the background.
- Metadata lives in a sidecar `link_meta.db` (schema 1). Rollback means older binaries ignore it. `links.db` v2 is untouched.
- CyberFile listing sizes go to the sidecar but not to `link_facts`, because CyberFile final names come from the download URL, as in Java.
- No Swing replay, no GPU backend, and no non-Linux run. The Java comparison covers the GoFile crawler and hoster parsing only, not the table UI.
