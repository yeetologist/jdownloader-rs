# Mirror Management — Java-First Trace and Native Rust Evidence

Branch: `feature/mirrors` (base `rust-migration` `5e3c1f9b`)

## 1. Java Reference Trace

Inspected read-only in `svn_trunk`:

- `org.jdownloader.controlling.MirrorPackage` (`svn_trunk/src/org/jdownloader/controlling/MirrorPackage.java`)
- `org.jdownloader.controlling.MirrorPackageSetup` (`svn_trunk/src/org/jdownloader/controlling/MirrorPackageSetup.java`)
- `org.jdownloader.controlling.DownloadLinkAggregator` (`svn_trunk/src/org/jdownloader/controlling/DownloadLinkAggregator.java`)
- `org.jdownloader.settings.GeneralSettings` (`svn_trunk/src/org/jdownloader/settings/GeneralSettings.java`)
- `org.jdownloader.settings.MirrorDetectionDecision` (`svn_trunk/src/org/jdownloader/settings/MirrorDetectionDecision.java`)
- `jd.controlling.downloadcontroller.DownloadWatchDog` (`svn_trunk/src/jd/controlling/downloadcontroller/DownloadWatchDog.java`: `isMirrorCandidate`, `hasSameSize`, `hasSameHash`, `findDownloadLinkMirrors`, `findDownloadLinkCandidateMirrors`, `findFinalCandidate`, `fileMirrorAlreadyDownloadingDetection`, `fileAlreadyExistsHandling`)
- `jd.controlling.downloadcontroller.DownloadLinkCandidateSelector` (`svn_trunk/src/jd/controlling/downloadcontroller/DownloadLinkCandidateSelector.java`: `isMirrorManagement`, `validateDownloadLinkCandidate`, `setExcluded`)
- `org.jdownloader.plugins.MirrorLoading` (`svn_trunk/src/org/jdownloader/plugins/MirrorLoading.java`)
- `org.jdownloader.plugins.FinalLinkState` (`svn_trunk/src/org/jdownloader/plugins/FinalLinkState.java`: `FINISHED_MIRROR`)
- `jd.plugins.download.HashInfo` (`svn_trunk/src/jd/plugins/download/HashInfo.java`)

### Recorded Java Reference Fixture

Harness: `rust/tools/mirrors-java.sh` (`rust/tools/mirrors_java/MirrorCases.java`)
Recorded fixture: `rust/fixtures/mirrors-java.txt` (49 recorded assertions from OpenJDK 21 against `svn_trunk`).

Key observed Java behaviors:

1. `MirrorPackage.add` splits colliding links into derived buckets (`id + "/" + linkBytesTotal` on size mismatch; `id + "/" + hash.toLowerCase(Locale.ENGLISH)` on same-type hash mismatch). `DownloadLinkAggregator` groups 4 links (2 matching, 1 size-mismatched, 1 hash-mismatched) into `total=3` mirror groups (`bytes=4096`).
2. `DownloadWatchDog.isMirrorCandidate` evaluates `DISABLED`, `SAFE`, `AUTO` (default), `FILENAME_FILESIZE`, and `FILENAME`:
   - `AUTO` treats same-name links with unknown or unverified sizes as mirrors (`wd_same_name_unknownsize_AUTO true`), and treats different-name links with matching SHA-256 as mirrors (`wd_diff_name_samehash_AUTO true`).
   - `SAFE` requires verified equal sizes (`wd_same_name_unverifiedsize_SAFE false`, `wd_same_name_unknownsize_SAFE false`), rejects different hashes (`wd_same_name_diffhash_SAFE false`), but still treats same-name + same-verified-size links with *no* hash as mirrors (`wd_same_name_size_nohash_SAFE true`).
   - `FILENAME_FILESIZE` ignores hash mismatches (`wd_same_name_diffhash_FILENAME_FILESIZE true`).
   - `FILENAME` ignores size and hash mismatches (`wd_same_name_diffsize_FILENAME true`, `wd_same_name_diffhash_FILENAME true`).
