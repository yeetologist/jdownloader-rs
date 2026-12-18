# Persistent extraction queue

Branch `daily/archives-59X4kHZJ` (base `18df29a5`). Native Rust behavior with Java-traced semantics. Not a rust-anything gate and not a Java parity claim: the Java extraction extension needs the JDownloader runtime and native 7-Zip-JBinding, so no side-by-side replay was run.

## Java reference

Traced in `svn_trunk/src/org/jdownloader/extensions/extraction/`:

| Java | Observed behavior | Rust |
| --- | --- | --- |
| `ExtractionQueue extends Queue` | One queue thread; controllers run one at a time; `killQueue` kills running jobs | Persistent Turso queue, default concurrency 1, setting `1..=8` |
| `ExtractionExtension.onNewFile(SingleDownloadController)` → `buildArchive` → `addToQueue` | Each finished link rebuilds its archive; queued only if `DummyArchive.isComplete()`; duplicates found by `isSameArchive`, outdated sets replaced | `run::enqueue` on every completed job; one entry per first volume (unique source); `evaluate` keeps entries `waiting` until no catalog job of the set is queued/running/paused and the volumes are contiguous |
| `ExtractionController.run` missing files | `FILE_NOT_FOUND`, no extraction | `waiting` with `missing_volume: NAME`; not a failure |
| Password search | `archive.getSettings().getPasswords()`, factory guesses, archive name, global list; each also trimmed; skips empty | `passwords::Book::candidates`: file, package, session, archive name; trimmed variants; no global persisted list |
| `addPassword` | Stores the found password in the plaintext global `passwordList` | Not ported by design: passwords are session-only memory (see differences) |
| `DiskSpaceReservation` | Reserves content size before extracting, `NOT_ENOUGH_SPACE` | Preflight on volume bytes (twice for joined sets) plus `space::FORCED_FREE`; per-entry probe before every file write → `no_space` |
| Exit codes | `CRC_ERROR` → `EXTRACTION_FAILED_CRC`; others → `EXTRACTION_FAILED` | `crc` when zip or 7z reports a checksum mismatch, else a typed code (`invalid`, `unsafe`, `limit`, `io`, ...) |
| `kill()` / `gotKilled()` | Abort, `CLEANUP` event | `extraction cancel ID` from any process; worker polls and aborts; private staging removed |
| `removeArchiveFiles` + `getRemoveFilesAfterExtractAction` | Default `NO_DELETE`; `RECYCLE` or `NULL` after `FINISHED` | Default `keep`; opt-in `trash` or `delete` only after publication, after re-verifying every volume's length, mtime, device and inode |
| `getFinalExtractToFolder` / `createExtractSubPath` | Default archive folder; custom path off; tags `%PACKAGENAME%`, `%ARCHIVENAME%`, `%HOSTER%`, `$DATE:fmt$`, `%SUBFOLDER%`; parts made path-safe | `template::resolve` with the same tags; `$DATE` supports `y M d H m s`; values sanitized; `..` rejected |
| `IfFileExistsAction` default `ASK_FOR_EACH_FILE` | Per-file prompt | Directory-level `fail` (default), `skip`, `rename`; publication is a no-clobber rename |

Licensing: the traced sources are GPL-3.0-or-later (header in `ExtractionController.java`); the Rust code reimplements behavior without copying text.

## Rust implementation

- `jd-download/src/archive.rs`: `Control` (cancel, progress, CRC flag, optional free-space probe), `Error::{Cancelled, NoSpace}`, `stage` and `persist_stage` split. `extract_with` keeps its contract and all existing expected cases.
- `jd-download/src/extraction{.rs,/}`: `store` (separate `extraction.db`, schema v1, exact schema check), `run` (enqueue, readiness, worker drain, recovery, cleanup), `passwords`, `template`, `identity`, `trash` (freedesktop home trash; other platforms return unsupported and keep files).
- `jd-cli/src/extraction.rs`: `extraction list [--json]|settings|enqueue|run [--passwords-stdin]|retry|cancel|remove`. `start --extract` now enqueues completed jobs and runs a worker thread next to the transfers instead of extracting after the batch. Failed extractions still fail `start`; waiting and password entries do not.
- `desktop/src/extraction.rs`: Extraction tab with progress, retry, cancel, remove, run, concurrency and cleanup pickers, and a secure password prompt scoped to archive, package or session.

Narrow contract for other modules: `jd_download::extraction::run::enqueue(store, path, package, host)` and `Drain { store, env, book, pending, stop }.run()`; `jd-cli` exposes `extraction::completed(root, path, package, url)`.

Restart safety: staging is `.jd-extract-q<ID>-*` beside the destination. On worker start (holding `extraction.lock`), `running` entries have only their own staging directories removed and are requeued; `staged` entries are republished or marked done if the rename had completed. Final publication never replaces an existing path.

