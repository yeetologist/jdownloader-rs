# Daily Driver Wave 2: Hierarchical Packages — 2026-12-18

Branch `daily/packages-59X4kHZJ`, base `a6536067b2aef9d6b3f54b3da2348c01a6f07509` (`feature/desktop-performance`). Local commits only. Offline synthetic loopback tests only; no live providers, no Swing UI replay, no parity claim for Rust-only tests.

## Java Reference (traced before porting)

Read-only behavioral reference from `svn_trunk/src/` (GPL-3.0-or-later) and `svn_utils/src/` (AppWork restricted; behavioral reference only, zero code copied):

| Behavior | Java source | Recorded rule |
| --- | --- | --- |
| Expand/collapse & tree selection | `org/jdownloader/gui/views/components/packagetable/PackageControllerTableModel.java:512-608`, `PackageControllerTable.java` | Multi-interval selection; expander click toggles package expand state without altering selection; collapsed packages hide children. |
| Aggregate speed, progress & ETA | `jd/plugins/FilePackageView.java:110-125,298-313,755-799` | Sums loaded/total bytes and active speeds; all finished → 100%; when active and `speed > 0` with known sizes, `eta = max(maxSingleETA, (size - done) / speed)`; unknown size yields unknown ETA (`Integer.MIN_VALUE` / `None`). |
| Destination change & file move | `org/jdownloader/gui/views/downloads/action/SetDownloadFolderInDownloadTableAction.java`, `jd/controlling/downloadcontroller/DownloadWatchDog.java:5258-5410` | `setDownloadDirectory` updates package folder and skips running links (`downloadLink.getDownloadLinkController() != null`); `move` checks disk space (`DiskSpaceManager.checkMove`) before moving files across directories. |
| Merge & split | `org/jdownloader/gui/views/linkgrabber/contextmenu/AbstractMergeToPackageAction.java`, `AbstractSplitPackagesByHostAction.java`, `jd/controlling/packagecontroller/PackageController.java:921-970` | `moveOrAddAt` moves selected links into target package; split-by-host creates per-host packages inheriting source folder and priority. |
| Inline rename & priority | `org/jdownloader/gui/views/components/packagetable/context/RenameAction.java` (`F2`), `AbstractPriorityActionEntry.java` | `F2` starts inline rename on single selection; priority applies to package and optionally children. |
| Drag and drop | `org/jdownloader/gui/views/components/packagetable/dragdrop/PackageControllerTableTransferHandler.java:139-290` | Reorders packages or moves links between packages in original order. |
| Delete confirmation | `org/jdownloader/gui/views/downloads/action/GenericDeleteFromDownloadlistAction.java:241-270` | Requires explicit confirmation before deleting selected links/packages. |

## Implementation

### Core & CLI (`jd-download::package_ops`, `jd-cli::package_cli`)

- `rust/crates/jd-download/src/package_ops.rs`, `package_ops/destination.rs`, `package_ops/control.rs`:
  - `build_tree`: combines `packages.db`, `package_bindings`, `catalog.db`, and `live_queue.db` order into a versioned `PackageTreeSnapshot` (`version: 1`).
  - `aggregate_metrics`: exact Java `FilePackageView` aggregate speed, progress permille, and ETA formula.
  - `rename_package_immediate`: updates `packages.db` (and `package_bindings`) plus `live_queue.db` (`LiveQueueStore::rename_package`, including `StopMark::Package`) immediately without disrupting running transfers.
  - `set_package_priority_immediate`: updates `packages.db` and `live_queue.db` job priorities immediately for active scheduling.
  - `move_packages_order`, `assign_jobs_to_package`, `merge_packages_now`, `split_package_now`, `split_package_by_host`.
  - `preview_destination` & `apply_destination`:
    - Default `DestinationPolicy::PendingOnly` updates `packages.folder` and `Queued` jobs only; skips `Running`, `Paused`, and terminal jobs, detecting intra-batch, catalog, and on-disk collisions plus state-root/symlink checks.
    - `DestinationPolicy::MigratePaused` validates partial directories (regular files only, no symlinks) and reserves free space before updating `Paused` jobs.
    - `DestinationPolicy::SafePauseAndMigrate` cooperatively sends `Signal::Pause` (+ `QueueCommand::PauseJobs`), waits for quiescent `State::Paused` up to a bounded timeout, validates partial directories and disk space, then updates `catalog.update_output`; refuses without mutating if pause times out or validation fails.
  - `pause_packages` (cooperative), `resume_packages`, `cancel_packages` (requires `confirmed: true`), `delete_packages` (requires `confirmed: true`, refuses active `Running` jobs, requires separate `confirm_files: true` for `DeleteMode::PackageJobsAndFiles` and never follows symlinks).