3. `MirrorLoading.finalize` sets `FinalLinkState.FINISHED_MIRROR` (with winner's `finishedDate` and `bytesLoaded`) only when the active dependency reached a finished state (`FinalLinkState.CheckFinished`); if the active dependency failed (`FAILED`), the waiting sibling stays `null` so it can be selected in the next round.

### Deliberate Safety Differences in Native Rust Mirror Management

1. **No filename-only or name+size-only automatic equivalence:** Unlike Java's `AUTO`, `SAFE`, `FILENAME_FILESIZE`, and `FILENAME` modes, native Rust automatic mirror grouping never treats links as equivalent from filename alone or filename+size alone. Automatic grouping requires either an authoritative provider mirror ID (with no conflicting verified size or digest) or a matching verified cryptographic digest (SHA-256 / comparable strong `HashInfo`, with no conflicting verified size). Two sources with the same filename and same size but different content (and no matching digest) are kept separate and never silently collapsed or adopted.
2. **URL aliases vs mirrors:** Canonical URL aliases (identical normalized scheme, host, port, and path) are classified as `UrlAlias`, not independent fallback mirrors.
3. **Optional manual grouping with safety guards:** Users may explicitly group sources manually (`GroupingOrigin::Manual`), which still rejects conflicting verified sizes, conflicting digests, or provider-flagged/malicious sources.
4. **No cross-source partial reuse without verified cryptographic equivalence:** Each mirror candidate stages in its own isolated job directory and publishes atomically to a single verified output path.
5. **Conservative stop/cancel and failure handling:** Explicit user pause/cancel is never overridden by automatic mirror fallback. Provider cooldowns, transient errors, permanent errors, offline states, and integrity mismatches are tracked per candidate so fallback proceeds cleanly without duplicate dispatch or duplicate publication.

## 2. Native Rust Implementation

### Library (`jd-download::mirrors`)

- `rust/crates/jd-download/src/mirrors/model.rs`: `GroupId`, `GroupingOrigin` (`Automatic`, `Manual`), `EquivalenceReason` (`ProviderMirrorId`, `VerifiedDigest`, `Manual`), `Relationship` (`UrlAlias`, `Mirror`, `Distinct`), `HashKind`, `MirrorHash`, `SourceIdentity`, `CandidateState` (`Queued`, `Active`, `MirrorLoading`, `Paused`, `Cancelled`, `Cooldown`, `Unavailable`, `FailedPermanent`, `IntegrityMismatch`, `Completed`, `FinishedMirror`), `FailureKind`, `Member`, `Group`, `GroupAggregate`, `Availability`, `MirrorHistoryEntry`, and typed `Error`.
- `rust/crates/jd-download/src/mirrors/identify.rs`:
  - `canonicalize_url` + `classify_relationship` distinguishing `UrlAlias` vs `Mirror` vs `Distinct`.
  - `validate_manual_group` enforcing size/hash/alias/provider-flag safety guards on manual grouping.
  - `JavaDecision`, `JavaMirrorSettings`, `java_is_mirror_candidate`, and `JavaMirrorBucket` matching all 49 recorded Java assertions in `rust/fixtures/mirrors-java.txt`.
- `rust/crates/jd-download/src/mirrors/store.rs` & `store_ops.rs`:
  - Transactional embedded Turso store (`mirrors.db`, schema v1: `mirror_groups`, `mirror_members`, `mirror_history`).
  - `register`, `group_manual`, `ungroup`, `set_preferred`, `set_priority`, `set_member_control`, `claim_next_for_group`, `claim_next_ready`, `complete_active`, `fail_active`, `recover_after_restart`, `list_groups`, `group`, `group_for_job`, `history`.
  - Single-active-candidate invariant per group prevents duplicate dispatch and duplicate publication; non-active eligible siblings transition to `MirrorLoading` while active, and to `FinishedMirror` on verified completion.
  - Explicit user `Paused` / `Cancelled` stops fallback conservatively.
- `rust/crates/jd-download/src/mirrors/hook.rs`:
  - `verify_published_output` (cryptographic digest + verified size check; never adopts unrelated output or non-cryptographic-only matches on crash recovery).
  - `partition_catalog_jobs` eligibility hook for isolating mirror-managed jobs from standalone queue dispatch.

### Narrow CLI & Queue Integration (`jd-cli`)

- `rust/crates/jd-cli/src/mirrors.rs`:
  - `jd-cli [--state DIR] mirror add URL --output PATH [--sha256 HEX | --hash KIND:HEX] [--size BYTES] [--mirror-id ID] [--package NAME] [--priority INT] [--manual-group ID]`
  - `jd-cli [--state DIR] mirror list [--json]`
  - `jd-cli [--state DIR] mirror show GROUP_ID [--json]`
  - `jd-cli [--state DIR] mirror group GROUP_ID JOB_ID`
  - `jd-cli [--state DIR] mirror ungroup JOB_ID --output PATH`
  - `jd-cli [--state DIR] mirror prefer GROUP_ID JOB_ID`
  - `jd-cli [--state DIR] mirror priority JOB_ID PRIORITY`
  - `jd-cli [--state DIR] mirror pause|resume|cancel JOB_ID`
  - `jd-cli [--state DIR] mirror history [GROUP_ID]`
- `rust/crates/jd-cli/src/queued.rs`:
  - Narrow hook `start_with_mirrors` partitions mirror-managed catalog jobs via `partition_jobs` and runs `mirrors::run_groups` before draining standalone queue jobs, without rewriting the existing queue runner or daemon.
  - `classify_error` maps `Integrity`/`Expected`/`Size` to `IntegrityMismatch`, HTTP 404/410 to `Unavailable`, HTTP 429/502/503/504 and transport errors to `Transient` cooldown, and pending pause/cancel signals to `UserPaused`/`UserCancelled`.

## 3. Verification Results

- Java reference harness (`rust/tools/mirrors-java.sh`): exit 0, 49/49 assertions recorded and diff-clean against `rust/fixtures/mirrors-java.txt`.
- `cargo fmt --all -- --check`: exit 0 (clean).
- `cargo clippy --workspace --all-targets -- -D warnings`:
  - `Finished \`dev\` profile [unoptimized] target(s) in 0.22s` (0 warnings, 0 errors).
- `cargo test --workspace`:
  - 139 test suites, **784 passed, 0 failed, 0 ignored**.
  - `jd-download` `tests/mirrors.rs`: `test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s`
  - `jd-cli` `tests/mirrors.rs`: `test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.20s`
  - `jd-cli` `tests/commands.rs`: `test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s`
- Desktop workspace (`rust/desktop`): untouched by `feature/mirrors` (owned by `desktop-integration`).

## 4. Integration Instructions for Coordinator (`desktop-integration` & `feature/daily-queue`)

1. **Desktop inspection & overrides:** Shell out to `jd-cli --state <DIR> mirror list --json` and `mirror show <GROUP_ID> --json` for structured group/member views, and invoke `mirror prefer`, `mirror priority`, `mirror group`, `mirror ungroup`, `mirror pause/resume/cancel`, and `mirror history` for user actions.
2. **Live queue hook:** In `feature/daily-queue`, call `jd_download::mirrors::partition_catalog_jobs(&mirror_store, queued_jobs)` before dispatching standalone jobs, and use `MirrorStore::claim_next_ready` / `complete_active` / `fail_active` / `recover_after_restart` to coordinate single-active-candidate dispatch and fallback per mirror group.
3. **Remaining boundaries:**
   - Cross-source partial byte reuse is intentionally disabled; each candidate stages in its own `mirror-<job_id>` directory and publishes atomically to `target_output`.
   - Automatic provider-specific `getMirrorID` extraction for GoFile/Bunkr can populate `SourceIdentity::provider_mirror_id` when those providers expose a stable content/mirror identifier; until then, verified digests or explicit manual grouping govern equivalence.
