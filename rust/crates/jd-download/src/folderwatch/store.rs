use super::{
    Error, FileFormat, HARD_MAX_ENTRIES, HARD_MAX_FILE_BYTES, ImportMode, ImportOutcome,
    ImportRecord, ImportStatus, JobImporter, Result, ScanReport, StagedDestination,
    UnsupportedOption, WatchRoot, WatchRootSpec, parse_content,
};
use crate::schedule::Clock;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};
use turso::{Builder, Connection, Database, Row, Value, transaction::TransactionBehavior};

const ROOTS_SQL: &str = "CREATE TABLE IF NOT EXISTS watch_roots (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    path TEXT NOT NULL UNIQUE, \
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)), \
    processed_dir TEXT, \
    destination_dir TEXT, \
    import_mode TEXT NOT NULL DEFAULT 'direct_queue', \
    stability_secs INTEGER NOT NULL, \
    max_file_bytes INTEGER NOT NULL, \
    max_entries INTEGER NOT NULL, \
    created_at TEXT NOT NULL\
)";

const STAGED_SQL: &str = "CREATE TABLE IF NOT EXISTS watch_staged_destinations (\
    url TEXT PRIMARY KEY, \
    root_id INTEGER NOT NULL, \
    destination_dir TEXT, \
    package_name TEXT, \
    priority INTEGER, \
    created_at TEXT NOT NULL\
)";

const OBS_SQL: &str = "CREATE TABLE IF NOT EXISTS watch_observations (\
    file_path TEXT PRIMARY KEY, \
    size INTEGER NOT NULL, \
    mtime_nanos TEXT NOT NULL, \
    first_seen_at TEXT NOT NULL, \
    last_seen_at TEXT NOT NULL\
)";

const IMPORTS_SQL: &str = "CREATE TABLE IF NOT EXISTS watch_imports (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    root_id INTEGER NOT NULL, \
    source_path TEXT NOT NULL, \
    content_sha256 TEXT NOT NULL, \
    status TEXT NOT NULL, \
    imported_count INTEGER NOT NULL, \
    skipped_duplicates INTEGER NOT NULL, \
    unsupported_json TEXT NOT NULL, \
    diagnostics TEXT NOT NULL, \
    processed_path TEXT, \
    created_at TEXT NOT NULL\
)";

#[derive(Clone)]
pub struct WatchStore(Database);

impl WatchStore {
    pub async fn open(path: &Path) -> Result<Self> {
        let name = local_db_name(path)?;
        let store = Self(Builder::new_local(&name).build().await?);
        store.write(initialize).await?;
        Ok(store)
    }

    fn connect(&self) -> Result<Connection> {
        let conn = self.0.connect()?;
        conn.busy_timeout(Duration::from_secs(2))?;
        Ok(conn)
    }

    async fn write<T>(&self, apply: impl AsyncFnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        match apply(&tx).await {
            Ok(value) => {
                tx.commit().await?;
                Ok(value)
            }
            Err(error) => {
                tx.finish().await?;
                Err(error)
            }
        }
    }

