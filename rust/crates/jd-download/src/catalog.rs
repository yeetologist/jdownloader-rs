mod history;
mod media;
use crate::{
    checkpoint::JobId,
    integrity::Digest,
    session_lock::{Handle, Session},
};
pub use history::HistoryEntry;
pub use media::{MediaJobRecord, MediaJobSpec};
use reqwest::Url;
use std::{
    fmt, fs, io,
    path::{Component, Path, PathBuf},
};
use turso::{Connection, Row, Value, transaction::TransactionBehavior};

const JOBS: &str = "CREATE TABLE catalog_jobs (id INTEGER PRIMARY KEY CHECK (id > 0), \
    url TEXT NOT NULL, output TEXT NOT NULL, digest TEXT, \
    state INTEGER NOT NULL CHECK (state BETWEEN 0 AND 5)) STRICT";
const OUTPUT: &str = "CREATE UNIQUE INDEX catalog_output ON catalog_jobs (output)";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Queued = 0,
    Running = 1,
    Paused = 2,
    Cancelled = 3,
    Completed = 4,
    Failed = 5,
}

impl State {
    fn permits(self, to: Self) -> bool {
        match self {
            Self::Queued => matches!(to, Self::Running | Self::Paused | Self::Cancelled),
            Self::Running => to != Self::Running,
            Self::Paused => matches!(to, Self::Queued | Self::Cancelled),
            Self::Failed => to == Self::Queued,
            Self::Cancelled | Self::Completed => false,
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct Job {
    pub id: JobId,
    pub url: String,
    pub output: PathBuf,
    pub digest: Option<Digest>,
    pub state: State,
}

impl fmt::Debug for Job {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Job")
            .field("id", &self.id)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    InvalidUrl,
    InvalidOutput,
    InvalidTransition,
    Duplicate,
    Stale,
    Corrupt,
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local catalog file",
            Self::InvalidSchema => "unsupported catalog schema",
            Self::InvalidUrl => "expected HTTP(S) URL without credentials, query or fragment",
            Self::InvalidOutput => "expected an absolute output file path",
            Self::InvalidTransition => "invalid catalog state transition",
            Self::Duplicate => "output already reserved by a catalog job",
            Self::Stale => "catalog job missing or state changed",
            Self::Corrupt => "invalid stored catalog job",
            Self::Database => "catalog database operation failed",
        })
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Catalog(String);

impl Catalog {
    pub async fn open(path: &Path) -> Result<Self> {
        let catalog = Self(local_name(path)?.to_owned());
        catalog.write(initialize).await?;
        Ok(catalog)
    }

    async fn write<T>(&self, apply: impl AsyncFnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        match apply(&tx).await {
            Ok(value) => {
                tx.commit().await?;
                conn.compact().await;
                Ok(value)
            }
            Err(error) => {
                tx.finish().await?;
                Err(error)
            }
        }
    }

    async fn connect(&self) -> Result<Handle> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    pub async fn add(&self, url: &str, output: &Path, digest: Option<Digest>) -> Result<Job> {
        validate_url(url)?;
        let output = destination(output)?;
        let id = self
            .write(async |conn| {
                let highest = conn
                    .prepare(
                        "SELECT max(coalesce((SELECT max(id) FROM catalog_jobs), 0), \
                         coalesce((SELECT max(job) FROM catalog_history), 0))",
                    )
                    .await?
                    .query_row(())
                    .await?
                    .get::<i64>(0)?;
                let id = highest.checked_add(1).ok_or(Error::Database)?;
                let insert = "INSERT INTO catalog_jobs (id, url, output, digest, state) \
                              VALUES (?, ?, ?, ?, ?) ON CONFLICT(output) DO NOTHING";
                let changed = conn
                    .execute(
                        insert,
                        (
                            id,
                            url,
                            output.to_str().ok_or(Error::InvalidOutput)?,
                            digest.map(|d| d.to_string()),
                            State::Queued as i64,
                        ),
                    )
                    .await?;
                if changed == 0 {
                    return Err(Error::Duplicate);
                }
                job_id(id)
            })
            .await?;
        Ok(Job {
            id,
            url: url.to_owned(),
            output,
            digest,
            state: State::Queued,
        })
    }

    pub async fn list(&self) -> Result<Vec<Job>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT id, url, output, digest, state FROM catalog_jobs ORDER BY id",
                (),
            )
            .await?;
        let mut jobs = Vec::new();
        while let Some(row) = rows.next().await? {
            jobs.push(decode(&row).map_err(|_| Error::Corrupt)?);
        }
        Ok(jobs)
    }

