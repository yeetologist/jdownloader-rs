pub use crate::checkpoint::JobId;
use std::{fmt, fs, io, path::Path, time::Duration};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

const LEGACY: &str = "CREATE TABLE queue_pending (job INTEGER PRIMARY KEY, total INTEGER NOT NULL, ordinal INTEGER NOT NULL) STRICT";
const CLOCK: &str = "CREATE TABLE queue_clock (singleton INTEGER PRIMARY KEY CHECK (singleton = 1), \
    identity INTEGER NOT NULL, last_order INTEGER NOT NULL CHECK (last_order >= 0)) STRICT";
const JOBS: &str = "CREATE TABLE queue_jobs (job INTEGER PRIMARY KEY, \
    priority INTEGER NOT NULL CHECK (priority BETWEEN -2147483648 AND 2147483647), \
    total INTEGER NOT NULL CHECK (total >= 0), ordinal INTEGER NOT NULL CHECK (ordinal > 0), \
    state INTEGER NOT NULL CHECK (state IN (0, 1, 2)), \
    attempt INTEGER NOT NULL CHECK (attempt >= 0 AND (state = 0 OR attempt > 0))) STRICT";
const ORDER: &str = "CREATE UNIQUE INDEX queue_order ON queue_jobs (ordinal)";
const READY: &str = "CREATE INDEX queue_ready ON queue_jobs (state, priority DESC, ordinal)";
const SCHEMA: [&str; 4] = [CLOCK, JOBS, ORDER, READY];

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum State {
    Pending = 0,
    Claimed = 1,
    Complete = 2,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct Entry {
    pub job: JobId,
    pub priority: i32,
    pub total: u64,
    pub order: u64,
    pub state: State,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct Claim {
    entry: Entry,
    identity: i64,
    attempt: i64,
}

impl Claim {
    #[must_use]
    pub fn entry(self) -> Entry {
        self.entry
    }
}

#[derive(Debug)]
pub enum Error {
    File(io::Error),
    Database(turso::Error),
    InvalidPath,
    InvalidSchema,
    UnsupportedVersion(i64),
    Corrupt,
    Duplicate,
    OutOfRange,
    Exhausted,
    Stale,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::File(_) => "queue file access failed",
            Self::Database(_) => "queue database operation failed",
            Self::InvalidPath => "expected a dedicated local queue file",
            Self::InvalidSchema => "unexpected queue schema",
            Self::UnsupportedVersion(v) => {
                return write!(f, "unsupported queue schema version {v}");
            }
            Self::Corrupt => "invalid stored queue state",
            Self::Duplicate => "job already queued",
            Self::OutOfRange => "job total exceeds database range",
            Self::Exhausted => "queue counter exhausted",
            Self::Stale => "claim is not current for this queue",
        })
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(e) => Some(e),
            Self::Database(e) => Some(e),
            _ => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(e: turso::Error) -> Self {
        Self::Database(e)
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::File(e)
    }
}
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Queue(Database);

impl Queue {
    pub async fn create(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let name = local_name(path)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            if Path::new(&format!("{name}{suffix}")).try_exists()? {
                return Err(Error::InvalidPath);
            }
        }
        fs::File::create_new(path)?;
        let queue = Self(Builder::new_local(name).build().await?);
        queue
            .write(async |conn| initialize(conn, false).await)
            .await?;
        Ok(queue)
    }

    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let name = local_name(path)?;
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(Error::InvalidPath);
        }
        let queue = Self(Builder::new_local(name).build().await?);
        queue
            .write(async |conn| {
                match scalar(conn, "PRAGMA user_version").await? {
                    1 => {
                        validate_schema(conn, &[LEGACY]).await?;
                        initialize(conn, true).await?;
                    }
                    2 => validate_schema(conn, &SCHEMA).await?,
                    v => return Err(Error::UnsupportedVersion(v)),
                }
                let last = scalar(
                    conn,
                    "SELECT coalesce((SELECT last_order FROM queue_clock WHERE singleton = 1), -1)",
                )
                .await?;
                if last < scalar(conn, "SELECT coalesce(max(ordinal), 0) FROM queue_jobs").await? {
                    return Err(Error::Corrupt);
                }
                Ok(())
            })
            .await?;
        Ok(queue)
    }

    async fn write<T>(&self, apply: impl AsyncFnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.0.connect()?;
        conn.busy_timeout(Duration::from_secs(2))?;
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

    pub async fn read(&self, job: JobId) -> Result<Option<Entry>> {
        load(&self.0.connect()?, job).await
    }

    pub async fn enqueue(&self, job: JobId, priority: i32, total: u64) -> Result<Entry> {
        let size = i64::try_from(total).map_err(|_| Error::OutOfRange)?;
        self.write(async move |conn| {
            if load(conn, job).await?.is_some() {
                return Err(Error::Duplicate);
            }
            let order = next_order(conn).await?;
            let changed = conn
                .execute(
                    "INSERT INTO queue_jobs (job, priority, total, ordinal, state, attempt) \
                     VALUES (?, ?, ?, ?, 0, 0)",
                    [job.0.cast_signed(), i64::from(priority), size, order],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Corrupt);
            }
            Ok(Entry {
                job,
                priority,
                total,
                order: order.cast_unsigned(),
                state: State::Pending,
            })
        })
        .await
    }

    pub async fn claim(&self) -> Result<Option<Claim>> {
        self.write(async |conn| {
            let mut rows = conn
                .query(
                    "SELECT job, attempt FROM queue_jobs WHERE state = 0 \
                     ORDER BY priority DESC, ordinal ASC LIMIT 1",
                    (),
                )
                .await?;
            let Some(row) = rows.next().await? else {
                return Ok(None);
            };
            drop(rows);
            let id = row.get::<i64>(0)?;
            let attempt = row.get::<i64>(1)?.checked_add(1).ok_or(Error::Exhausted)?;
            let identity =
                scalar(conn, "SELECT identity FROM queue_clock WHERE singleton = 1").await?;
            let changed = conn
                .execute(
                    "UPDATE queue_jobs SET state = 1, attempt = ? WHERE job = ? AND state = 0",
                    [attempt, id],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Corrupt);
            }
            let entry = load(conn, JobId(id.cast_unsigned()))
                .await?
                .ok_or(Error::Corrupt)?;
            Ok(Some(Claim {
                entry,
                identity,
                attempt,
            }))
        })
        .await
    }

    pub async fn complete(&self, claim: Claim) -> Result<()> {
        self.write(async move |conn| release(conn, claim, State::Complete).await)
            .await
    }

    pub async fn requeue(&self, claim: Claim) -> Result<()> {
        self.write(async move |conn| {
            release(conn, claim, State::Pending).await?;
            let order = next_order(conn).await?;
            let changed = conn
                .execute(
                    "UPDATE queue_jobs SET ordinal = ? WHERE job = ?",
                    [order, claim.entry.job.0.cast_signed()],
                )
                .await?;
            if changed != 1 {
                return Err(Error::Corrupt);
            }
            Ok(())
        })
        .await
    }

    pub async fn recover_interrupted(&self) -> Result<u64> {
        self.write(async |conn| {
            Ok(conn
                .execute("UPDATE queue_jobs SET state = 0 WHERE state = 1", ())
                .await?)
        })
        .await
    }
}