    pub async fn add_root(&self, spec: WatchRootSpec, now: DateTime<Utc>) -> Result<WatchRoot> {
        if spec.max_file_bytes == 0
            || spec.max_file_bytes > HARD_MAX_FILE_BYTES
            || spec.max_entries == 0
            || spec.max_entries > HARD_MAX_ENTRIES
        {
            return Err(Error::InvalidLimits);
        }
        let canonical_root = validate_explicit_dir(&spec.path)?;
        let processed = spec
            .processed_dir
            .as_deref()
            .map(validate_processed_dir)
            .transpose()?;
        let destination = spec
            .destination_dir
            .as_deref()
            .map(validate_processed_dir)
            .transpose()?;
        if let Some(proc_dir) = processed.as_deref() {
            ensure_no_processed_loop(&canonical_root, proc_dir)?;
        }
        if let Some(dest_dir) = destination.as_deref() {
            ensure_no_destination_loop(&canonical_root, dest_dir)?;
        }
        let root_str = path_to_string(&canonical_root)?;
        let proc_str = processed.as_deref().map(path_to_string).transpose()?;
        let dest_str = destination.as_deref().map(path_to_string).transpose()?;
        let mode_str = spec.import_mode.as_str().to_owned();
        let enabled_i64 = i64::from(spec.enabled);
        let stability_i64 = i64::try_from(spec.stability_secs).map_err(|_| Error::InvalidLimits)?;
        let max_bytes_i64 = i64::try_from(spec.max_file_bytes).map_err(|_| Error::InvalidLimits)?;
        let max_entries_i64 = i64::try_from(spec.max_entries).map_err(|_| Error::InvalidLimits)?;
        let created_str = now.to_rfc3339();
        let id = self
            .write(async |conn| {
                let mut existing = conn
                    .query(
                        "SELECT id FROM watch_roots WHERE path = ?",
                        [root_str.clone()],
                    )
                    .await?;
                if existing.next().await?.is_some() {
                    return Err(Error::DuplicateRoot);
                }
                conn.execute(
                    "INSERT INTO watch_roots (\
                        path, enabled, processed_dir, destination_dir, import_mode, \
                        stability_secs, max_file_bytes, max_entries, created_at\
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    (
                        root_str,
                        enabled_i64,
                        proc_str,
                        dest_str,
                        mode_str,
                        stability_i64,
                        max_bytes_i64,
                        max_entries_i64,
                        created_str,
                    ),
                )
                .await?;
                let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
                let row = rows.next().await?.ok_or(Error::Corrupt)?;
                read_u64(&row, 0)
            })
            .await?;
        self.get_root(id).await
    }

    pub async fn get_root(&self, id: u64) -> Result<WatchRoot> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, path, enabled, processed_dir, destination_dir, import_mode, \
                 stability_secs, max_file_bytes, max_entries, created_at FROM watch_roots WHERE id = ?",
                [i64::try_from(id).map_err(|_| Error::NotFound)?],
            )
            .await?;
        let row = rows.next().await?.ok_or(Error::NotFound)?;
        row_to_root(&row)
    }

    pub async fn list_roots(&self) -> Result<Vec<WatchRoot>> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, path, enabled, processed_dir, destination_dir, import_mode, \
                 stability_secs, max_file_bytes, max_entries, created_at FROM watch_roots ORDER BY id",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(row_to_root(&row)?);
        }
        Ok(out)
    }

    pub async fn set_enabled(&self, id: u64, enabled: bool) -> Result<()> {
        let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
        let enabled_i64 = i64::from(enabled);
        self.write(async |conn| {
            let changed = conn
                .execute(
                    "UPDATE watch_roots SET enabled = ? WHERE id = ?",
                    (enabled_i64, id_i64),
                )
                .await?;
            if changed == 0 {
                return Err(Error::NotFound);
            }
            Ok(())
        })
        .await
    }

    pub async fn set_import_mode(&self, id: u64, mode: ImportMode) -> Result<()> {
        let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
        let mode_str = mode.as_str().to_owned();
        self.write(async |conn| {
            let changed = conn
                .execute(
                    "UPDATE watch_roots SET import_mode = ? WHERE id = ?",
                    (mode_str, id_i64),
                )
                .await?;
            if changed == 0 {
                return Err(Error::NotFound);
            }
            Ok(())
        })
        .await
    }

    pub async fn set_destination(&self, id: u64, destination: Option<&Path>) -> Result<()> {
        let root = self.get_root(id).await?;
        let dest_str = if let Some(dest) = destination {
            let validated = validate_processed_dir(dest)?;
            ensure_no_destination_loop(&root.path, &validated)?;
            Some(path_to_string(&validated)?)
        } else {
            None
        };
        let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
        self.write(async |conn| {
            let changed = conn
                .execute(
                    "UPDATE watch_roots SET destination_dir = ? WHERE id = ?",
                    (dest_str, id_i64),
                )
                .await?;
            if changed == 0 {
                return Err(Error::NotFound);
            }
            Ok(())
        })
        .await
    }

    pub async fn scan_root_by_id<C: Clock, I: JobImporter>(
        &self,
        id: u64,
        clock: &C,
        importer: &mut I,
    ) -> Result<ScanReport> {
        let root = self.get_root(id).await?;
        let mut report = ScanReport::default();
        self.scan_root(&root, clock.now(), importer, &mut report)
            .await?;
        Ok(report)
    }

    pub async fn record_staged_destination(
        &self,
        url: &str,
        root_id: u64,
        destination_dir: Option<&Path>,
        package_name: Option<&str>,
        priority: Option<i32>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let root_i64 = i64::try_from(root_id).map_err(|_| Error::Corrupt)?;
        let dest_str = destination_dir.map(path_to_string).transpose()?;
        let pkg_owned = package_name.map(ToOwned::to_owned);
        let prio_i64 = priority.map(i64::from);
        let url_owned = url.to_owned();
        let now_str = now.to_rfc3339();
        self.write(async |conn| {
            conn.execute(
                "INSERT INTO watch_staged_destinations (\
                    url, root_id, destination_dir, package_name, priority, created_at\
                ) VALUES (?, ?, ?, ?, ?, ?) \
                ON CONFLICT(url) DO UPDATE SET \
                    root_id = excluded.root_id, \
                    destination_dir = excluded.destination_dir, \
                    package_name = excluded.package_name, \
                    priority = excluded.priority, \
                    created_at = excluded.created_at",
                (url_owned, root_i64, dest_str, pkg_owned, prio_i64, now_str),
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn staged_destination(&self, url: &str) -> Result<Option<StagedDestination>> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT url, root_id, destination_dir, package_name, priority, created_at \
                 FROM watch_staged_destinations WHERE url = ?",
                [url.to_owned()],
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let priority = match row.get_value(4)? {
            Value::Null => None,
            Value::Integer(v) => Some(i32::try_from(v).map_err(|_| Error::Corrupt)?),
            _ => return Err(Error::Corrupt),
        };
        Ok(Some(StagedDestination {
            url: read_text(&row, 0)?,
            root_id: read_u64(&row, 1)?,
            destination_dir: read_opt_text(&row, 2)?.map(PathBuf::from),
            package_name: read_opt_text(&row, 3)?,
            priority,
            created_at: read_dt(&row, 5)?,
        }))
    }

    pub async fn clear_staged_destination(&self, url: &str) -> Result<()> {
        let url_owned = url.to_owned();
        self.write(async |conn| {
            conn.execute(
                "DELETE FROM watch_staged_destinations WHERE url = ?",
                [url_owned],
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn remove_root(&self, id: u64) -> Result<()> {
        let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
        self.write(async |conn| {
            let changed = conn
                .execute("DELETE FROM watch_roots WHERE id = ?", [id_i64])
                .await?;
            if changed == 0 {
                return Err(Error::NotFound);
            }
            Ok(())
        })
        .await
    }

    pub async fn imports(&self, root_id: Option<u64>) -> Result<Vec<ImportRecord>> {
        let conn = self.connect()?;
        let mut rows = if let Some(id) = root_id {
            let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
            conn.query(
                "SELECT id, root_id, source_path, content_sha256, status, imported_count, \
                 skipped_duplicates, unsupported_json, diagnostics, processed_path, created_at \
                 FROM watch_imports WHERE root_id = ? ORDER BY id",
                [id_i64],
            )
            .await?
        } else {
            conn.query(
                "SELECT id, root_id, source_path, content_sha256, status, imported_count, \
                 skipped_duplicates, unsupported_json, diagnostics, processed_path, created_at \
                 FROM watch_imports ORDER BY id",
                (),
            )
            .await?
        };
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(row_to_import(&row)?);
        }
        Ok(out)
    }

    pub async fn scan<C: Clock, I: JobImporter>(
        &self,
        clock: &C,
        importer: &mut I,
    ) -> Result<ScanReport> {
        let now = clock.now();
        let roots = self.list_roots().await?;
        let mut report = ScanReport::default();
        for root in roots {
            if !root.enabled {
                continue;
            }
            self.scan_root(&root, now, importer, &mut report).await?;
        }
        Ok(report)
    }

    async fn scan_root<I: JobImporter>(
        &self,
        root: &WatchRoot,
        now: DateTime<Utc>,
        importer: &mut I,
        report: &mut ScanReport,
    ) -> Result<()> {
        let Ok(root_meta) = fs::symlink_metadata(&root.path) else {
            return Ok(());
        };
        if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
            return Err(Error::SymlinkRejected);
        }
        let mut entries = collect_sorted_entries(&root.path)?;
        entries.sort();
        for path in entries {
            self.process_candidate(root, &path, now, importer, report)
                .await?;
        }
        Ok(())
    }

    async fn process_candidate<I: JobImporter>(
        &self,
        root: &WatchRoot,
        path: &Path,
        now: DateTime<Utc>,
        importer: &mut I,
        report: &mut ScanReport,
    ) -> Result<()> {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Ok(());
        };
        if is_ignored_temp_name(name) {
            return Ok(());
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            return Ok(());
        };
        if meta.file_type().is_symlink() {
            self.record_rejection_once(
                root.id,
                path,
                "symlink",
                Vec::new(),
                "rejected symlink entry inside watch root",
                now,
                report,
            )
            .await?;
            return Ok(());
        }
        if meta.is_dir() {
            return Ok(());
        }
        if !meta.is_file() {
            self.record_rejection_once(
                root.id,
                path,
                "special-file",
                Vec::new(),
                "rejected non-regular file inside watch root",
                now,
                report,
            )
            .await?;
            return Ok(());
        }
        let Some(format) = FileFormat::from_path(path) else {
            self.record_rejection_once(
                root.id,
                path,
                "unsupported-format",
                Vec::new(),
                "unsupported file extension; only .txt, .urls, .json, and .crawljob are accepted",
                now,
                report,
            )
            .await?;
            return Ok(());
        };
        if meta.len() == 0 {
            report.pending_stability += 1;
            return Ok(());
        }
        if meta.len() > root.max_file_bytes {
            let key = format!("oversized:{}", meta.len());
            self.record_rejection_once(
                root.id,
                path,
                &key,
                Vec::new(),
                &format!(
                    "file size {} exceeds limit of {} bytes",
                    meta.len(),
                    root.max_file_bytes
                ),
                now,
                report,
            )
            .await?;
            return Ok(());
        }
        let mtime_nanos = mtime_string(&meta);
        if !self
            .check_stable(path, meta.len(), &mtime_nanos, root.stability_secs, now)
            .await?
        {
            report.pending_stability += 1;
            return Ok(());
        }
        self.ingest_stable_file(root, path, format, now, importer, report)
            .await
    }

    async fn ingest_stable_file<I: JobImporter>(
        &self,
        root: &WatchRoot,
        path: &Path,
        format: FileFormat,
        now: DateTime<Utc>,
        importer: &mut I,
        report: &mut ScanReport,
    ) -> Result<()> {
        let bytes = read_bounded(path, root.max_file_bytes)?;
        let Some(bytes) = bytes else {
            self.record_rejection_once(
                root.id,
                path,
                "oversized-read",
                Vec::new(),
                "file grew beyond max_file_bytes during read",
                now,
                report,
            )
            .await?;
            return Ok(());
        };
        let sha256 = sha256_hex(&bytes);
        if let Some(existing_id) = self.find_imported_by_hash(&sha256).await? {
            report.deduplicated += 1;
            if let Some(proc_dir) = &root.processed_dir
                && let Ok(moved) = move_to_processed(path, proc_dir)
            {
                self.update_processed_path(existing_id, &moved).await?;
            }
            self.clear_observation(path).await?;
            return Ok(());
        }
        if self.has_rejected_hash(path, &sha256).await? {
            return Ok(());
        }
        let Ok(text) = std::str::from_utf8(&bytes) else {
            self.record_rejection_once(
                root.id,
                path,
                &sha256,
                Vec::new(),
                "file is not valid UTF-8",
                now,
                report,
            )
            .await?;
            return Ok(());
        };
        let parsed = match parse_content(format, text, root.max_entries) {
            Ok(p) => p,
            Err(err) => {
                self.record_rejection_once(
                    root.id,
                    path,
                    &sha256,
                    Vec::new(),
                    &err.to_string(),
                    now,
                    report,
                )
                .await?;
                return Ok(());
            }
        };
        match importer.import_jobs(root, path, &parsed.jobs).await {
            Ok(outcome) => {
                let mut record = self
                    .record_import(
                        root.id,
                        path,
                        &sha256,
                        ImportStatus::Imported,
                        &outcome,
                        parsed.unsupported,
                        now,
                    )
                    .await?;
                if let Some(proc_dir) = &root.processed_dir {
                    let moved = move_to_processed(path, proc_dir)?;
                    self.update_processed_path(record.id, &moved).await?;
                    record.processed_path = Some(moved);
                }
                self.clear_observation(path).await?;
                report.imported.push(record);
            }
            Err(err) => {
                self.record_rejection_once(
                    root.id,
                    path,
                    &sha256,
                    parsed.unsupported,
                    &err,
                    now,
                    report,
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn check_stable(
        &self,
        path: &Path,
        size: u64,
        mtime_nanos: &str,
        stability_secs: u64,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let key = path_to_string(path)?;
        let size_i64 = i64::try_from(size).map_err(|_| Error::InvalidLimits)?;
        let mtime_owned = mtime_nanos.to_owned();
        let now_str = now.to_rfc3339();
        let first_seen = self
            .write(async |conn| {
                let mut rows = conn
                    .query(
                        "SELECT size, mtime_nanos, first_seen_at FROM watch_observations \
                         WHERE file_path = ?",
                        [key.clone()],
                    )
                    .await?;
                if let Some(row) = rows.next().await? {
                    let prev_size = read_u64(&row, 0)?;
                    let prev_mtime = read_text(&row, 1)?;
                    if prev_size == size && prev_mtime == mtime_owned {
                        let first = read_dt(&row, 2)?;
                        conn.execute(
                            "UPDATE watch_observations SET last_seen_at = ? WHERE file_path = ?",
                            (now_str, key),
                        )
                        .await?;
                        return Ok(first);
                    }
                    conn.execute(
                        "UPDATE watch_observations SET size = ?, mtime_nanos = ?, \
                         first_seen_at = ?, last_seen_at = ? WHERE file_path = ?",
                        (size_i64, mtime_owned, now_str.clone(), now_str, key),
                    )
                    .await?;
                    return Ok(now);
                }
                conn.execute(
                    "INSERT INTO watch_observations (\
                        file_path, size, mtime_nanos, first_seen_at, last_seen_at\
                    ) VALUES (?, ?, ?, ?, ?)",
                    (key, size_i64, mtime_owned, now_str.clone(), now_str),
                )
                .await?;
                Ok(now)
            })
            .await?;
        let elapsed = (now - first_seen).num_seconds();
        Ok(u64::try_from(elapsed).is_ok_and(|secs| secs >= stability_secs))
    }

    async fn clear_observation(&self, path: &Path) -> Result<()> {
        let key = path_to_string(path)?;
        self.write(async |conn| {
            conn.execute("DELETE FROM watch_observations WHERE file_path = ?", [key])
                .await?;
            Ok(())
        })
        .await
    }

    async fn find_imported_by_hash(&self, sha256: &str) -> Result<Option<u64>> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id FROM watch_imports WHERE content_sha256 = ? AND status = 'imported' \
                 LIMIT 1",
                [sha256.to_owned()],
            )
            .await?;
        match rows.next().await? {
            Some(row) => Ok(Some(read_u64(&row, 0)?)),
            None => Ok(None),
        }
    }

    async fn has_rejected_hash(&self, path: &Path, sha256: &str) -> Result<bool> {
        let conn = self.connect()?;
        let source = path_to_string(path)?;
        let mut rows = conn
            .query(
                "SELECT id FROM watch_imports WHERE source_path = ? AND content_sha256 = ? \
                 AND status = 'rejected' LIMIT 1",
                (source, sha256.to_owned()),
            )
            .await?;
        Ok(rows.next().await?.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_rejection_once(
        &self,
        root_id: u64,
        path: &Path,
        sha256: &str,
        unsupported: Vec<UnsupportedOption>,
        diagnostics: &str,
        now: DateTime<Utc>,
        report: &mut ScanReport,
    ) -> Result<()> {
        if self.has_rejected_hash(path, sha256).await? {
            return Ok(());
        }
        let outcome = ImportOutcome {
            imported_count: 0,
            skipped_duplicates: 0,
            diagnostics: diagnostics.to_owned(),
        };
        let record = self
            .record_import(
                root_id,
                path,
                sha256,
                ImportStatus::Rejected,
                &outcome,
                unsupported,
                now,
            )
            .await?;
        report.rejected.push(record);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_import(
        &self,
        root_id: u64,
        source_path: &Path,
        sha256: &str,
        status: ImportStatus,
        outcome: &ImportOutcome,
        unsupported: Vec<UnsupportedOption>,
        now: DateTime<Utc>,
    ) -> Result<ImportRecord> {
        let root_i64 = i64::try_from(root_id).map_err(|_| Error::Corrupt)?;
        let source_str = path_to_string(source_path)?;
        let status_str = match status {
            ImportStatus::Imported => "imported",
            ImportStatus::Rejected => "rejected",
        };
        let imported_i64 = i64::try_from(outcome.imported_count).map_err(|_| Error::Corrupt)?;
        let skipped_i64 = i64::try_from(outcome.skipped_duplicates).map_err(|_| Error::Corrupt)?;
        let unsup_json = serde_json::to_string(&unsupported).map_err(|_| Error::Corrupt)?;
        let diag = outcome.diagnostics.clone();
        let sha_owned = sha256.to_owned();
        let now_str = now.to_rfc3339();
        let id = self
            .write(async |conn| {
                conn.execute(
                    "INSERT INTO watch_imports (\
                        root_id, source_path, content_sha256, status, imported_count, \
                        skipped_duplicates, unsupported_json, diagnostics, processed_path, \
                        created_at\
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)",
                    (
                        root_i64,
                        source_str.clone(),
                        sha_owned.clone(),
                        status_str,
                        imported_i64,
                        skipped_i64,
                        unsup_json,
                        diag.clone(),
                        now_str,
                    ),
                )
                .await?;
                let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
                let row = rows.next().await?.ok_or(Error::Corrupt)?;
                read_u64(&row, 0)
            })
            .await?;
        Ok(ImportRecord {
            id,
            root_id,
            source_path: source_path.to_path_buf(),
            content_sha256: sha_owned,
            status,
            imported_count: outcome.imported_count,
            skipped_duplicates: outcome.skipped_duplicates,
            unsupported,
            diagnostics: diag,
            processed_path: None,
            created_at: now,
        })
    }

    async fn update_processed_path(&self, import_id: u64, dest: &Path) -> Result<()> {
        let id_i64 = i64::try_from(import_id).map_err(|_| Error::Corrupt)?;
        let dest_str = path_to_string(dest)?;
        self.write(async |conn| {
            conn.execute(
                "UPDATE watch_imports SET processed_path = ? WHERE id = ?",
                (dest_str, id_i64),
            )
            .await?;
            Ok(())
        })
        .await
    }
}

async fn initialize(conn: &Connection) -> Result<()> {
    conn.execute(ROOTS_SQL, ()).await?;
    conn.execute(OBS_SQL, ()).await?;
    conn.execute(IMPORTS_SQL, ()).await?;
    conn.execute(STAGED_SQL, ()).await?;
    migrate_roots(conn).await?;
    Ok(())
}

async fn migrate_roots(conn: &Connection) -> Result<()> {
    let mut rows = conn.query("PRAGMA table_info(watch_roots)", ()).await?;
    let mut has_dest = false;
    let mut has_mode = false;
    while let Some(row) = rows.next().await? {
        let col = read_text(&row, 1)?;
        if col == "destination_dir" {
            has_dest = true;
        } else if col == "import_mode" {
            has_mode = true;
        }
    }
    if !has_dest {
        conn.execute(
            "ALTER TABLE watch_roots ADD COLUMN destination_dir TEXT",
            (),
        )
        .await?;
    }
    if !has_mode {
        conn.execute(
            "ALTER TABLE watch_roots ADD COLUMN import_mode TEXT NOT NULL DEFAULT 'direct_queue'",
            (),
        )
        .await?;
    }
    Ok(())
}

fn resolve_for_overlap(path: &Path) -> PathBuf {
    if let Ok(canon) = path.canonicalize() {
        return canon;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(canon_parent) = parent.canonicalize()
    {
        return canon_parent.join(name);
    }
    path.to_path_buf()
}

fn ensure_no_processed_loop(root: &Path, processed: &Path) -> Result<()> {
    let r = resolve_for_overlap(root);
    let p = resolve_for_overlap(processed);
    if r == p || r.starts_with(&p) {
        return Err(Error::SelfLoopRejected);
    }
    Ok(())
}

fn ensure_no_destination_loop(root: &Path, destination: &Path) -> Result<()> {
    let r = resolve_for_overlap(root);
    let d = resolve_for_overlap(destination);
    if r == d || d.starts_with(&r) || r.starts_with(&d) {
        return Err(Error::SelfLoopRejected);
    }
    Ok(())
}

fn validate_explicit_dir(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Error::InvalidPath);
    }
    let meta = fs::symlink_metadata(path).map_err(|_| Error::InvalidPath)?;
    if meta.file_type().is_symlink() {
        return Err(Error::SymlinkRejected);
    }
    if !meta.is_dir() {
        return Err(Error::InvalidPath);
    }
    path.canonicalize().map_err(|_| Error::InvalidPath)
}

fn validate_processed_dir(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Error::InvalidPath);
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(Error::SymlinkRejected);
        }
        if !meta.is_dir() {
            return Err(Error::InvalidPath);
        }
    }
    Ok(path.to_path_buf())
}

fn collect_sorted_entries(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| Error::Io(e.to_string()))? {
        let entry = entry.map_err(|e| Error::Io(e.to_string()))?;
        out.push(entry.path());
    }
    Ok(out)
}

fn is_ignored_temp_name(name: &str) -> bool {
    if name.starts_with('.') || name.ends_with('~') {
        return true;
    }
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("tmp")
                || ext.eq_ignore_ascii_case("part")
                || ext.eq_ignore_ascii_case("crdownload")
                || ext.eq_ignore_ascii_case("partial")
        })
}

fn mtime_string(meta: &fs::Metadata) -> String {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or_else(|| "0".to_owned(), |d| d.as_nanos().to_string())
}

fn read_bounded(path: &Path, max_bytes: u64) -> Result<Option<Vec<u8>>> {
    let file = File::open(path).map_err(|e| Error::Io(e.to_string()))?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| Error::Io(e.to_string()))?;
    if buf.len() as u64 > max_bytes {
        return Ok(None);
    }
    Ok(Some(buf))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn move_to_processed(source: &Path, processed_dir: &Path) -> Result<PathBuf> {
    if let Ok(meta) = fs::symlink_metadata(processed_dir)
        && (meta.file_type().is_symlink() || !meta.is_dir())
    {
        return Err(Error::SymlinkRejected);
    }
    fs::create_dir_all(processed_dir).map_err(|e| Error::Io(e.to_string()))?;
    let file_name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::InvalidPath)?;
    let mut candidate = processed_dir.join(file_name);
    let mut suffix = 1_u32;
    while fs::symlink_metadata(&candidate).is_ok() {
        candidate = processed_dir.join(format!("{file_name}.{suffix}"));
        suffix = suffix.saturating_add(1);
    }
    fs::rename(source, &candidate).map_err(|e| Error::Io(e.to_string()))?;
    Ok(candidate)
}