    pub async fn transition(&self, id: JobId, from: State, to: State) -> Result<()> {
        if !from.permits(to) {
            return Err(Error::InvalidTransition);
        }
        let id = i64::try_from(id.0).map_err(|_| Error::Stale)?;
        self.write(async |conn| {
            let changed = conn
                .execute(
                    "UPDATE catalog_jobs SET state = ? WHERE id = ? AND state = ?",
                    [to as i64, id, from as i64],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Stale);
            }
            if matches!(to, State::Cancelled | State::Completed | State::Failed) {
                history::record(conn, id).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn history(&self) -> Result<Vec<HistoryEntry>> {
        history::list(&*self.connect().await?).await
    }

    pub async fn forget(&self, id: JobId) -> Result<()> {
        let id = i64::try_from(id.0).map_err(|_| Error::Stale)?;
        self.write(async |conn| {
            let mut rows = conn
                .query("SELECT state FROM catalog_jobs WHERE id = ?", [id])
                .await?;
            let state = rows.next().await?.ok_or(Error::Stale)?.get::<i64>(0)?;
            drop(rows);
            if !matches!(state, 3 | 4) {
                return Err(Error::InvalidTransition);
            }
            let changed = conn
                .execute(
                    "DELETE FROM catalog_jobs WHERE id = ? AND state = ? AND EXISTS \
                     (SELECT 1 FROM catalog_history WHERE job = ? AND state = ?)",
                    [id, state, id, state],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Corrupt);
            }
            media::remove(conn, id).await?;
            Ok(())
        })
        .await
    }

    pub async fn add_media(&self, spec: &MediaJobSpec, output: &Path) -> Result<Job> {
        let parsed = media::validate_media_url(&spec.public_url)?;
        let placeholder = media::placeholder_url(&parsed, &spec.extractor, &spec.media_id)?;
        validate_url(&placeholder)?;
        let output = destination(output)?;
        let id = self
            .write(async |conn| {
                let highest = conn
                    .prepare(
                        "SELECT max(coalesce((SELECT max(id) FROM catalog_jobs), 0),                          coalesce((SELECT max(job) FROM catalog_history), 0))",
                    )
                    .await?
                    .query_row(())
                    .await?
                    .get::<i64>(0)?;
                let id = highest.checked_add(1).ok_or(Error::Database)?;
                let insert = "INSERT INTO catalog_jobs (id, url, output, digest, state)                               VALUES (?, ?, ?, ?, ?) ON CONFLICT(output) DO NOTHING";
                let changed = conn
                    .execute(
                        insert,
                        (
                            id,
                            placeholder.as_str(),
                            output.to_str().ok_or(Error::InvalidOutput)?,
                            Option::<String>::None,
                            State::Queued as i64,
                        ),
                    )
                    .await?;
                if changed == 0 {
                    return Err(Error::Duplicate);
                }
                media::insert(conn, id, spec).await?;
                job_id(id)
            })
            .await?;
        Ok(Job {
            id,
            url: placeholder,
            output,
            digest: None,
            state: State::Queued,
        })
    }

    pub async fn list_media(&self) -> Result<Vec<MediaJobRecord>> {
        media::list(&*self.connect().await?).await
    }

    pub async fn get_media(&self, id: JobId) -> Result<Option<MediaJobRecord>> {
        let id = i64::try_from(id.0).map_err(|_| Error::Stale)?;
        media::get(&*self.connect().await?, id).await
    }

    pub async fn update_output(&self, id: JobId, output: &Path) -> Result<PathBuf> {
        let output = destination(output)?;
        let out_str = output.to_str().ok_or(Error::InvalidOutput)?.to_owned();
        let raw_id = i64::try_from(id.0).map_err(|_| Error::Stale)?;
        self.write(async |conn| {
            let mut rows = conn
                .query(
                    "SELECT state, output FROM catalog_jobs WHERE id = ?",
                    [raw_id],
                )
                .await?;
            let row = rows.next().await?.ok_or(Error::Stale)?;
            let state = row.get::<i64>(0)?;
            let current = row.get::<String>(1)?;
            drop(rows);
            if !matches!(state, 0 | 2 | 5) {
                return Err(Error::InvalidTransition);
            }
            if current == out_str {
                return Ok(output.clone());
            }
            let mut dup = conn
                .query(
                    "SELECT 1 FROM catalog_jobs WHERE output = ? AND id != ? LIMIT 1",
                    (out_str.as_str(), raw_id),
                )
                .await?;
            if dup.next().await?.is_some() {
                return Err(Error::Duplicate);
            }
            drop(dup);
            let changed = conn
                .execute(
                    "UPDATE catalog_jobs SET output = ? WHERE id = ? AND state = ?",
                    (out_str.as_str(), raw_id, state),
                )
                .await?;
            if changed != 1 {
                return Err(Error::Stale);
            }
            Ok(output.clone())
        })
        .await
    }

    pub async fn reset_to_queued(&self, id: JobId) -> Result<()> {
        let raw_id = i64::try_from(id.0).map_err(|_| Error::Stale)?;
        self.write(async |conn| {
            let mut rows = conn
                .query("SELECT state FROM catalog_jobs WHERE id = ?", [raw_id])
                .await?;
            let state = rows.next().await?.ok_or(Error::Stale)?.get::<i64>(0)?;
            drop(rows);
            if state == State::Running as i64 {
                return Err(Error::InvalidTransition);
            }
            let changed = conn
                .execute(
                    "UPDATE catalog_jobs SET state = ? WHERE id = ? AND state = ?",
                    [State::Queued as i64, raw_id, state],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Stale);
            }
            Ok(())
        })
        .await
    }

    pub async fn remove_inactive(&self, id: JobId) -> Result<Job> {
        let raw_id = i64::try_from(id.0).map_err(|_| Error::Stale)?;
        self.write(async |conn| {
            let mut rows = conn
                .query(
                    "SELECT id, url, output, digest, state FROM catalog_jobs WHERE id = ?",
                    [raw_id],
                )
                .await?;
            let row = rows.next().await?.ok_or(Error::Stale)?;
            let job = decode(&row)?;
            drop(rows);
            if job.state == State::Running {
                return Err(Error::InvalidTransition);
            }
            let changed = conn
                .execute(
                    "DELETE FROM catalog_jobs WHERE id = ? AND state = ?",
                    [raw_id, job.state as i64],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Stale);
            }
            Ok(job)
        })
        .await
    }
}

