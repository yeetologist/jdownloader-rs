use super::{
    ApplyReport, ConflictPolicy, Error, ExistingFileConfirmation, ExistingFileStatus, FailurePoint,
    ImportHistoryEntry, ImportOptions, ImportPreview, PlannedDownloadJob, PlannedInboxLink,
    PlannedPackage, RollbackReport, StoredRule,
};
use crate::{
    bulk,
    catalog::{Catalog, State},
    checkpoint::JobId,
    direct::Inbox,
    integrity::Digest,
    packages::{Package, Packages},
};
use reqwest::Url;
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

const SCHEMA_VERSION: i64 = 1;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

const DDL_SCHEMA: &str = "CREATE TABLE IF NOT EXISTS legacy_import_schema \
    (version INTEGER PRIMARY KEY CHECK (version = 1)) STRICT";
const DDL_RUNS: &str = "CREATE TABLE IF NOT EXISTS legacy_import_runs (\
    run_id TEXT PRIMARY KEY, \
    schema_version INTEGER NOT NULL, \
    source_fingerprint TEXT NOT NULL, \
    source_path TEXT NOT NULL, \
    applied_at_ms INTEGER NOT NULL, \
    status TEXT NOT NULL, \
    summary_json TEXT NOT NULL) STRICT";
const DDL_ITEMS: &str = "CREATE TABLE IF NOT EXISTS legacy_import_items (\
    run_id TEXT NOT NULL, \
    item_kind TEXT NOT NULL, \
    item_key TEXT NOT NULL, \
    detail_json TEXT NOT NULL, \
    PRIMARY KEY (run_id, item_kind, item_key)) STRICT";
const DDL_RULES: &str = "CREATE TABLE IF NOT EXISTS legacy_import_rules (\
    id TEXT PRIMARY KEY, \
    run_id TEXT NOT NULL, \
    rule_kind TEXT NOT NULL, \
    name TEXT NOT NULL, \
    enabled INTEGER NOT NULL, \
    rule_json TEXT NOT NULL) STRICT";
const DDL_PREFS: &str = "CREATE TABLE IF NOT EXISTS legacy_import_preferences (\
    run_id TEXT PRIMARY KEY, \
    prefs_json TEXT NOT NULL, \
    previous_settings_json TEXT) STRICT";

#[derive(Clone, Debug, Default)]
pub struct ExistingStoreState {
    pub catalog_urls: HashSet<String>,
    pub catalog_outputs: HashSet<PathBuf>,
    pub package_names: HashSet<String>,
    pub inbox_urls: HashSet<String>,
    pub rule_ids: HashSet<String>,
    pub prior_fingerprints: HashSet<String>,
}

#[derive(Default)]
struct StagedJournal {
    created_packages: Vec<String>,
    created_jobs: Vec<u64>,
    created_bindings: Vec<(u64, String)>,
    created_inbox_urls: Vec<String>,
    created_rule_ids: Vec<String>,
    settings_touched: bool,
    previous_settings: Option<String>,
}

pub struct LegacyImportDb(Database);

impl LegacyImportDb {
    pub async fn open(state_dir: &Path) -> Result<Self, Error> {
        fs::create_dir_all(state_dir).map_err(|_| Error::Io)?;
        let db_path = state_dir.join("legacy-import.db");
        let path_str = db_path.to_str().ok_or(Error::InvalidStateDir)?;
        let db = Builder::new_local(path_str)
            .build()
            .await
            .map_err(|_| Error::Database)?;
        let store = Self(db);
        store.migrate().await?;
        Ok(store)
    }

    fn connect(&self) -> Result<Connection, Error> {
        let conn = self.0.connect().map_err(|_| Error::Database)?;
        conn.busy_timeout(BUSY_TIMEOUT)
            .map_err(|_| Error::Database)?;
        Ok(conn)
    }

    async fn migrate(&self) -> Result<(), Error> {
        let mut conn = self.connect()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await
            .map_err(|_| Error::Database)?;
        for ddl in [DDL_SCHEMA, DDL_RUNS, DDL_ITEMS, DDL_RULES, DDL_PREFS] {
            tx.execute(ddl, ()).await.map_err(|_| Error::Database)?;
        }
        tx.execute(
            "INSERT OR IGNORE INTO legacy_import_schema (version) VALUES (?)",
            [SCHEMA_VERSION],
        )
        .await
        .map_err(|_| Error::Database)?;
        let mut rows = tx
            .query("SELECT version FROM legacy_import_schema", ())
            .await
            .map_err(|_| Error::Database)?;
        let version = rows
            .next()
            .await
            .map_err(|_| Error::Database)?
            .ok_or(Error::InvalidSchema)?
            .get::<i64>(0)
            .map_err(|_| Error::InvalidSchema)?;
        drop(rows);
        if version != SCHEMA_VERSION {
            return Err(Error::InvalidSchema);
        }
        tx.commit().await.map_err(|_| Error::Database)?;
        Ok(())
    }