async fn release(conn: &Connection, claim: Claim, state: State) -> Result<()> {
    let changed = conn
        .execute(
            "UPDATE queue_jobs SET state = ? WHERE job = ? AND state = 1 AND attempt = ? \
             AND (SELECT identity FROM queue_clock WHERE singleton = 1) = ?",
            [
                state as i64,
                claim.entry.job.0.cast_signed(),
                claim.attempt,
                claim.identity,
            ],
        )
        .await?;
    if changed != 1 {
        return Err(Error::Stale);
    }
    Ok(())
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
    Ok(name)
}

async fn initialize(conn: &Connection, migrate: bool) -> Result<()> {
    for sql in SCHEMA {
        conn.execute(sql, ()).await?;
    }
    if migrate {
        conn.execute(
            "INSERT INTO queue_jobs (job, priority, total, ordinal, state, attempt) \
             SELECT job, 0, total, ordinal, 0, 0 FROM queue_pending",
            (),
        )
        .await?;
        conn.execute("DROP TABLE queue_pending", ()).await?;
    }
    conn.execute(
        "INSERT INTO queue_clock SELECT 1, random(), coalesce(max(ordinal), 0) FROM queue_jobs",
        (),
    )
    .await?;
    conn.execute("PRAGMA user_version = 2", ()).await?;
    Ok(())
}

async fn validate_schema(conn: &Connection, schema: &[&str]) -> Result<()> {
    let mut rows = conn
        .query("SELECT sql FROM sqlite_schema ORDER BY name", ())
        .await?;
    for expected in schema {
        let row = rows.next().await?.ok_or(Error::InvalidSchema)?;
        if row.get::<String>(0)? != *expected {
            return Err(Error::InvalidSchema);
        }
    }
    if rows.next().await?.is_some() {
        return Err(Error::InvalidSchema);
    }
    Ok(())
}

async fn scalar(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.prepare(sql).await?.query_row(()).await?.get(0)?)
}

async fn next_order(conn: &Connection) -> Result<i64> {
    let next = scalar(
        conn,
        "SELECT last_order FROM queue_clock WHERE singleton = 1",
    )
    .await?
    .checked_add(1)
    .ok_or(Error::Exhausted)?;
    if conn
        .execute(
            "UPDATE queue_clock SET last_order = ? WHERE singleton = 1",
            [next],
        )
        .await?
        != 1
    {
        return Err(Error::Corrupt);
    }
    Ok(next)
}

async fn load(conn: &Connection, job: JobId) -> Result<Option<Entry>> {
    let mut rows = conn
        .query(
            "SELECT priority, total, ordinal, state FROM queue_jobs WHERE job = ?",
            [job.0.cast_signed()],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let state = match row.get::<i64>(3)? {
        0 => State::Pending,
        1 => State::Claimed,
        2 => State::Complete,
        _ => return Err(Error::Corrupt),
    };
    Ok(Some(Entry {
        job,
        priority: i32::try_from(row.get::<i64>(0)?).map_err(|_| Error::Corrupt)?,
        total: u64::try_from(row.get::<i64>(1)?).map_err(|_| Error::Corrupt)?,
        order: u64::try_from(row.get::<i64>(2)?).map_err(|_| Error::Corrupt)?,
        state,
    }))
}
