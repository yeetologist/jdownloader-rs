use crate::{
    catalog::{Catalog, State},
    checkpoint::JobId,
    insights::{
        Provider,
        identity::{DuplicateMatch, Evidence, IdentityIndex, WeakHint, extract_provider_id},
        sanitize_url, write_atomic,
    },
    packages::Packages,
    session_lock::{Handle, Session},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fmt, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use turso::{Connection, Row, transaction::TransactionBehavior};

pub const DB_FILE: &str = "history.db";
pub const POLICY_FILE: &str = "history-policy.json";
pub const POLICY_VERSION: u8 = 1;
const SCHEMA_VERSION: i64 = 1;
const MAX_POLICY_BYTES: u64 = 16 * 1024;
const WAL_TRUNCATE_BYTES: u64 = 1024 * 1024;

const TABLE: &str = "CREATE TABLE insights_history (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    job_id INTEGER NOT NULL CHECK (job_id > 0), \
    state TEXT NOT NULL, \
    completed_at_ms INTEGER NOT NULL CHECK (completed_at_ms >= 0), \
    provider TEXT NOT NULL, \
    package_name TEXT, \
    filename TEXT NOT NULL, \
    destination TEXT NOT NULL, \
    sanitized_source TEXT NOT NULL, \
    size_bytes INTEGER, \
    integrity TEXT NOT NULL, \
    digest TEXT, \
    provider_id TEXT\
) STRICT";
const IDX_JOB: &str = "CREATE UNIQUE INDEX insights_history_job ON insights_history (job_id)";
const IDX_TIME: &str =
    "CREATE INDEX insights_history_time ON insights_history (completed_at_ms DESC, id DESC)";
const SEEN_TABLE: &str =
    "CREATE TABLE insights_seen_jobs (job_id INTEGER PRIMARY KEY CHECK (job_id > 0)) STRICT";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntegrityStatus {
    VerifiedSha256,
    VerifiedMd5,
    Unverified,
    Failed,
    Unknown,
}

impl IntegrityStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VerifiedSha256 => "verified-sha256",
            Self::VerifiedMd5 => "verified-md5",
            Self::Unverified => "unverified",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "verified-sha256" | "sha256" => Some(Self::VerifiedSha256),
            "verified-md5" | "md5" => Some(Self::VerifiedMd5),
            "unverified" => Some(Self::Unverified),
            "failed" => Some(Self::Failed),
            "unknown" => Some(Self::Unknown),
            _ => None,
        }
    }

    #[must_use]
    pub const fn is_verified(self) -> bool {
        matches!(self, Self::VerifiedSha256 | Self::VerifiedMd5)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FilePresence {
    Present,
    Missing,
    SizeChanged,
    NotAFile,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RecordState {
    Completed,
    Failed,
    Cancelled,
}

impl RecordState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }

    #[must_use]
    pub const fn from_catalog(state: State) -> Option<Self> {
        match state {
            State::Completed => Some(Self::Completed),
            State::Failed => Some(Self::Failed),
            State::Cancelled => Some(Self::Cancelled),
            State::Queued | State::Running | State::Paused => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub id: u64,
    pub job_id: u64,
    pub state: RecordState,
    pub completed_at_ms: u64,
    pub provider: Provider,
    pub package: Option<String>,
    pub filename: String,
    pub destination: PathBuf,
    pub sanitized_source: String,
    pub size_bytes: Option<u64>,
    pub integrity: IntegrityStatus,
    pub digest: Option<String>,
    pub provider_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HistoryView {
    pub record: HistoryRecord,
    pub presence: FilePresence,
    pub duplicates: Vec<DuplicateMatch>,
    pub weak_hints: Vec<WeakHint>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct HistoryFilter {
    pub query: Option<String>,
    pub provider: Option<Provider>,
    pub package: Option<String>,
    pub date_from_ms: Option<u64>,
    pub date_to_ms: Option<u64>,
    pub filename: Option<String>,
    pub integrity: Option<IntegrityStatus>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub destination: Option<String>,
    pub source: Option<String>,
    pub state: Option<RecordState>,
    pub missing_only: bool,
    pub duplicates_only: bool,
    pub offset: usize,
    pub limit: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HistoryQueryResult {
    pub total_records: usize,
    pub matched_count: usize,
    pub items: Vec<HistoryView>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RetentionMode {
    KeepAll,
    MaxEntries,
    MaxAgeDays,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RetentionPolicy {
    pub version: u8,
    pub mode: RetentionMode,
    pub max_entries: Option<usize>,
    pub max_age_days: Option<u32>,
    #[serde(default)]
    pub completed_only: bool,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            version: POLICY_VERSION,
            mode: RetentionMode::KeepAll,
            max_entries: None,
            max_age_days: None,
            completed_only: false,
        }
    }
}

impl RetentionPolicy {
    pub fn validate(&self) -> Result<(), Error> {
        if self.version != POLICY_VERSION {
            return Err(Error::InvalidVersion(self.version));
        }
        if self.mode == RetentionMode::MaxEntries && self.max_entries.unwrap_or(0) == 0 {
            return Err(Error::InvalidPolicy("max_entries must be >= 1"));
        }
        if self.mode == RetentionMode::MaxAgeDays && self.max_age_days.unwrap_or(0) == 0 {
            return Err(Error::InvalidPolicy("max_age_days must be >= 1"));
        }
        Ok(())
    }

    pub fn load(root: &Path) -> Result<Self, Error> {
        let path = root.join(POLICY_FILE);
        let _lock = lock_file(&root.join("history-policy.lock"))?;
        let meta = match path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(Error::Io(e.to_string())),
            Ok(m) => m,
        };
        if !meta.is_file() || meta.len() > MAX_POLICY_BYTES {
            return Err(Error::Corrupt);
        }
        let bytes = fs::read(&path).map_err(|e| Error::Io(e.to_string()))?;
        let policy: Self = serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt)?;
        policy.validate()?;
        Ok(policy)
    }

    pub fn save(&self, root: &Path) -> Result<(), Error> {
        self.validate()?;
        let path = root.join(POLICY_FILE);
        let _lock = lock_file(&root.join("history-policy.lock"))?;
        let data = serde_json::to_vec_pretty(self).map_err(|_| Error::Corrupt)?;
        write_atomic(&path, &data).map_err(|e| Error::Io(e.to_string()))?;
        Ok(())
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    InvalidVersion(u8),
    InvalidPolicy(&'static str),
    Corrupt,
    Database,
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath => f.write_str("expected a dedicated local history database file"),
            Self::InvalidSchema => f.write_str("unsupported history database schema"),
            Self::InvalidVersion(v) => write!(f, "unsupported history policy version {v}"),
            Self::InvalidPolicy(msg) => write!(f, "invalid history retention policy: {msg}"),
            Self::Corrupt => f.write_str("corrupt history record or policy"),
            Self::Database => f.write_str("history database operation failed"),
            Self::Io(msg) => write!(f, "history storage error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

#[derive(Clone)]
pub struct HistoryStore(String);

impl HistoryStore {
    pub async fn open(root: &Path) -> Result<Self, Error> {
        let path = root.join(DB_FILE);
        let name = path.to_str().ok_or(Error::InvalidPath)?.to_owned();
        let store = Self(name);
        store.write(initialize).await?;
        Ok(store)
    }

    async fn connect(&self) -> Result<Handle, Error> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    async fn write(
        &self,
        apply: impl AsyncFnOnce(&Connection) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        if let Err(err) = apply(&tx).await {
            tx.finish().await?;
            return Err(err);
        }
        tx.commit().await?;
        maybe_truncate_wal(&conn, Path::new(&self.0)).await;
        Ok(())
    }

    pub async fn upsert(&self, record: &HistoryRecord) -> Result<(), Error> {
        self.upsert_batch(std::slice::from_ref(record)).await
    }

    pub async fn upsert_batch(&self, records: &[HistoryRecord]) -> Result<(), Error> {
        if records.is_empty() {
            return Ok(());
        }
        self.write(async |conn| {
            for rec in records {
                insert_one(conn, rec).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn backfill(
        &self,
        catalog: &Catalog,
        packages: Option<&Packages>,
    ) -> Result<usize, Error> {
        let jobs = catalog.list().await.map_err(|_| Error::Database)?;
        let history = catalog.history().await.map_err(|_| Error::Database)?;
        let by_id: HashMap<JobId, &crate::catalog::Job> = jobs.iter().map(|j| (j.id, j)).collect();
        let existing_jobs = self.seen_jobs().await?;
        let pkg_map = load_package_map(packages).await;

        let mut to_insert = Vec::new();
        let now = now_ms();
        for entry in history {
            if existing_jobs.contains(&entry.id.0) {
                continue;
            }
            let Some(rec_state) = RecordState::from_catalog(entry.state) else {
                continue;
            };
            let job = by_id.get(&entry.id).copied();
            let raw_url = job.map_or("", |j| j.url.as_str());
            let provider = Provider::classify(raw_url);
            let sanitized = if raw_url.is_empty() {
                String::from("unknown")
            } else {
                sanitize_url(raw_url)
            };
            let digest = job.and_then(|j| j.digest.as_ref().map(ToString::to_string));
            let integrity = match (rec_state, digest.is_some()) {
                (RecordState::Completed, true) => IntegrityStatus::VerifiedSha256,
                (RecordState::Completed, false) => IntegrityStatus::Unverified,
                (RecordState::Failed, _) => IntegrityStatus::Failed,
                (RecordState::Cancelled, _) => IntegrityStatus::Unknown,
            };
            let size_bytes = fs::symlink_metadata(&entry.output)
                .ok()
                .filter(fs::Metadata::is_file)
                .map(|m| m.len());
            let filename = entry
                .output
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_owned();
            to_insert.push(HistoryRecord {
                id: 0,
                job_id: entry.id.0,
                state: rec_state,
                completed_at_ms: now,
                provider,
                package: pkg_map.get(&entry.id).cloned(),
                filename,
                destination: entry.output,
                sanitized_source: sanitized,
                size_bytes,
                integrity,
                digest,
                provider_id: extract_provider_id(raw_url),
            });
        }
        let added = to_insert.len();
        self.upsert_batch(&to_insert).await?;
        Ok(added)
    }

    async fn seen_jobs(&self) -> Result<std::collections::HashSet<u64>, Error> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT job_id FROM insights_seen_jobs", ())
            .await?;
        let mut out = std::collections::HashSet::new();
        while let Some(row) = rows.next().await? {
            if let Ok(id) = u64::try_from(row.get::<i64>(0)?) {
                out.insert(id);
            }
        }
        Ok(out)
    }

    pub async fn list_all(&self) -> Result<Vec<HistoryRecord>, Error> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT id, job_id, state, completed_at_ms, provider, package_name, \
                 filename, destination, sanitized_source, size_bytes, integrity, digest, provider_id \
                 FROM insights_history ORDER BY completed_at_ms DESC, id DESC",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(decode_row(&row)?);
        }
        Ok(out)
    }

    pub async fn query(
        &self,
        filter: &HistoryFilter,
        check_presence: bool,
    ) -> Result<HistoryQueryResult, Error> {
        let all = self.list_all().await?;
        let total_records = all.len();
        let mut index = IdentityIndex::new();
        for rec in &all {
            index.insert(record_evidence(rec));
        }

        let mut matched = Vec::new();
        for rec in all {
            if !matches_basic(&rec, filter) {
                continue;
            }
            let report = index.lookup(&record_evidence(&rec));
            if filter.duplicates_only && report.duplicates.is_empty() {
                continue;
            }
            let presence = if check_presence || filter.missing_only {
                probe_presence(&rec.destination, rec.size_bytes)
            } else {
                FilePresence::Present
            };
            if filter.missing_only && presence != FilePresence::Missing {
                continue;
            }
            matched.push(HistoryView {
                record: rec,
                presence,
                duplicates: report.duplicates,
                weak_hints: report.hints,
            });
        }

        let matched_count = matched.len();
        let start = filter.offset.min(matched_count);
        let end = filter.limit.map_or(matched_count, |lim| {
            start.saturating_add(lim).min(matched_count)
        });
        let items = matched.into_iter().skip(start).take(end - start).collect();

        Ok(HistoryQueryResult {
            total_records,
            matched_count,
            items,
        })
    }

    pub async fn apply_retention(
        &self,
        policy: &RetentionPolicy,
        now_epoch_ms: u64,
    ) -> Result<usize, Error> {
        policy.validate()?;
        if policy.mode == RetentionMode::KeepAll && !policy.completed_only {
            return Ok(0);
        }
        let all = self.list_all().await?;
        let mut drop_ids: Vec<i64> = Vec::new();

        if policy.completed_only {
            for rec in &all {
                if rec.state != RecordState::Completed {
                    drop_ids.push(i64::try_from(rec.id).map_err(|_| Error::Corrupt)?);
                }
            }
        }

        match policy.mode {
            RetentionMode::KeepAll => {}
            RetentionMode::MaxEntries => {
                let keep = policy.max_entries.unwrap_or(usize::MAX);
                let mut kept = 0usize;
                for rec in &all {
                    let id = i64::try_from(rec.id).map_err(|_| Error::Corrupt)?;
                    if drop_ids.contains(&id) {
                        continue;
                    }
                    if kept < keep {
                        kept += 1;
                    } else {
                        drop_ids.push(id);
                    }
                }
            }
            RetentionMode::MaxAgeDays => {
                let days = u64::from(policy.max_age_days.unwrap_or(0));
                let cutoff = now_epoch_ms.saturating_sub(days.saturating_mul(86_400_000));
                for rec in &all {
                    if rec.completed_at_ms < cutoff {
                        let id = i64::try_from(rec.id).map_err(|_| Error::Corrupt)?;
                        if !drop_ids.contains(&id) {
                            drop_ids.push(id);
                        }
                    }
                }
            }
        }

        let removed = drop_ids.len();
        if removed == 0 {
            return Ok(0);
        }
        self.write(async |conn| {
            for id in drop_ids {
                conn.execute("DELETE FROM insights_history WHERE id = ?", [id])
                    .await?;
            }
            Ok(())
        })
        .await?;
        Ok(removed)
    }

    pub async fn forget_job(&self, job_id: u64) -> Result<bool, Error> {
        let id = i64::try_from(job_id).map_err(|_| Error::Corrupt)?;
        let conn = self.connect().await?;
        let changed = conn
            .execute("DELETE FROM insights_history WHERE job_id = ?", [id])
            .await?;
        Ok(changed > 0)
    }
}

#[must_use]
pub fn probe_presence(path: &Path, expected_size: Option<u64>) -> FilePresence {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => FilePresence::Missing,
        Err(_) => FilePresence::NotAFile,
        Ok(meta) if !meta.is_file() => FilePresence::NotAFile,
        Ok(meta) => {
            if let Some(expected) = expected_size
                && meta.len() != expected
            {
                return FilePresence::SizeChanged;
            }
            FilePresence::Present
        }
    }
}

#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn record_evidence(rec: &HistoryRecord) -> Evidence {
    Evidence {
        reference: format!("history:{}", rec.job_id),
        url: rec.sanitized_source.clone(),
        sha256: rec.digest.clone(),
        provider_id: rec.provider_id.clone(),
        filename: Some(rec.filename.clone()),
        size_bytes: rec.size_bytes,
    }
}

fn matches_basic(rec: &HistoryRecord, filter: &HistoryFilter) -> bool {
    if let Some(state) = filter.state
        && rec.state != state
    {
        return false;
    }
    if let Some(provider) = filter.provider
        && rec.provider != provider
    {
        return false;
    }
    if let Some(integrity) = filter.integrity
        && rec.integrity != integrity
    {
        return false;
    }
    if let Some(from) = filter.date_from_ms
        && rec.completed_at_ms < from
    {
        return false;
    }
    if let Some(to) = filter.date_to_ms
        && rec.completed_at_ms > to
    {
        return false;
    }
    if let Some(min) = filter.min_size
        && rec.size_bytes.unwrap_or(0) < min
    {
        return false;
    }
    if let Some(max) = filter.max_size
        && rec.size_bytes.is_none_or(|s| s > max)
    {
        return false;
    }
    if let Some(pkg) = filter.package.as_deref().filter(|s| !s.is_empty()) {
        let needle = pkg.to_ascii_lowercase();
        if !rec
            .package
            .as_deref()
            .is_some_and(|p| p.to_ascii_lowercase().contains(&needle))
        {
            return false;
        }
    }
    if let Some(name) = filter.filename.as_deref().filter(|s| !s.is_empty())
        && !rec
            .filename
            .to_ascii_lowercase()
            .contains(&name.to_ascii_lowercase())
    {
        return false;
    }
    if let Some(dest) = filter.destination.as_deref().filter(|s| !s.is_empty())
        && !rec
            .destination
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(&dest.to_ascii_lowercase())
    {
        return false;
    }
    if let Some(src) = filter.source.as_deref().filter(|s| !s.is_empty())
        && !rec
            .sanitized_source
            .to_ascii_lowercase()
            .contains(&src.to_ascii_lowercase())
    {
        return false;
    }
    if let Some(q) = filter.query.as_deref().filter(|s| !s.is_empty()) {
        let needle = q.to_ascii_lowercase();
        let hit = rec.filename.to_ascii_lowercase().contains(&needle)
            || rec
                .destination
                .to_string_lossy()
                .to_ascii_lowercase()
                .contains(&needle)
            || rec.sanitized_source.to_ascii_lowercase().contains(&needle)
            || rec
                .package
                .as_deref()
                .is_some_and(|p| p.to_ascii_lowercase().contains(&needle))
            || rec.provider.as_str().contains(&needle);
        if !hit {
            return false;
        }
    }
    true
}

async fn initialize(conn: &Connection) -> Result<(), Error> {
    let mut rows = conn.query("PRAGMA user_version", ()).await?;
    let version = rows.next().await?.map_or(Ok(0i64), |r| r.get::<i64>(0))?;
    match version {
        0 => {
            conn.execute(TABLE, ()).await?;
            conn.execute(IDX_JOB, ()).await?;
            conn.execute(IDX_TIME, ()).await?;
            conn.execute(SEEN_TABLE, ()).await?;
            conn.execute(&format!("PRAGMA user_version = {SCHEMA_VERSION}"), ())
                .await?;
            Ok(())
        }
        v if v == SCHEMA_VERSION => Ok(()),
        _ => Err(Error::InvalidSchema),
    }
}

async fn insert_one(conn: &Connection, rec: &HistoryRecord) -> Result<(), Error> {
    let job_id = i64::try_from(rec.job_id).map_err(|_| Error::Corrupt)?;
    let completed = i64::try_from(rec.completed_at_ms).map_err(|_| Error::Corrupt)?;
    let size = rec
        .size_bytes
        .map(i64::try_from)
        .transpose()
        .map_err(|_| Error::Corrupt)?;
    let dest = rec.destination.to_string_lossy().into_owned();
    conn.execute(
        "INSERT INTO insights_history \
         (job_id, state, completed_at_ms, provider, package_name, filename, destination, \
          sanitized_source, size_bytes, integrity, digest, provider_id) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) \
         ON CONFLICT(job_id) DO UPDATE SET \
          state = excluded.state, completed_at_ms = excluded.completed_at_ms, \
          provider = excluded.provider, package_name = excluded.package_name, \
          filename = excluded.filename, destination = excluded.destination, \
          sanitized_source = excluded.sanitized_source, size_bytes = excluded.size_bytes, \
          integrity = excluded.integrity, digest = excluded.digest, provider_id = excluded.provider_id",
        (
            job_id,
            rec.state.as_str(),
            completed,
            rec.provider.as_str(),
            rec.package.as_deref(),
            rec.filename.as_str(),
            dest.as_str(),
            rec.sanitized_source.as_str(),
            size,
            rec.integrity.as_str(),
            rec.digest.as_deref(),
            rec.provider_id.as_deref(),
        ),
    )
    .await?;
    conn.execute(
        "INSERT OR IGNORE INTO insights_seen_jobs (job_id) VALUES (?1)",
        [job_id],
    )
    .await?;
    Ok(())
}

fn decode_row(row: &Row) -> Result<HistoryRecord, Error> {
    let id = u64::try_from(row.get::<i64>(0)?).map_err(|_| Error::Corrupt)?;
    let job_id = u64::try_from(row.get::<i64>(1)?).map_err(|_| Error::Corrupt)?;
    let state = RecordState::parse(&row.get::<String>(2)?).ok_or(Error::Corrupt)?;
    let completed_at_ms = u64::try_from(row.get::<i64>(3)?).map_err(|_| Error::Corrupt)?;
    let provider = Provider::parse(&row.get::<String>(4)?).ok_or(Error::Corrupt)?;
    let package = row.get::<Option<String>>(5)?;
    let filename = row.get::<String>(6)?;
    let destination = PathBuf::from(row.get::<String>(7)?);
    let sanitized_source = row.get::<String>(8)?;
    let size_bytes = row
        .get::<Option<i64>>(9)?
        .map(u64::try_from)
        .transpose()
        .map_err(|_| Error::Corrupt)?;
    let integrity = IntegrityStatus::parse(&row.get::<String>(10)?).ok_or(Error::Corrupt)?;
    let digest = row.get::<Option<String>>(11)?;
    let provider_id = row.get::<Option<String>>(12)?;

    Ok(HistoryRecord {
        id,
        job_id,
        state,
        completed_at_ms,
        provider,
        package,
        filename,
        destination,
        sanitized_source,
        size_bytes,
        integrity,
        digest,
        provider_id,
    })
}

async fn load_package_map(packages: Option<&Packages>) -> HashMap<JobId, String> {
    let Some(pkgs) = packages else {
        return HashMap::new();
    };
    pkgs.assignments().await.map_or_else(
        |_| HashMap::new(),
        |m| m.into_iter().map(|(id, p)| (id, p.name)).collect(),
    )
}

async fn maybe_truncate_wal(conn: &Connection, db_path: &Path) {
    let wal = PathBuf::from(format!("{}-wal", db_path.display()));
    if fs::symlink_metadata(&wal).is_ok_and(|m| m.len() > WAL_TRUNCATE_BYTES) {
        let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", ()).await;
    }
}

fn lock_file(path: &Path) -> Result<fs::File, Error> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|e| Error::Io(e.to_string()))?;
    file.lock().map_err(|e| Error::Io(e.to_string()))?;
    Ok(file)
}