    pub async fn history(&self) -> Result<Vec<ImportHistoryEntry>, Error> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT run_id, schema_version, source_fingerprint, source_path, \
                 applied_at_ms, status, summary_json FROM legacy_import_runs \
                 ORDER BY applied_at_ms DESC, run_id DESC",
                (),
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| Error::Database)? {
            out.push(ImportHistoryEntry {
                run_id: row.get::<String>(0).map_err(|_| Error::Database)?,
                schema_version: row.get::<i64>(1).map_err(|_| Error::Database)?,
                source_fingerprint: row.get::<String>(2).map_err(|_| Error::Database)?,
                source_path: row.get::<String>(3).map_err(|_| Error::Database)?,
                applied_at_ms: row.get::<i64>(4).map_err(|_| Error::Database)?,
                status: row.get::<String>(5).map_err(|_| Error::Database)?,
                summary_json: row.get::<String>(6).map_err(|_| Error::Database)?,
            });
        }
        Ok(out)
    }

    pub async fn list_rules(&self) -> Result<Vec<StoredRule>, Error> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, run_id, rule_kind, name, enabled, rule_json \
                 FROM legacy_import_rules ORDER BY rule_kind, id",
                (),
            )
            .await
            .map_err(|_| Error::Database)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await.map_err(|_| Error::Database)? {
            out.push(StoredRule {
                id: row.get::<String>(0).map_err(|_| Error::Database)?,
                run_id: row.get::<String>(1).map_err(|_| Error::Database)?,
                rule_kind: row.get::<String>(2).map_err(|_| Error::Database)?,
                name: row.get::<String>(3).map_err(|_| Error::Database)?,
                enabled: row.get::<i64>(4).map_err(|_| Error::Database)? != 0,
                rule_json: row.get::<String>(5).map_err(|_| Error::Database)?,
            });
        }
        Ok(out)
    }

    async fn existing_rule_ids_and_fingerprints(
        &self,
    ) -> Result<(HashSet<String>, HashSet<String>), Error> {
        let conn = self.connect()?;
        let mut rules = HashSet::new();
        let mut r_rows = conn
            .query("SELECT id FROM legacy_import_rules", ())
            .await
            .map_err(|_| Error::Database)?;
        while let Some(row) = r_rows.next().await.map_err(|_| Error::Database)? {
            rules.insert(row.get::<String>(0).map_err(|_| Error::Database)?);
        }
        drop(r_rows);
        let mut fps = HashSet::new();
        let mut f_rows = conn
            .query(
                "SELECT source_fingerprint FROM legacy_import_runs WHERE status = 'committed'",
                (),
            )
            .await
            .map_err(|_| Error::Database)?;
        while let Some(row) = f_rows.next().await.map_err(|_| Error::Database)? {
            fps.insert(row.get::<String>(0).map_err(|_| Error::Database)?);
        }
        Ok((rules, fps))
    }
}

pub async fn inspect_existing_stores(state_dir: &Path) -> Result<ExistingStoreState, Error> {
    let mut state = ExistingStoreState::default();
    if state_dir.join("catalog.db").exists() {
        let catalog = Catalog::open(&state_dir.join("catalog.db"))
            .await
            .map_err(|_| Error::StoreOperation("failed to open catalog.db"))?;
        for job in catalog
            .list()
            .await
            .map_err(|_| Error::StoreOperation("failed to list catalog jobs"))?
        {
            state.catalog_urls.insert(job.url);
            state.catalog_outputs.insert(job.output);
        }
    }
    if state_dir.join("packages.db").exists() {
        let packages = Packages::open(&state_dir.join("packages.db"))
            .await
            .map_err(|_| Error::StoreOperation("failed to open packages.db"))?;
        for pkg in packages
            .list()
            .await
            .map_err(|_| Error::StoreOperation("failed to list packages"))?
        {
            state.package_names.insert(pkg.name);
        }
    }
    if state_dir.join("links.db").exists() {
        let inbox = Inbox::open(&state_dir.join("links.db"))
            .await
            .map_err(|_| Error::StoreOperation("failed to open links.db"))?;
        for url in inbox
            .list()
            .await
            .map_err(|_| Error::StoreOperation("failed to list inbox links"))?
        {
            state.inbox_urls.insert(url.to_string());
        }
    }
    if state_dir.join("legacy-import.db").exists() {
        let db = LegacyImportDb::open(state_dir).await?;
        let (rules, fps) = db.existing_rule_ids_and_fingerprints().await?;
        state.rule_ids = rules;
        state.prior_fingerprints = fps;
    }
    Ok(state)
}

