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