- `rust/crates/jd-cli/src/package_cli.rs`: additive `jd-cli pkg tree|rename|priority|move|assign|merge|split|split-host|destination|pause|resume|cancel|delete` subcommands; zero breaking changes to existing CLI commands or database schemas.
- `rust/crates/jd-cli/src/queued.rs`: reloads the latest catalog job row right after transitioning `Queued -> Running` so pending destination edits made while earlier jobs in a running batch transfer take effect immediately.

### Desktop (`jd-desktop`)

- `rust/desktop/src/pkg_ui.rs` & `pkg_ui/linkgrabber.rs`:
  - Persisted UI state in `STATE/package-ui.json` (schema v1, atomic replace via temp file + sync): persists `downloads_collapsed`, `linkgrabber_collapsed`, and LinkGrabber package metadata (assignments, order, priority, destination folders).
  - Shared `aggregate_jobs`, `format_speed`, `format_eta`, `DragItem`, `InlineRename`, `PackageConfirm`, `BulkDestinationDraft`, `PackageIndex`.
- `rust/desktop/src/table/packages.rs`, `table.rs`, `table/view.rs`, `table/keys.rs`:
  - `Group::Package` hierarchical view preserving bounded `PAGE` windowing and existing `Group::None`/`Folder`/`Kind` modes.
  - Package header rows display persisted expand/collapse, package checkbox, inline rename (`F2` / `Ren`), priority (`P+`), aggregate speed/progress/ETA, drag/drop (`Drag`/`Drop` + `Move jobs`), reorder (`↑`/`↓` + `Alt+Up/Down/Home/End`), `Dest` (bulk destination bar with live `Preview`, pending-only default, explicit `Migrate paused` and `Safe pause & migrate active` opt-ins), `Merge`, `Split`, `Host`, cooperative `Pause`/`Resume`, confirmed `Cancel`, and separate confirmed `Unpkg`/`Del`.
  - Keyboard: `ArrowLeft`/`ArrowRight` collapse/expand focused group, `F2` inline rename, `Alt+Up/Down/Home/End` reorder, `Escape` cancels inline edits/confirmations.
- `rust/desktop/src/inbox/packages.rs`, `inbox.rs`, `inbox/rows.rs`:
  - Preserves `inbox/rows.rs` windowed virtualization, `Heights` cache, `Plain` ASCII fast path, `inbox/sift.rs` lazy catalog, and `view.rs::panel` clipped layers.
  - Adds persisted expand/collapse, inline rename, drag/drop (`Drag`/`Drop` + `Move links`), reorder (`↑`/`↓`), priority (`P+`), merge, split, split-by-host, and bulk destination with live filename-collision preview.

## Deliberate Differences & Native Additions

- **Persisted expand/collapse and LinkGrabber package overrides** live in additive `STATE/package-ui.json` (schema v1); deleting the file cleanly resets UI state without affecting `packages.db` or `catalog.db`.
- **Safe active partial migration** (`--pause-active` / UI opt-in) extends Java's `DownloadWatchDog.setDownloadDirectory` (which skips running links) by allowing explicit cooperative pause → quiescent wait → partial directory validation → destination update, refusing safely on timeout or unsafe partials.
- **No direct disk file deletion button in desktop package header**: desktop `Unpkg` removes package labels only and `Del` removes package + inactive jobs while preserving files on disk; file deletion on disk remains CLI-explicit with separate `--delete-files --confirm --confirm-files`.

## Verification & Limitations

- Core unit/integration tests (`crates/jd-download/tests/package_ops.rs`): 5 tests covering Java `FilePackageView` aggregation, tree/rename/priority/order/merge/split/split-by-host, destination preview/pending-only/conflicts/timeout guards, separate cancel/delete confirmations, and 500-job tree membership.
- Real-CLI loopback end-to-end tests (`crates/jd-cli/tests/package_ops.rs`): 2 tests against a throttled loopback HTTP server verifying live `pkg rename`, `pkg priority`, `pkg destination --preview --json`, pending-only destination move while job 1 transfers (both byte-exact), safe active pause + partial migration + resume to new destination (byte-exact), and separate delete confirmations.
- Desktop unit tests (`pkg_ui`, `table::tests::package_grouping_persists_collapse_computes_metrics_and_scales_to_10k`, `inbox::rows::tests::*`): verify 10,000-job/100-package grouping, bounded page size, persisted collapse across reload, aggregate metrics, and windowed LinkGrabber layout.
- Desktop-to-CLI (`JD_DESKTOP_TEST_CLI`): `cli::tests::desktop_package_workflow_via_cli` exercises `add-package`, `assign`, `rename`, `priority`, `destination`, `merge`, and `Cli::refresh()` against the matching built `jd-cli`.
- **Limitations / unverified**: No Swing UI replay or live Wayland pixel-latency benchmark was re-run in this branch (existing `inbox/rows.rs` windowing and `view.rs` clipped layers were preserved intact; Wayland latency re-measurement is recommended during Wave 2 integration). Engine `waits.json` and Collection `collection.db` peer branches are not merged here; integration uses existing public CLI/library contracts.