pub async fn apply_preview(
    state_dir: &Path,
    preview: &ImportPreview,
    options: &ImportOptions,
    failure_point: Option<FailurePoint>,
) -> Result<ApplyReport, Error> {
    validate_confirmations(preview, options)?;
    fs::create_dir_all(state_dir).map_err(|_| Error::Io)?;
    let db = LegacyImportDb::open(state_dir).await?;
    let existing = inspect_existing_stores(state_dir).await?;

    let now_ms = current_time_ms();
    let run_id = format!(
        "import-{}-{}",
        now_ms,
        &preview.source_fingerprint[..12.min(preview.source_fingerprint.len())]
    );

    let mut journal = StagedJournal::default();
    let run = Attempt {
        db: &db,
        run_id: &run_id,
        now_ms,
        preview,
        existing: &existing,
        failure_point,
    };
    let res = stage_all(state_dir, &run, options, &mut journal).await;

    match res {
        Ok(report) => Ok(report),
        Err(err) => {
            let _ = compensate_journal(state_dir, &journal).await;
            Err(err)
        }
    }
}

fn validate_confirmations(preview: &ImportPreview, options: &ImportOptions) -> Result<(), Error> {
    if !options.require_confirmations {
        return Ok(());
    }
    let unconfirmed: Vec<String> = preview
        .download_jobs
        .iter()
        .filter(|job| {
            matches!(
                job.existing_file,
                ExistingFileStatus::UncertainMatchRequiresConfirmation { .. }
                    | ExistingFileStatus::HashMismatchRequiresConfirmation { .. }
            ) && !options.confirmations.contains_key(&job.output)
        })
        .map(|job| job.output.display().to_string())
        .collect();
    if !unconfirmed.is_empty() {
        return Err(Error::ConfirmationRequired(unconfirmed));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Attempt<'a> {
    db: &'a LegacyImportDb,
    run_id: &'a str,
    now_ms: i64,
    preview: &'a ImportPreview,
    existing: &'a ExistingStoreState,
    failure_point: Option<FailurePoint>,
}

struct Staging<'a> {
    skipped_duplicates: &'a mut usize,
    journal: &'a mut StagedJournal,
}

async fn stage_all(
    state_dir: &Path,
    run: &Attempt<'_>,
    options: &ImportOptions,
    journal: &mut StagedJournal,
) -> Result<ApplyReport, Error> {
    let Attempt {
        run_id,
        preview,
        existing,
        failure_point,
        ..
    } = *run;
    let packages = Packages::open(&state_dir.join("packages.db"))
        .await
        .map_err(|_| Error::StoreOperation("failed to open packages.db"))?;
    let catalog = Catalog::open(&state_dir.join("catalog.db"))
        .await
        .map_err(|_| Error::StoreOperation("failed to open catalog.db"))?;
    let inbox = Inbox::open(&state_dir.join("links.db"))
        .await
        .map_err(|_| Error::StoreOperation("failed to open links.db"))?;

    let mut pkg_name_map: HashMap<String, String> = HashMap::new();
    let mut skipped_duplicates = 0_usize;

    let packages_imported = stage_packages(
        &packages,
        &preview.packages,
        options.conflict_policy,
        &existing.package_names,
        &mut pkg_name_map,
        &mut skipped_duplicates,
        journal,
    )
    .await?;
    check_failure(failure_point, FailurePoint::AfterPackages)?;

    let jobs_imported = stage_jobs(
        &catalog,
        &packages,
        &preview.download_jobs,
        options,
        existing,
        &pkg_name_map,
        &mut Staging {
            skipped_duplicates: &mut skipped_duplicates,
            journal,
        },
    )
    .await?;
    check_failure(failure_point, FailurePoint::AfterJobs)?;

    let inbox_imported = stage_inbox(
        &inbox,
        &preview.inbox_links,
        &existing.inbox_urls,
        &mut skipped_duplicates,
        journal,
    )
    .await?;
    check_failure(failure_point, FailurePoint::AfterInbox)?;

    let settings_applied = if options.apply_preferences {
        stage_desktop_settings(state_dir, preview, journal)?
    } else {
        false
    };
    check_failure(failure_point, FailurePoint::AfterSettings)?;

    let rules_imported = commit_import_db(
        run,
        options.conflict_policy,
        settings_applied,
        &mut Staging {
            skipped_duplicates: &mut skipped_duplicates,
            journal,
        },
    )
    .await?;

    Ok(ApplyReport {
        run_id: run_id.to_owned(),
        source_fingerprint: preview.source_fingerprint.clone(),
        packages_imported,
        jobs_imported,
        inbox_links_imported: inbox_imported,
        rules_imported,
        settings_applied,
        skipped_duplicates,
        excluded_count: preview.excluded_items.len(),
    })
}