fn local_db_name(path: &Path) -> Result<String> {
    if path.as_os_str().is_empty() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Error::InvalidPath);
    }
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::InvalidPath)?;
    if name == ":memory:" || name.starts_with("file:") {
        return Err(Error::InvalidPath);
    }
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or(Error::InvalidPath)
}

fn path_to_string(path: &Path) -> Result<String> {
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or(Error::InvalidPath)
}

fn read_u64(row: &Row, idx: usize) -> Result<u64> {
    match row.get_value(idx)? {
        Value::Integer(v) => u64::try_from(v).map_err(|_| Error::Corrupt),
        _ => Err(Error::Corrupt),
    }
}

fn read_text(row: &Row, idx: usize) -> Result<String> {
    match row.get_value(idx)? {
        Value::Text(s) => Ok(s),
        _ => Err(Error::Corrupt),
    }
}

fn read_opt_text(row: &Row, idx: usize) -> Result<Option<String>> {
    match row.get_value(idx)? {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s)),
        _ => Err(Error::Corrupt),
    }
}

fn read_dt(row: &Row, idx: usize) -> Result<DateTime<Utc>> {
    let raw = read_text(row, idx)?;
    DateTime::parse_from_rfc3339(&raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|_| Error::Corrupt)
}

fn row_to_root(row: &Row) -> Result<WatchRoot> {
    let enabled = match row.get_value(2)? {
        Value::Integer(0) => false,
        Value::Integer(1) => true,
        _ => return Err(Error::Corrupt),
    };
    let import_mode = ImportMode::parse_name(&read_text(row, 5)?).ok_or(Error::Corrupt)?;
    Ok(WatchRoot {
        id: read_u64(row, 0)?,
        path: PathBuf::from(read_text(row, 1)?),
        enabled,
        processed_dir: read_opt_text(row, 3)?.map(PathBuf::from),
        destination_dir: read_opt_text(row, 4)?.map(PathBuf::from),
        import_mode,
        stability_secs: read_u64(row, 6)?,
        max_file_bytes: read_u64(row, 7)?,
        max_entries: usize::try_from(read_u64(row, 8)?).map_err(|_| Error::Corrupt)?,
        created_at: read_dt(row, 9)?,
    })
}

fn row_to_import(row: &Row) -> Result<ImportRecord> {
    let status = match read_text(row, 4)?.as_str() {
        "imported" => ImportStatus::Imported,
        "rejected" => ImportStatus::Rejected,
        _ => return Err(Error::Corrupt),
    };
    let unsupported = serde_json::from_str(&read_text(row, 7)?).map_err(|_| Error::Corrupt)?;
    Ok(ImportRecord {
        id: read_u64(row, 0)?,
        root_id: read_u64(row, 1)?,
        source_path: PathBuf::from(read_text(row, 2)?),
        content_sha256: read_text(row, 3)?,
        status,
        imported_count: usize::try_from(read_u64(row, 5)?).map_err(|_| Error::Corrupt)?,
        skipped_duplicates: usize::try_from(read_u64(row, 6)?).map_err(|_| Error::Corrupt)?,
        unsupported,
        diagnostics: read_text(row, 8)?,
        processed_path: read_opt_text(row, 9)?.map(PathBuf::from),
        created_at: read_dt(row, 10)?,
    })
}