fn local_name(path: &Path) -> Result<&str> {
    let name = path.to_str().ok_or(Error::InvalidPath)?;
    if name.is_empty()
        || name == ":memory:"
        || name.starts_with("file:")
        || name.contains(['?', '#', '\0'])
        || name.contains("://")
    {
        return Err(Error::InvalidPath);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(name),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            for suffix in ["-wal", "-shm", "-journal"] {
                if Path::new(&format!("{name}{suffix}"))
                    .try_exists()
                    .map_err(|_| Error::InvalidPath)?
                {
                    return Err(Error::InvalidPath);
                }
            }
            Ok(name)
        }
        _ => Err(Error::InvalidPath),
    }
}

async fn initialize(conn: &Connection) -> Result<()> {
    let version = conn
        .prepare("PRAGMA user_version")
        .await?
        .query_row(())
        .await?
        .get::<i64>(0)?;
    let mut schema = conn
        .query("SELECT sql FROM sqlite_schema ORDER BY name", ())
        .await?;
    let expected: &[&str] = match version {
        0 => &[],
        1 => &[JOBS, OUTPUT],
        2 => &[history::TABLE, history::INDEX, JOBS, OUTPUT],
        3 => &[
            history::TABLE,
            history::INDEX,
            JOBS,
            media::TABLE,
            media::DEDUP_INDEX,
            OUTPUT,
        ],
        _ => return Err(Error::InvalidSchema),
    };
    for &statement in expected {
        let row = schema.next().await?.ok_or(Error::InvalidSchema)?;
        if row.get::<String>(0)? != statement {
            return Err(Error::InvalidSchema);
        }
    }
    if schema.next().await?.is_some() {
        return Err(Error::InvalidSchema);
    }
    drop(schema);
    if version == 0 {
        conn.execute(JOBS, ()).await?;
        conn.execute(OUTPUT, ()).await?;
    }
    if version == 1 {
        let mut rows = conn
            .query(
                "SELECT id, url, output, digest, state FROM catalog_jobs",
                (),
            )
            .await?;
        while let Some(row) = rows.next().await? {
            decode(&row).map_err(|_| Error::Corrupt)?;
        }
    }
    if version < 2 {
        history::migrate(conn).await?;
    }
    if version < 3 {
        media::migrate(conn).await?;
    }
    Ok(())
}