async fn stage_packages(
    packages: &Packages,
    planned: &[PlannedPackage],
    policy: ConflictPolicy,
    existing_names: &HashSet<String>,
    pkg_name_map: &mut HashMap<String, String>,
    skipped_duplicates: &mut usize,
    journal: &mut StagedJournal,
) -> Result<usize, Error> {
    let mut known: HashSet<String> = existing_names.clone();
    let mut count = 0_usize;
    for pkg in planned {
        if known.contains(&pkg.name) {
            match policy {
                ConflictPolicy::Skip => {
                    pkg_name_map.insert(pkg.name.clone(), pkg.name.clone());
                    *skipped_duplicates += 1;
                }
                ConflictPolicy::Rename => {
                    let renamed = unique_name(&pkg.name, &known);
                    packages
                        .add(&Package {
                            name: renamed.clone(),
                            folder: pkg.folder.clone(),
                            priority: pkg.priority,
                        })
                        .await
                        .map_err(|_| Error::StoreOperation("failed to add renamed package"))?;
                    known.insert(renamed.clone());
                    pkg_name_map.insert(pkg.name.clone(), renamed.clone());
                    journal.created_packages.push(renamed);
                    count += 1;
                }
            }
        } else {
            packages
                .add(&Package {
                    name: pkg.name.clone(),
                    folder: pkg.folder.clone(),
                    priority: pkg.priority,
                })
                .await
                .map_err(|_| Error::StoreOperation("failed to add package"))?;
            known.insert(pkg.name.clone());
            pkg_name_map.insert(pkg.name.clone(), pkg.name.clone());
            journal.created_packages.push(pkg.name.clone());
            count += 1;
        }
    }
    Ok(count)
}

async fn stage_jobs(
    catalog: &Catalog,
    packages: &Packages,
    planned: &[PlannedDownloadJob],
    options: &ImportOptions,
    existing: &ExistingStoreState,
    pkg_name_map: &HashMap<String, String>,
    staging: &mut Staging<'_>,
) -> Result<usize, Error> {
    let skipped_duplicates = &mut *staging.skipped_duplicates;
    let journal = &mut *staging.journal;
    let mut known_outputs: HashSet<PathBuf> = existing.catalog_outputs.clone();
    let mut known_urls: HashSet<String> = existing.catalog_urls.clone();
    let mut count = 0_usize;
    for job in planned {
        if matches!(
            job.existing_file,
            ExistingFileStatus::VerifiedHashMatch { .. }
        ) {
            *skipped_duplicates += 1;
            continue;
        }
        let Some(target_output) = resolve_job_output(job, options, &known_outputs) else {
            *skipped_duplicates += 1;
            continue;
        };
        if known_urls.contains(&job.url) && options.conflict_policy == ConflictPolicy::Skip {
            *skipped_duplicates += 1;
            continue;
        }
        let digest = job
            .sha256_hex
            .as_deref()
            .and_then(|h| h.parse::<Digest>().ok());
        let created = catalog
            .add(&job.url, &target_output, digest)
            .await
            .map_err(|_| Error::StoreOperation("failed to add catalog job"))?;
        catalog
            .transition(created.id, State::Queued, State::Paused)
            .await
            .map_err(|_| Error::StoreOperation("failed to pause imported job"))?;
        journal.created_jobs.push(created.id.0);
        if let Some(mapped_pkg) = pkg_name_map.get(&job.package_name) {
            packages
                .bind(created.id, mapped_pkg)
                .await
                .map_err(|_| Error::StoreOperation("failed to bind job to package"))?;
            journal
                .created_bindings
                .push((created.id.0, mapped_pkg.clone()));
        }
        known_outputs.insert(target_output);
        known_urls.insert(job.url.clone());
        count += 1;
    }
    Ok(count)
}

fn resolve_job_output(
    job: &PlannedDownloadJob,
    options: &ImportOptions,
    known_outputs: &HashSet<PathBuf>,
) -> Option<PathBuf> {
    if matches!(
        job.existing_file,
        ExistingFileStatus::UncertainMatchRequiresConfirmation { .. }
            | ExistingFileStatus::HashMismatchRequiresConfirmation { .. }
    ) {
        match options.confirmations.get(&job.output).copied() {
            Some(ExistingFileConfirmation::KeepExisting | ExistingFileConfirmation::Skip)
            | None => {
                return None;
            }
            Some(ExistingFileConfirmation::Rename) => {
                return Some(unique_output_path(&job.output, known_outputs));
            }
        }
    }
    if known_outputs.contains(&job.output) {
        match options.conflict_policy {
            ConflictPolicy::Skip => None,
            ConflictPolicy::Rename => Some(unique_output_path(&job.output, known_outputs)),
        }
    } else {
        Some(job.output.clone())
    }
}

