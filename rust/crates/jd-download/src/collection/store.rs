use crate::{
    catalog::Catalog,
    collection::{
        CollectedLink, CollectionError, DuplicateStatus, ExtractionPref, MediaPreset,
        OverrideField, Priority,
        clipboard::CollectionPrefs,
        conditions::ConditionExplanation,
        engine::{
            FilterDecision, Pass, RuleApplication, RuleEngine, group_package_name,
            resolve_dynamic_folder,
        },
        extract_extension,
        rules::{RuleSet, default_templates},
        validate_safe_filename, validate_safe_folder,
    },
    packages::{Package, Packages},
};
use std::{
    collections::{BTreeMap, HashSet},
    fmt, fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

pub const CURRENT_SCHEMA_VERSION: u32 = 2;

const META_TABLE: &str =
    "CREATE TABLE IF NOT EXISTS grabber_meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT";
const PACKAGES_TABLE: &str = "CREATE TABLE IF NOT EXISTS grabber_packages (\
    id INTEGER PRIMARY KEY, \
    name TEXT NOT NULL UNIQUE, \
    folder TEXT NOT NULL, \
    priority INTEGER NOT NULL, \
    extraction TEXT NOT NULL, \
    comment TEXT NOT NULL, \
    overrides_json TEXT NOT NULL) STRICT";
const LINKS_TABLE: &str = "CREATE TABLE IF NOT EXISTS grabber_links (\
    id INTEGER PRIMARY KEY, \
    package_id INTEGER NOT NULL, \
    dedupe_key TEXT NOT NULL, \
    link_json TEXT NOT NULL, \
    trace_json TEXT NOT NULL, \
    created_ms INTEGER NOT NULL) STRICT";
const LINKS_DEDUPE_IDX: &str =
    "CREATE INDEX IF NOT EXISTS grabber_links_dedupe ON grabber_links (dedupe_key)";
const FILTERED_TABLE: &str = "CREATE TABLE IF NOT EXISTS grabber_filtered (\
    id INTEGER PRIMARY KEY, \
    rule_id TEXT NOT NULL, \
    rule_name TEXT NOT NULL, \
    reason TEXT NOT NULL, \
    checks_json TEXT NOT NULL, \
    link_json TEXT NOT NULL, \
    created_ms INTEGER NOT NULL) STRICT";
const RULES_TABLE: &str = "CREATE TABLE IF NOT EXISTS grabber_rules (\
    id INTEGER PRIMARY KEY CHECK (id = 1), \
    rules_json TEXT NOT NULL) STRICT";
const PREFS_TABLE: &str = "CREATE TABLE IF NOT EXISTS grabber_prefs (\
    id INTEGER PRIMARY KEY CHECK (id = 1), \
    prefs_json TEXT NOT NULL) STRICT";

#[derive(Debug)]
pub enum StoreError {
    InvalidPath,
    UnsupportedSchema(u32),
    Corrupt(String),
    Database(String),
    Collection(CollectionError),
    Io(String),
    Promotion(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => f.write_str("invalid grabber database path"),
            Self::UnsupportedSchema(v) => write!(f, "unsupported grabber schema version: {v}"),
            Self::Corrupt(msg) => write!(f, "corrupt grabber store: {msg}"),
            Self::Database(msg) => write!(f, "grabber database error: {msg}"),
            Self::Collection(err) => err.fmt(f),
            Self::Io(msg) => write!(f, "grabber storage I/O error: {msg}"),
            Self::Promotion(msg) => write!(f, "promotion handoff error: {msg}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<turso::Error> for StoreError {
    fn from(err: turso::Error) -> Self {
        Self::Database(err.to_string())
    }
}

impl From<CollectionError> for StoreError {
    fn from(err: CollectionError) -> Self {
        Self::Collection(err)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredPackage {
    pub id: u64,
    pub name: String,
    pub folder: String,
    pub priority: Priority,
    pub extraction: ExtractionPref,
    pub comment: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredLink {
    pub id: u64,
    pub package_id: u64,
    pub package_name: String,
    pub link: CollectedLink,
    pub trace: Vec<RuleApplication>,
    pub created_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilteredEntry {
    pub id: u64,
    pub rule_id: String,
    pub rule_name: String,
    pub reason: String,
    pub checks: Vec<ConditionExplanation>,
    pub link: CollectedLink,
    pub created_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BulkEdit {
    pub package_name: Option<String>,
    pub folder: Option<String>,
    pub filename: Option<String>,
    pub priority: Option<Priority>,
    pub enabled: Option<bool>,
    pub extraction: Option<ExtractionPref>,
    pub comment: Option<String>,
    pub media_preset: Option<MediaPreset>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IngestReport {
    pub added_ids: Vec<u64>,
    pub filtered_ids: Vec<u64>,
    pub suppressed_duplicates: usize,
    pub rejected_mandatory: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DuplicateScope {
    pub queue_keys: HashSet<String>,
    pub history_keys: HashSet<String>,
}

impl DuplicateScope {
    pub async fn from_catalog(catalog: &Catalog) -> Result<Self, StoreError> {
        let mut scope = Self::default();
        let history_ids: HashSet<u64> = catalog
            .history()
            .await
            .map_err(|e| StoreError::Promotion(e.to_string()))?
            .into_iter()
            .map(|entry| entry.id.0)
            .collect();
        let jobs = catalog
            .list()
            .await
            .map_err(|e| StoreError::Promotion(e.to_string()))?;
        for job in jobs {
            if let Ok(parsed) = reqwest::Url::parse(&job.url)
                && let Ok(link) =
                    CollectedLink::from_url(&parsed, crate::collection::LinkOrigin::Manual)
            {
                let key = link.dedupe_key();
                if history_ids.contains(&job.id.0) {
                    scope.history_keys.insert(key);
                } else {
                    scope.queue_keys.insert(key);
                }
            }
        }
        Ok(scope)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PromotionReport {
    pub promoted_jobs: Vec<u64>,
    pub skipped_disabled: usize,
    pub skipped_unsafe: usize,
}

#[derive(Clone)]
pub struct GrabberStore {
    db: Database,
    path: PathBuf,
}

impl GrabberStore {
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let name = validate_db_path(path)?;
        let db = Builder::new_local(&name).build().await?;
        let store = Self {
            db,
            path: path.to_path_buf(),
        };
        store.migrate().await?;
        Ok(store)
    }

    pub async fn open_or_recover(path: &Path) -> Result<(Self, bool), StoreError> {
        if let Ok(store) = Self::open(path).await {
            Ok((store, false))
        } else {
            if path.exists() {
                let quarantine = path.with_extension("corrupt.bak");
                fs::rename(path, &quarantine).map_err(|e| StoreError::Io(e.to_string()))?;
            }
            let store = Self::open(path).await?;
            Ok((store, true))
        }
    }

    pub async fn backup_to(&self, backup_path: &Path) -> Result<(), StoreError> {
        let conn = self.connect()?;
        let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", ()).await;
        fs::copy(&self.path, backup_path).map_err(|e| StoreError::Io(e.to_string()))?;
        Ok(())
    }

    pub async fn restore_from_backup(
        target_path: &Path,
        backup_path: &Path,
    ) -> Result<Self, StoreError> {
        fs::copy(backup_path, target_path).map_err(|e| StoreError::Io(e.to_string()))?;
        Self::open(target_path).await
    }

    fn connect(&self) -> Result<Connection, StoreError> {
        let conn = self.db.connect()?;
        conn.busy_timeout(Duration::from_secs(2))?;
        Ok(conn)
    }

    async fn migrate(&self) -> Result<(), StoreError> {
        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        tx.execute(META_TABLE, ()).await?;
        let version = read_schema_version(&tx).await?;
        if version > CURRENT_SCHEMA_VERSION {
            tx.finish().await?;
            return Err(StoreError::UnsupportedSchema(version));
        }
        tx.execute(PACKAGES_TABLE, ()).await?;
        tx.execute(LINKS_TABLE, ()).await?;
        tx.execute(LINKS_DEDUPE_IDX, ()).await?;
        tx.execute(FILTERED_TABLE, ()).await?;
        tx.execute(RULES_TABLE, ()).await?;
        tx.execute(PREFS_TABLE, ()).await?;
        if version < CURRENT_SCHEMA_VERSION {
            let default_rules = serde_json::to_string(&default_templates())
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            tx.execute(
                "INSERT INTO grabber_rules (id, rules_json) VALUES (1, ?) ON CONFLICT(id) DO NOTHING",
                [default_rules.as_str()],
            )
            .await?;
            let default_prefs = serde_json::to_string(&CollectionPrefs::default())
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            tx.execute(
                "INSERT INTO grabber_prefs (id, prefs_json) VALUES (1, ?) ON CONFLICT(id) DO NOTHING",
                [default_prefs.as_str()],
            )
            .await?;
            tx.execute(
                "INSERT INTO grabber_meta (key, value) VALUES ('schema_version', ?) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [CURRENT_SCHEMA_VERSION.to_string()],
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn schema_version(&self) -> Result<u32, StoreError> {
        let conn = self.connect()?;
        read_schema_version(&conn).await
    }

    pub async fn load_rules(&self) -> Result<RuleSet, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query("SELECT rules_json FROM grabber_rules WHERE id = 1", ())
            .await?;
        if let Some(row) = rows.next().await? {
            let json = row.get::<String>(0)?;
            serde_json::from_str(&json).map_err(|e| StoreError::Corrupt(e.to_string()))
        } else {
            Ok(default_templates())
        }
    }

    pub async fn save_rules(&self, rules: &RuleSet) -> Result<(), StoreError> {
        RuleEngine::compile(rules)?;
        let json = serde_json::to_string(rules).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO grabber_rules (id, rules_json) VALUES (1, ?) \
             ON CONFLICT(id) DO UPDATE SET rules_json = excluded.rules_json",
            [json.as_str()],
        )
        .await?;
        Ok(())
    }

    pub async fn load_prefs(&self) -> Result<CollectionPrefs, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query("SELECT prefs_json FROM grabber_prefs WHERE id = 1", ())
            .await?;
        if let Some(row) = rows.next().await? {
            let json = row.get::<String>(0)?;
            serde_json::from_str(&json).map_err(|e| StoreError::Corrupt(e.to_string()))
        } else {
            Ok(CollectionPrefs::default())
        }
    }

    pub async fn save_prefs(&self, prefs: &CollectionPrefs) -> Result<(), StoreError> {
        let json = serde_json::to_string(prefs).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO grabber_prefs (id, prefs_json) VALUES (1, ?) \
             ON CONFLICT(id) DO UPDATE SET prefs_json = excluded.prefs_json",
            [json.as_str()],
        )
        .await?;
        Ok(())
    }

    pub async fn ingest_batch(
        &self,
        links: Vec<CollectedLink>,
        pass: Pass,
        scope: &DuplicateScope,
        add_again: bool,
    ) -> Result<IngestReport, StoreError> {
        let rules = self.load_rules().await?;
        let prefs = self.load_prefs().await?;
        let engine = RuleEngine::compile(&rules)?;
        let mut report = IngestReport::default();

        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let mut inbox_keys = load_inbox_keys(&tx).await?;
        let now = now_epoch_ms();

        for mut link in links {
            if RuleEngine::check_mandatory_safety(&link).is_some() {
                report.rejected_mandatory += 1;
                continue;
            }
            let dedupe_key = link.dedupe_key();
            let dup = detect_duplicate(&dedupe_key, &inbox_keys, scope);
            link.duplicate = dup;
            if dup != DuplicateStatus::None && !add_again {
                report.suppressed_duplicates += 1;
                continue;
            }
            let decision = match pass {
                Pass::ByUrl => engine.drop_by_url(&link),
                Pass::ByFile => engine.drop_by_file(&link),
            };
            match decision {
                FilterDecision::RejectedMandatory { .. } => {
                    report.rejected_mandatory += 1;
                }
                FilterDecision::Filtered {
                    rule_id,
                    rule_name,
                    checks,
                } => {
                    let id = insert_filtered(
                        &tx,
                        &rule_id,
                        &rule_name,
                        &format!("Matched deny filter '{rule_name}'"),
                        &checks,
                        &link,
                        now,
                        prefs.max_filtered_entries.max(1),
                    )
                    .await?;
                    report.filtered_ids.push(id);
                }
                FilterDecision::Allowed => {
                    let trace = match pass {
                        Pass::ByUrl => engine.run_by_url(&mut link),
                        Pass::ByFile => engine.run_by_file(&mut link),
                    };
                    let pkg_name = group_package_name(&link);
                    let folder = link.download_folder.as_deref().unwrap_or("");
                    let pkg_id = ensure_package(&tx, &pkg_name, folder, link.priority).await?;
                    let id = insert_link(&tx, pkg_id, &dedupe_key, &link, &trace, now).await?;
                    inbox_keys.insert(dedupe_key);
                    report.added_ids.push(id);
                }
            }
        }
        tx.commit().await?;
        Ok(report)
    }

    pub async fn list_packages(&self) -> Result<Vec<StoredPackage>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, name, folder, priority, extraction, comment \
                 FROM grabber_packages ORDER BY priority DESC, id ASC",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let id = u64::try_from(row.get::<i64>(0)?)
                .map_err(|_| StoreError::Corrupt("negative package id".into()))?;
            let extraction: ExtractionPref = serde_json::from_str(&row.get::<String>(4)?)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            let priority = Priority::from_i32(
                i32::try_from(row.get::<i64>(3)?)
                    .map_err(|_| StoreError::Corrupt("priority out of range".into()))?,
            );
            out.push(StoredPackage {
                id,
                name: row.get::<String>(1)?,
                folder: row.get::<String>(2)?,
                priority,
                extraction,
                comment: row.get::<String>(5)?,
            });
        }
        Ok(out)
    }

    pub async fn list_links(&self) -> Result<Vec<StoredLink>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT l.id, l.package_id, p.name, l.link_json, l.trace_json, l.created_ms \
                 FROM grabber_links l \
                 JOIN grabber_packages p ON p.id = l.package_id \
                 ORDER BY p.priority DESC, p.id ASC, l.id ASC",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let id = u64::try_from(row.get::<i64>(0)?)
                .map_err(|_| StoreError::Corrupt("negative link id".into()))?;
            let package_id = u64::try_from(row.get::<i64>(1)?)
                .map_err(|_| StoreError::Corrupt("negative package id".into()))?;
            let package_name = row.get::<String>(2)?;
            let link: CollectedLink = serde_json::from_str(&row.get::<String>(3)?)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            let trace: Vec<RuleApplication> = serde_json::from_str(&row.get::<String>(4)?)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            let created_ms = u64::try_from(row.get::<i64>(5)?)
                .map_err(|_| StoreError::Corrupt("negative timestamp".into()))?;
            out.push(StoredLink {
                id,
                package_id,
                package_name,
                link,
                trace,
                created_ms,
            });
        }
        Ok(out)
    }

    pub async fn list_filtered(&self) -> Result<Vec<FilteredEntry>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, rule_id, rule_name, reason, checks_json, link_json, created_ms \
                 FROM grabber_filtered ORDER BY id DESC",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let id = u64::try_from(row.get::<i64>(0)?)
                .map_err(|_| StoreError::Corrupt("negative filtered id".into()))?;
            let checks: Vec<ConditionExplanation> = serde_json::from_str(&row.get::<String>(4)?)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            let link: CollectedLink = serde_json::from_str(&row.get::<String>(5)?)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            let created_ms = u64::try_from(row.get::<i64>(6)?)
                .map_err(|_| StoreError::Corrupt("negative timestamp".into()))?;
            out.push(FilteredEntry {
                id,
                rule_id: row.get::<String>(1)?,
                rule_name: row.get::<String>(2)?,
                reason: row.get::<String>(3)?,
                checks,
                link,
                created_ms,
            });
        }
        Ok(out)
    }

    pub async fn restore_filtered(&self, ids: &[u64]) -> Result<IngestReport, StoreError> {
        let entries = self.list_filtered().await?;
        let wanted: HashSet<u64> = ids.iter().copied().collect();
        let mut to_restore = Vec::new();
        let mut restored_filtered_ids = Vec::new();
        for mut entry in entries {
            if wanted.contains(&entry.id) {
                entry.link.restored_bypass_filter = Some(entry.rule_id);
                to_restore.push(entry.link);
                restored_filtered_ids.push(entry.id);
            }
        }
        if restored_filtered_ids.is_empty() {
            return Ok(IngestReport::default());
        }
        {
            let mut conn = self.connect()?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .await?;
            for fid in restored_filtered_ids {
                let fid_i64 = i64::try_from(fid).map_err(|_| StoreError::Corrupt("id".into()))?;
                tx.execute("DELETE FROM grabber_filtered WHERE id = ?", [fid_i64])
                    .await?;
            }
            tx.commit().await?;
        }
        self.ingest_batch(to_restore, Pass::ByFile, &DuplicateScope::default(), true)
            .await
    }

    pub async fn restore_all_filtered(&self) -> Result<IngestReport, StoreError> {
        let ids: Vec<u64> = self
            .list_filtered()
            .await?
            .into_iter()
            .map(|e| e.id)
            .collect();
        self.restore_filtered(&ids).await
    }

    pub async fn clear_filtered(&self) -> Result<usize, StoreError> {
        let conn = self.connect()?;
        let changed = conn.execute("DELETE FROM grabber_filtered", ()).await?;
        Ok(usize::try_from(changed).unwrap_or(0))
    }

    pub async fn bulk_edit(&self, ids: &[u64], edit: &BulkEdit) -> Result<usize, StoreError> {
        if let Some(folder) = &edit.folder {
            validate_safe_folder(folder)?;
        }
        if let Some(name) = &edit.filename {
            validate_safe_filename(name)?;
        }
        let all = self.list_links().await?;
        let wanted: HashSet<u64> = ids.iter().copied().collect();
        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let mut updated = 0usize;
        for mut item in all {
            if !wanted.contains(&item.id) {
                continue;
            }
            apply_bulk_edit(&mut item.link, edit);
            let pkg_name = group_package_name(&item.link);
            let folder = item.link.download_folder.as_deref().unwrap_or("");
            let pkg_id = ensure_package(&tx, &pkg_name, folder, item.link.priority).await?;
            let link_json = serde_json::to_string(&item.link)
                .map_err(|e| StoreError::Corrupt(e.to_string()))?;
            let id_i64 = i64::try_from(item.id).map_err(|_| StoreError::Corrupt("id".into()))?;
            let pkg_i64 =
                i64::try_from(pkg_id).map_err(|_| StoreError::Corrupt("pkg_id".into()))?;
            tx.execute(
                "UPDATE grabber_links SET package_id = ?, link_json = ? WHERE id = ?",
                (pkg_i64, link_json.as_str(), id_i64),
            )
            .await?;
            updated += 1;
        }
        cleanup_empty_packages(&tx).await?;
        tx.commit().await?;
        Ok(updated)
    }

    pub async fn remove_links(&self, ids: &[u64]) -> Result<usize, StoreError> {
        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let mut removed = 0usize;
        for &id in ids {
            let id_i64 = i64::try_from(id).map_err(|_| StoreError::Corrupt("id".into()))?;
            let n = tx
                .execute("DELETE FROM grabber_links WHERE id = ?", [id_i64])
                .await?;
            removed += usize::try_from(n).unwrap_or(0);
        }
        cleanup_empty_packages(&tx).await?;
        tx.commit().await?;
        Ok(removed)
    }

    pub async fn promote_selected(
        &self,
        ids: &[u64],
        catalog: &Catalog,
        packages: &Packages,
        default_dir: &Path,
    ) -> Result<PromotionReport, StoreError> {
        let all = self.list_links().await?;
        let wanted: HashSet<u64> = ids.iter().copied().collect();
        let existing_pkgs: HashSet<String> = packages
            .list()
            .await
            .map_err(|e| StoreError::Promotion(e.to_string()))?
            .into_iter()
            .map(|p| p.name)
            .collect();
        let mut known_pkgs = existing_pkgs;
        let mut report = PromotionReport::default();
        let mut promoted_link_ids = Vec::new();

        for item in all {
            if !wanted.contains(&item.id) {
                continue;
            }
            if !item.link.enabled {
                report.skipped_disabled += 1;
                continue;
            }
            if RuleEngine::check_mandatory_safety(&item.link).is_some() {
                report.skipped_unsafe += 1;
                continue;
            }
            let pkg_name = item.package_name.clone();
            let folder = resolve_target_folder(&item.link, &pkg_name, default_dir)?;
            let filename = item
                .link
                .filename
                .clone()
                .unwrap_or_else(|| format!("download_{}.bin", item.id));
            validate_safe_filename(&filename)?;
            let output_path = folder.join(&filename);

            if !known_pkgs.contains(&pkg_name) {
                let pkg = Package {
                    name: pkg_name.clone(),
                    folder: folder.clone(),
                    priority: item.link.priority.as_i32(),
                };
                if packages.add(&pkg).await.is_ok() {
                    known_pkgs.insert(pkg_name.clone());
                }
            }
            let job = catalog
                .add(&item.link.sanitized_url, &output_path, None)
                .await
                .map_err(|e| StoreError::Promotion(e.to_string()))?;
            if known_pkgs.contains(&pkg_name) {
                packages
                    .bind(job.id, &pkg_name)
                    .await
                    .map_err(|e| StoreError::Promotion(e.to_string()))?;
            }
            report.promoted_jobs.push(job.id.0);
            promoted_link_ids.push(item.id);
        }
        if !promoted_link_ids.is_empty() {
            self.remove_links(&promoted_link_ids).await?;
        }
        Ok(report)
    }

    pub async fn grouped_view(&self) -> Result<BTreeMap<String, Vec<StoredLink>>, StoreError> {
        let links = self.list_links().await?;
        let mut grouped: BTreeMap<String, Vec<StoredLink>> = BTreeMap::new();
        for link in links {
            grouped
                .entry(link.package_name.clone())
                .or_default()
                .push(link);
        }
        Ok(grouped)
    }
}

fn resolve_target_folder(
    link: &CollectedLink,
    pkg_name: &str,
    default_dir: &Path,
) -> Result<PathBuf, StoreError> {
    if let Some(raw) = &link.download_folder
        && !raw.trim().is_empty()
    {
        let resolved = resolve_dynamic_folder(raw, pkg_name)?;
        let path = PathBuf::from(&resolved);
        if path.is_absolute() {
            return Ok(path);
        }
        return Ok(default_dir.join(path));
    }
    Ok(default_dir.to_path_buf())
}

fn apply_bulk_edit(link: &mut CollectedLink, edit: &BulkEdit) {
    if let Some(pkg) = &edit.package_name {
        link.package_name = Some(pkg.clone());
        link.overrides.mark(OverrideField::PackageName);
    }
    if let Some(folder) = &edit.folder {
        link.download_folder = Some(folder.clone());
        link.overrides.mark(OverrideField::Folder);
    }
    if let Some(name) = &edit.filename {
        link.filename = Some(name.clone());
        link.extension = extract_extension(name);
        link.overrides.mark(OverrideField::Filename);
    }
    if let Some(priority) = edit.priority {
        link.priority = priority;
        link.overrides.mark(OverrideField::Priority);
    }
    if let Some(enabled) = edit.enabled {
        link.enabled = enabled;
        link.overrides.mark(OverrideField::Enabled);
    }
    if let Some(extraction) = edit.extraction {
        link.extraction = extraction;
        link.overrides.mark(OverrideField::Extraction);
    }
    if let Some(comment) = &edit.comment {
        link.comment = Some(comment.clone());
        link.overrides.mark(OverrideField::Comment);
    }
    if let Some(preset) = &edit.media_preset {
        link.media_preset = Some(preset.clone());
        link.overrides.mark(OverrideField::MediaPreset);
    }
}

fn detect_duplicate(
    key: &str,
    inbox_keys: &HashSet<String>,
    scope: &DuplicateScope,
) -> DuplicateStatus {
    if inbox_keys.contains(key) {
        DuplicateStatus::InInbox
    } else if scope.queue_keys.contains(key) {
        DuplicateStatus::InQueue
    } else if scope.history_keys.contains(key) {
        DuplicateStatus::InHistory
    } else {
        DuplicateStatus::None
    }
}

async fn read_schema_version(conn: &Connection) -> Result<u32, StoreError> {
    let mut rows = conn
        .query(
            "SELECT value FROM grabber_meta WHERE key = 'schema_version'",
            (),
        )
        .await?;
    if let Some(row) = rows.next().await? {
        let raw = row.get::<String>(0)?;
        raw.parse::<u32>()
            .map_err(|_| StoreError::Corrupt("invalid schema_version".into()))
    } else {
        Ok(0)
    }
}

async fn load_inbox_keys(conn: &Connection) -> Result<HashSet<String>, StoreError> {
    let mut rows = conn
        .query("SELECT dedupe_key FROM grabber_links", ())
        .await?;
    let mut keys = HashSet::new();
    while let Some(row) = rows.next().await? {
        keys.insert(row.get::<String>(0)?);
    }
    Ok(keys)
}

async fn ensure_package(
    conn: &Connection,
    name: &str,
    folder: &str,
    priority: Priority,
) -> Result<u64, StoreError> {
    let mut rows = conn
        .query("SELECT id FROM grabber_packages WHERE name = ?", [name])
        .await?;
    if let Some(row) = rows.next().await? {
        return u64::try_from(row.get::<i64>(0)?)
            .map_err(|_| StoreError::Corrupt("negative package id".into()));
    }
    let extraction_json = serde_json::to_string(&ExtractionPref::Inherit)
        .map_err(|e| StoreError::Corrupt(e.to_string()))?;
    conn.execute(
        "INSERT INTO grabber_packages (name, folder, priority, extraction, comment, overrides_json) \
         VALUES (?, ?, ?, ?, '', '{}')",
        (
            name,
            folder,
            i64::from(priority.as_i32()),
            extraction_json.as_str(),
        ),
    )
    .await?;
    let mut rows = conn
        .query("SELECT id FROM grabber_packages WHERE name = ?", [name])
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| StoreError::Corrupt("inserted package missing".into()))?;
    u64::try_from(row.get::<i64>(0)?).map_err(|_| StoreError::Corrupt("negative package id".into()))
}

async fn insert_link(
    conn: &Connection,
    package_id: u64,
    dedupe_key: &str,
    link: &CollectedLink,
    trace: &[RuleApplication],
    now_ms: u64,
) -> Result<u64, StoreError> {
    let link_json = serde_json::to_string(link).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    let trace_json =
        serde_json::to_string(trace).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    let pkg_i64 = i64::try_from(package_id).map_err(|_| StoreError::Corrupt("pkg_id".into()))?;
    let now_i64 = i64::try_from(now_ms).unwrap_or(i64::MAX);
    conn.execute(
        "INSERT INTO grabber_links (package_id, dedupe_key, link_json, trace_json, created_ms) \
         VALUES (?, ?, ?, ?, ?)",
        (
            pkg_i64,
            dedupe_key,
            link_json.as_str(),
            trace_json.as_str(),
            now_i64,
        ),
    )
    .await?;
    let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| StoreError::Corrupt("missing rowid".into()))?;
    u64::try_from(row.get::<i64>(0)?).map_err(|_| StoreError::Corrupt("negative link id".into()))
}

#[allow(clippy::too_many_arguments)]
async fn insert_filtered(
    conn: &Connection,
    rule_id: &str,
    rule_name: &str,
    reason: &str,
    checks: &[ConditionExplanation],
    link: &CollectedLink,
    now_ms: u64,
    max_entries: usize,
) -> Result<u64, StoreError> {
    let checks_json =
        serde_json::to_string(checks).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    let link_json = serde_json::to_string(link).map_err(|e| StoreError::Corrupt(e.to_string()))?;
    let now_i64 = i64::try_from(now_ms).unwrap_or(i64::MAX);
    conn.execute(
        "INSERT INTO grabber_filtered (rule_id, rule_name, reason, checks_json, link_json, created_ms) \
         VALUES (?, ?, ?, ?, ?, ?)",
        (
            rule_id,
            rule_name,
            reason,
            checks_json.as_str(),
            link_json.as_str(),
            now_i64,
        ),
    )
    .await?;
    let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| StoreError::Corrupt("missing filtered rowid".into()))?;
    let id = u64::try_from(row.get::<i64>(0)?)
        .map_err(|_| StoreError::Corrupt("negative filtered id".into()))?;
    let limit = i64::try_from(max_entries).unwrap_or(2_000);
    conn.execute(
        "DELETE FROM grabber_filtered WHERE id NOT IN (\
         SELECT id FROM grabber_filtered ORDER BY id DESC LIMIT ?)",
        [limit],
    )
    .await?;
    Ok(id)
}

async fn cleanup_empty_packages(conn: &Connection) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM grabber_packages WHERE id NOT IN (SELECT DISTINCT package_id FROM grabber_links)",
        (),
    )
    .await?;
    Ok(())
}

fn validate_db_path(path: &Path) -> Result<String, StoreError> {
    let text = path.to_str().ok_or(StoreError::InvalidPath)?;
    if text.is_empty() || text.starts_with(':') || text.contains('\0') {
        return Err(StoreError::InvalidPath);
    }
    Ok(text.to_owned())
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