Secrets: passwords travel only over stdin (`--passwords-stdin`, JSON lines with `file|package|session` scopes), are redacted in `Debug`, are not logged and are never written to the store. Provider variables such as `JD_FILESTER_PASSWORD` are not read. No approved OS secret store is available, so "remember" is limited to the desktop session.

## Defect demonstrated on the base

Base `queued.rs::extract_download` extracts after the batch and only from the first volume's job. Reproduction (outside the repository, synthetic loopback `python3 -m http.server`, three byte parts of one stored ZIP): run 1 downloads `set.zip.001`; run 2 adds and downloads `.002` and `.003`, both with `start --extract --jobs 1`.

- Base `18df29a5`: run 1 `extraction deferred: remaining volumes not present`; run 2 `extraction skipped: not the first volume` for both jobs; result `NOT EXTRACTED`.
- This branch: run 1 leaves entry 1 `waiting`; run 2 prints `extraction 1 done: extracted`; result `EXTRACTED`.

By code reading only (not run): base `volume_set` stops at the first missing number, so a set with a failed middle part was joined from the parts before the gap. The queue now waits and reports `missing_volume: NAME`.

## Verification

| Check | Scope |
| --- | --- |
| `crates/jd-download/tests/extraction.rs` (8 + ignored 10k scale) | Split 7z waits for pending and missing parts; CRC, unsafe path, no-space failures keep archives; scoped password ordering, redaction and retry; cancel during extraction and retry; recovery of interrupted and staged entries, no clobbering, rename policy; opt-in delete/trash and identity check; RAR classification and templates; concurrency bounds and reopen |
| `crates/jd-cli/tests/extraction.rs` (6) | Real CLI over loopback HTTP: `.001` in one run, `.002`/`.003` in a later run, then extracted (fails on base); password prompt flow over stdin, provider variable ignored, no secret in state; `SIGKILL` mid-extraction then restart; cancel from a second process; unsafe tar fails, trash cleanup after `start --extract`; background `daemon` with saved `extract: true` extracts a download |
| `desktop/src/extraction.rs` unit test | JSON parsing, progress, scoped in-memory password export |

Scale (debug build, synthetic one-entry zips, concurrency 4): 1,000 entries enqueue 6.9 s and drain total 34.1 s. The first measurement (100 entries 28.6 s, 1,000 not finished in 250 s) was quadratic because every reopen scanned an ever-growing WAL; the store now truncates the WAL above 1 MiB, the same pragma `collection/store.rs` uses. The 10,000-entry run is `#[ignore]`d for time (`cargo test -p jd-download --test extraction ten_thousand -- --ignored --nocapture`): enqueue 81.0 s, total 334.5 s, all 10,000 `done`, through the throttled cargo wrapper, so wall time may include pauses. Per-entry cost stays roughly flat from 1,000 to 10,000 entries (≈7–8 ms enqueue, ≈25–27 ms extract). Release-build timings were not measured.

## Differences and open decisions

- **RAR blocked.** Java uses bundled native 7-Zip-JBinding 16.02 jars (LGPL with the unRAR restriction; no unRAR notice ships in `ressourcen/licenses`). No RAR-capable crate is vendored locally, there is no maintained pure-Rust RAR5 decoder known to this review (offline, unverified), the `unrar` C++ sources carry the unRAR licence whose GPL compatibility is disputed, and an external `7zz`/`unrar` process would be a new tool dependency. RAR downloads are queued as `blocked` with `rar_unsupported`; files are untouched. Decision needed: approve an external tool (like ADR 0004), approve a crate after licence review, or keep blocked.
- **Saved passwords** need an approved OS secret store; until then passwords are session-only. Java persists found passwords in plaintext; intentionally not reproduced.
- **Destination default** remains the existing Rust `archive-folder/stem` directory with directory-level collision policy, not Java's per-file prompt into the archive folder.
- **Trash** is implemented for the freedesktop home trash on Linux/BSD only, same filesystem; elsewhere `trash` reports a cleanup failure and keeps the volumes.
- Deep (nested) extraction, blacklist patterns, subfolder thresholds, info-file deletion and CPU/IO throttling modes are not ported.
- Disk preflight uses compressed size because declared content size is not read before extraction; the per-entry probe still stops before a file that would not fit.

## Checkpoint

Code commit `e529fee3` plus the daemon test commit. From `rust/`: formatting clean in both workspaces; Clippy `-D warnings` clean in both; `cargo test --workspace` 909 passed at `e529fee3` and 910 passed, 0 failed, 1 ignored after the daemon test; desktop 85 passed and 11 `JD_DESKTOP_TEST_CLI` tests passed against the matching CLI; `bash rust/tools/verify.sh` ended with `Gate passed.`. No Java extraction replay, no live provider, synthetic loopback only.