async fn stage_inbox(
    inbox: &Inbox,
    planned: &[PlannedInboxLink],
    existing_urls: &HashSet<String>,
    skipped_duplicates: &mut usize,
    journal: &mut StagedJournal,
) -> Result<usize, Error> {
    let mut known = existing_urls.clone();
    let mut count = 0_usize;
    for link in planned {
        if known.contains(&link.url) {
            *skipped_duplicates += 1;
            continue;
        }
        let parsed =
            Url::parse(&link.url).map_err(|_| Error::StoreOperation("invalid inbox url"))?;
        let inserted = inbox
            .insert(&parsed)
            .await
            .map_err(|_| Error::StoreOperation("failed to insert inbox link"))?;
        if inserted {
            journal.created_inbox_urls.push(parsed.to_string());
            known.insert(parsed.to_string());
            count += 1;
        } else {
            *skipped_duplicates += 1;
        }
    }
    Ok(count)
}

fn stage_desktop_settings(
    state_dir: &Path,
    preview: &ImportPreview,
    journal: &mut StagedJournal,
) -> Result<bool, Error> {
    let Some(prefs) = preview.preferences.as_ref() else {
        return Ok(false);
    };
    let settings_path = state_dir.join("desktop-settings.json");
    let previous = match fs::read_to_string(&settings_path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => return Err(Error::Io),
    };
    let mut obj = match previous.as_deref() {
        Some(text) => {
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| default_desktop_json())
        }
        None => default_desktop_json(),
    };
    if let Some(map) = obj.as_object_mut() {
        if map
            .get("version")
            .and_then(Value::as_u64)
            .is_some_and(|v| v < 4)
        {
            let limited = map.get("per_host").and_then(Value::as_u64) != Some(1);
            map.insert("per_host_enabled".to_owned(), json!(limited));
            map.insert("version".to_owned(), json!(4));
        }
        if let Some(jobs) = prefs.max_simultaneous_downloads {
            map.insert("jobs".to_owned(), json!(jobs.clamp(1, 64)));
        }
        if let Some(per_host) = prefs.max_downloads_per_host {
            map.insert("per_host".to_owned(), json!(per_host.clamp(1, 64)));
            map.insert("per_host_enabled".to_owned(), json!(true));
        }
        if let Some(conns) = prefs.max_chunks_per_file {
            map.insert("connections".to_owned(), json!(conns.clamp(1, 20)));
        }
        if let Some(bw) = prefs.download_speed_limit_bytes {
            map.insert("bandwidth".to_owned(), json!(bw));
        }
        if let Some(dir) = prefs.mapped_download_folder.as_ref()
            && let Some(dir_str) = dir.to_str()
        {
            map.insert("directory".to_owned(), json!(dir_str));
        }
    }
    let rendered = serde_json::to_vec_pretty(&obj).map_err(|_| Error::InvalidJson)?;
    atomic_write(&settings_path, &rendered)?;
    journal.settings_touched = true;
    journal.previous_settings = previous;
    Ok(true)
}

fn default_desktop_json() -> Value {
    json!({
        "version": 4,
        "light": false,
        "extract": false,
        "jobs": 3,
        "per_host": 1,
        "per_host_enabled": false,
        "connections": 1,
        "directory": "",
        "bandwidth": 0,
        "network": [30, 30, 5, 3]
    })
}

async fn commit_import_db(
    run: &Attempt<'_>,
    policy: ConflictPolicy,
    settings_applied: bool,
    staging: &mut Staging<'_>,
) -> Result<usize, Error> {
    let Attempt {
        db,
        run_id,
        now_ms,
        preview,
        existing,
        failure_point,
    } = *run;
    let skipped_duplicates = &mut *staging.skipped_duplicates;
    let journal = &mut *staging.journal;
    let mut conn = db.connect()?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(|_| Error::Database)?;

    let rules_imported = insert_rules_tx(
        &tx,
        run_id,
        preview,
        existing,
        policy,
        skipped_duplicates,
        journal,
    )
    .await?;

    if let Some(prefs) = preview.preferences.as_ref() {
        let prefs_json = json!({
            "default_download_folder": prefs.default_download_folder,
            "mapped_download_folder": prefs.mapped_download_folder.as_ref().map(|p| p.display().to_string()),
            "max_simultaneous_downloads": prefs.max_simultaneous_downloads,
            "max_downloads_per_host": prefs.max_downloads_per_host,
            "max_chunks_per_file": prefs.max_chunks_per_file,
            "download_speed_limit_bytes": prefs.download_speed_limit_bytes,
            "hash_check_enabled": prefs.hash_check_enabled,
            "settings_applied": settings_applied,
        })
        .to_string();
        tx.execute(
            "INSERT INTO legacy_import_preferences (run_id, prefs_json, previous_settings_json) \
             VALUES (?, ?, ?)",
            (
                run_id.to_owned(),
                prefs_json,
                journal.previous_settings.clone(),
            ),
        )
        .await
        .map_err(|_| Error::Database)?;
    }

    record_journal_items(&tx, run_id, journal).await?;

    let summary_json = json!({
        "packages_imported": journal.created_packages.len(),
        "jobs_imported": journal.created_jobs.len(),
        "inbox_links_imported": journal.created_inbox_urls.len(),
        "rules_imported": rules_imported,
        "settings_applied": settings_applied,
        "skipped_duplicates": *skipped_duplicates,
        "excluded_count": preview.excluded_items.len(),
    })
    .to_string();
    tx.execute(
        "INSERT INTO legacy_import_runs \
         (run_id, schema_version, source_fingerprint, source_path, applied_at_ms, status, summary_json) \
         VALUES (?, ?, ?, ?, ?, 'committed', ?)",
        (
            run_id.to_owned(),
            SCHEMA_VERSION,
            preview.source_fingerprint.clone(),
            preview.source_path.display().to_string(),
            now_ms,
            summary_json,
        ),
    )
    .await
    .map_err(|_| Error::Database)?;

    check_failure(failure_point, FailurePoint::BeforeCommit)?;
    tx.commit().await.map_err(|_| Error::Database)?;
    Ok(rules_imported)
}