fn validate_url(input: &str) -> Result<()> {
    let (_, rest) = input.split_once("://").ok_or(Error::InvalidUrl)?;
    let authority = rest.split('/').next().ok_or(Error::InvalidUrl)?;
    if authority.is_empty()
        || authority.contains('@')
        || input.contains(['\\', '#'])
        || input.chars().any(|c| c.is_control() || c == ' ')
    {
        return Err(Error::InvalidUrl);
    }
    let url = Url::parse(input).map_err(|_| Error::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    if input.contains('?') || url.query().is_some() {
        let allowed = crate::googledrive::canonical(&url)
            .or_else(|| crate::templates::canonical(&url))
            .or_else(|| crate::hosts::canonical(&url))
            .is_some_and(|canon| canon.as_str() == input);
        if !allowed {
            return Err(Error::InvalidUrl);
        }
    }
    Ok(())
}

fn destination(path: &Path) -> Result<PathBuf> {
    let text = path.to_str().ok_or(Error::InvalidOutput)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::InvalidOutput)?;
    if !path.is_absolute()
        || text.contains('\0')
        || !text.ends_with(name)
        || path.components().any(|c| c == Component::ParentDir)
    {
        return Err(Error::InvalidOutput);
    }
    Ok(path.components().collect())
}

fn job_id(id: i64) -> Result<JobId> {
    if id <= 0 {
        return Err(Error::Corrupt);
    }
    Ok(JobId(id.cast_unsigned()))
}

fn decode(row: &Row) -> Result<Job> {
    let url = row.get::<String>(1)?;
    validate_url(&url)?;
    let stored = row.get::<String>(2)?;
    let output = destination(Path::new(&stored))?;
    if output.as_os_str() != stored.as_str() {
        return Err(Error::Corrupt);
    }
    let digest = match row.get_value(3)? {
        Value::Null => None,
        Value::Text(hex) => Some(hex.parse().map_err(|_| Error::Corrupt)?),
        _ => return Err(Error::Corrupt),
    };
    let state = match row.get::<i64>(4)? {
        0 => State::Queued,
        1 => State::Running,
        2 => State::Paused,
        3 => State::Cancelled,
        4 => State::Completed,
        5 => State::Failed,
        _ => return Err(Error::Corrupt),
    };
    Ok(Job {
        id: job_id(row.get(0)?)?,
        url,
        output,
        digest,
        state,
    })
}