async fn record_journal_items(
    tx: &turso::transaction::Transaction<'_>,
    run_id: &str,
    journal: &StagedJournal,
) -> Result<(), Error> {
    for pkg in &journal.created_packages {
        tx.execute(
            "INSERT INTO legacy_import_items (run_id, item_kind, item_key, detail_json) \
             VALUES (?, 'package', ?, '{}')",
            (run_id.to_owned(), pkg.clone()),
        )
        .await
        .map_err(|_| Error::Database)?;
    }
    for &job_id in &journal.created_jobs {
        tx.execute(
            "INSERT INTO legacy_import_items (run_id, item_kind, item_key, detail_json) \
             VALUES (?, 'job', ?, '{}')",
            (run_id.to_owned(), job_id.to_string()),
        )
        .await
        .map_err(|_| Error::Database)?;
    }
    for (job_id, pkg) in &journal.created_bindings {
        tx.execute(
            "INSERT INTO legacy_import_items (run_id, item_kind, item_key, detail_json) \
             VALUES (?, 'binding', ?, ?)",
            (
                run_id.to_owned(),
                job_id.to_string(),
                json!({ "package": pkg }).to_string(),
            ),
        )
        .await
        .map_err(|_| Error::Database)?;
    }
    for url in &journal.created_inbox_urls {
        tx.execute(
            "INSERT INTO legacy_import_items (run_id, item_kind, item_key, detail_json) \
             VALUES (?, 'inbox', ?, '{}')",
            (run_id.to_owned(), url.clone()),
        )
        .await
        .map_err(|_| Error::Database)?;
    }
    if journal.settings_touched {
        tx.execute(
            "INSERT INTO legacy_import_items (run_id, item_kind, item_key, detail_json) \
             VALUES (?, 'settings', 'desktop-settings.json', '{}')",
            [run_id.to_owned()],
        )
        .await
        .map_err(|_| Error::Database)?;
    }
    Ok(())
}

pub async fn rollback_run(state_dir: &Path, run_id: &str) -> Result<RollbackReport, Error> {
    let db = LegacyImportDb::open(state_dir).await?;
    let journal = load_committed_journal(&db, run_id).await?;
    compensate_journal(state_dir, &journal).await?;

    let mut conn = db.connect()?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .await
        .map_err(|_| Error::Database)?;
    let rules_removed = tx
        .execute(
            "DELETE FROM legacy_import_rules WHERE run_id = ?",
            [run_id.to_owned()],
        )
        .await
        .map_err(|_| Error::Database)?;
    tx.execute(
        "DELETE FROM legacy_import_preferences WHERE run_id = ?",
        [run_id.to_owned()],
    )
    .await
    .map_err(|_| Error::Database)?;
    tx.execute(
        "UPDATE legacy_import_runs SET status = 'rolled_back' WHERE run_id = ?",
        [run_id.to_owned()],
    )
    .await
    .map_err(|_| Error::Database)?;
    tx.commit().await.map_err(|_| Error::Database)?;

    Ok(RollbackReport {
        run_id: run_id.to_owned(),
        jobs_removed: journal.created_jobs.len(),
        packages_removed: journal.created_packages.len(),
        inbox_links_removed: journal.created_inbox_urls.len(),
        rules_removed: usize::try_from(rules_removed).unwrap_or(0),
        settings_restored: journal.settings_touched,
    })
}

async fn load_committed_journal(db: &LegacyImportDb, run_id: &str) -> Result<StagedJournal, Error> {
    let conn = db.connect()?;
    let mut run_rows = conn
        .query(
            "SELECT status FROM legacy_import_runs WHERE run_id = ?",
            [run_id.to_owned()],
        )
        .await
        .map_err(|_| Error::Database)?;
    let status = run_rows
        .next()
        .await
        .map_err(|_| Error::Database)?
        .ok_or_else(|| Error::RunNotFound(run_id.to_owned()))?
        .get::<String>(0)
        .map_err(|_| Error::Database)?;
    drop(run_rows);
    if status != "committed" {
        return Err(Error::AlreadyRolledBack(run_id.to_owned()));
    }

    let mut journal = StagedJournal::default();
    let mut item_rows = conn
        .query(
            "SELECT item_kind, item_key, detail_json FROM legacy_import_items WHERE run_id = ?",
            [run_id.to_owned()],
        )
        .await
        .map_err(|_| Error::Database)?;
    while let Some(row) = item_rows.next().await.map_err(|_| Error::Database)? {
        let kind = row.get::<String>(0).map_err(|_| Error::Database)?;
        let key = row.get::<String>(1).map_err(|_| Error::Database)?;
        let detail = row.get::<String>(2).map_err(|_| Error::Database)?;
        match kind.as_str() {
            "package" => journal.created_packages.push(key),
            "job" => {
                if let Ok(id) = key.parse::<u64>() {
                    journal.created_jobs.push(id);
                }
            }
            "binding" => {
                if let Ok(id) = key.parse::<u64>() {
                    let pkg = serde_json::from_str::<Value>(&detail)
                        .ok()
                        .and_then(|v| {
                            v.get("package")
                                .and_then(Value::as_str)
                                .map(ToOwned::to_owned)
                        })
                        .unwrap_or_default();
                    journal.created_bindings.push((id, pkg));
                }
            }
            "inbox" => journal.created_inbox_urls.push(key),
            "settings" => journal.settings_touched = true,
            _ => {}
        }
    }
    drop(item_rows);

    if journal.settings_touched {
        let mut pref_rows = conn
            .query(
                "SELECT previous_settings_json FROM legacy_import_preferences WHERE run_id = ?",
                [run_id.to_owned()],
            )
            .await
            .map_err(|_| Error::Database)?;
        if let Some(row) = pref_rows.next().await.map_err(|_| Error::Database)? {
            journal.previous_settings =
                row.get::<Option<String>>(0).map_err(|_| Error::Database)?;
        }
    }
    Ok(journal)
}

async fn compensate_journal(state_dir: &Path, journal: &StagedJournal) -> Result<(), Error> {
    if journal.settings_touched {
        let settings_path = state_dir.join("desktop-settings.json");
        if let Some(prev) = journal.previous_settings.as_ref() {
            let _ = atomic_write(&settings_path, prev.as_bytes());
        } else {
            let _ = fs::remove_file(&settings_path);
        }
    }
    if !journal.created_inbox_urls.is_empty() && state_dir.join("links.db").exists() {
        let inbox = Inbox::open(&state_dir.join("links.db"))
            .await
            .map_err(|_| Error::StoreOperation("rollback failed opening links.db"))?;
        let current = inbox
            .list()
            .await
            .map_err(|_| Error::StoreOperation("rollback failed listing links.db"))?;
        let targets: BTreeSet<&str> = journal
            .created_inbox_urls
            .iter()
            .map(String::as_str)
            .collect();
        let positions: Vec<u64> = current
            .iter()
            .enumerate()
            .filter(|(_, url)| targets.contains(url.as_str()))
            .filter_map(|(i, _)| u64::try_from(i + 1).ok())
            .collect();
        if !positions.is_empty() {
            bulk::remove(&inbox, &positions)
                .await
                .map_err(|_| Error::StoreOperation("rollback failed removing inbox links"))?;
        }
    }
    if (!journal.created_bindings.is_empty() || !journal.created_packages.is_empty())
        && state_dir.join("packages.db").exists()
    {
        let packages = Packages::open(&state_dir.join("packages.db"))
            .await
            .map_err(|_| Error::StoreOperation("rollback failed opening packages.db"))?;
        for &(job_id, _) in &journal.created_bindings {
            let _ = packages.unbind(JobId(job_id)).await;
        }
        for pkg in &journal.created_packages {
            let _ = packages.remove(pkg).await;
        }
    }
    if !journal.created_jobs.is_empty() && state_dir.join("catalog.db").exists() {
        let catalog = Catalog::open(&state_dir.join("catalog.db"))
            .await
            .map_err(|_| Error::StoreOperation("rollback failed opening catalog.db"))?;
        for &job_id in &journal.created_jobs {
            let id = JobId(job_id);
            let _ = catalog
                .transition(id, State::Paused, State::Cancelled)
                .await;
            let _ = catalog
                .transition(id, State::Queued, State::Cancelled)
                .await;
            let _ = catalog.forget(id).await;
        }
    }
    Ok(())
}

fn check_failure(configured: Option<FailurePoint>, here: FailurePoint) -> Result<(), Error> {
    if configured == Some(here) {
        return Err(Error::InjectedFailure(here));
    }
    Ok(())
}

fn resolve_rule_id(id: &str, known: &HashSet<String>, policy: ConflictPolicy) -> Option<String> {
    if !known.contains(id) {
        return Some(id.to_owned());
    }
    match policy {
        ConflictPolicy::Skip => None,
        ConflictPolicy::Rename => Some(unique_name(id, known)),
    }
}

fn unique_name(base: &str, known: &HashSet<String>) -> String {
    for n in 1..10_000_u32 {
        let candidate = format!("{base} (imported {n})");
        if !known.contains(&candidate) {
            return candidate;
        }
    }
    format!("{base} (imported)")
}

fn unique_output_path(base: &Path, known: &HashSet<PathBuf>) -> PathBuf {
    let parent = base.parent().unwrap_or_else(|| Path::new("/"));
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported");
    let ext = base.extension().and_then(|s| s.to_str());
    for n in 1..10_000_u32 {
        let filename = match ext {
            Some(e) => format!("{stem}-imported-{n}.{e}"),
            None => format!("{stem}-imported-{n}"),
        };
        let candidate = parent.join(filename);
        if !known.contains(&candidate) && !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-imported"))
}

fn current_time_ms() -> i64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(dur.as_millis()).unwrap_or(0)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path.parent().ok_or(Error::Io)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|_| Error::Io)?;
    std::io::Write::write_all(&mut tmp, bytes).map_err(|_| Error::Io)?;
    tmp.as_file().sync_all().map_err(|_| Error::Io)?;
    tmp.persist(path).map_err(|_| Error::Io)?;
    Ok(())
}

async fn insert_rules_tx(
    tx: &turso::transaction::Transaction<'_>,
    run_id: &str,
    preview: &ImportPreview,
    existing: &ExistingStoreState,
    policy: ConflictPolicy,
    skipped_duplicates: &mut usize,
    journal: &mut StagedJournal,
) -> Result<usize, Error> {
    let mut rules_imported = 0_usize;
    let mut known_rules = existing.rule_ids.clone();
    for rule in &preview.packagizer_rules {
        let Some(target_id) = resolve_rule_id(&rule.id, &known_rules, policy) else {
            *skipped_duplicates += 1;
            continue;
        };
        let rule_json = json!({
            "id": target_id,
            "name": rule.name,
            "enabled": rule.enabled,
            "filename": condition_json(rule.filename_filter.as_ref()),
            "host": condition_json(rule.hoster_filter.as_ref()),
            "source": condition_json(rule.source_filter.as_ref()),
            "stop_after": rule.stop_after,
            "package_name": rule.package_name,
            "download_destination": rule.download_destination,
            "priority": rule.priority,
            "comment": rule.comment,
        })
        .to_string();
        tx.execute(
            "INSERT INTO legacy_import_rules (id, run_id, rule_kind, name, enabled, rule_json) \
             VALUES (?, ?, 'packagizer', ?, ?, ?)",
            (
                target_id.clone(),
                run_id.to_owned(),
                rule.name.clone(),
                i64::from(rule.enabled),
                rule_json,
            ),
        )
        .await
        .map_err(|_| Error::Database)?;
        known_rules.insert(target_id.clone());
        journal.created_rule_ids.push(target_id);
        rules_imported += 1;
    }
    for rule in &preview.filter_rules {
        let Some(target_id) = resolve_rule_id(&rule.id, &known_rules, policy) else {
            *skipped_duplicates += 1;
            continue;
        };
        let rule_json = json!({
            "id": target_id,
            "name": rule.name,
            "enabled": rule.enabled,
            "accept": rule.accept,
            "filename": condition_json(rule.filename_filter.as_ref()),
            "host": condition_json(rule.hoster_filter.as_ref()),
            "source": condition_json(rule.source_filter.as_ref()),
        })
        .to_string();
        tx.execute(
            "INSERT INTO legacy_import_rules (id, run_id, rule_kind, name, enabled, rule_json) \
             VALUES (?, ?, 'filter', ?, ?, ?)",
            (
                target_id.clone(),
                run_id.to_owned(),
                rule.name.clone(),
                i64::from(rule.enabled),
                rule_json,
            ),
        )
        .await
        .map_err(|_| Error::Database)?;
        known_rules.insert(target_id.clone());
        journal.created_rule_ids.push(target_id);
        rules_imported += 1;
    }
    Ok(rules_imported)
}

fn condition_json(condition: Option<&super::RegexCondition>) -> Value {
    condition.map_or(Value::Null, |c| {
        json!({
            "pattern": c.pattern,
            "regex": c.use_regex,
            "match": match c.match_type {
                super::FilterMatchType::Contains => "contains",
                super::FilterMatchType::ContainsNot => "contains_not",
                super::FilterMatchType::Equals => "equals",
                super::FilterMatchType::EqualsNot => "equals_not",
            },
        })
    })
}
