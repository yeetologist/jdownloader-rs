use std::{fmt, fs, io, path::Path, time::Duration};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

const CLOCK: &str = "CREATE TABLE checkpoint_clock (\
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1), \
    generation INTEGER NOT NULL CHECK (generation >= 0)) STRICT";
const JOBS: &str = "CREATE TABLE checkpoints (\
    job INTEGER PRIMARY KEY, \
    total INTEGER NOT NULL CHECK (total >= 0), \
    prefix INTEGER NOT NULL CHECK (prefix >= 0 AND prefix <= total), \
    generation INTEGER NOT NULL CHECK (generation > 0)) STRICT";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct JobId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generation(i64);

impl Generation {
    #[must_use]
    pub fn value(self) -> u64 {
        self.0.cast_unsigned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checkpoint {
    pub job: JobId,
    pub total: u64,
    pub prefix: u64,
    pub generation: Generation,
}

#[derive(Debug)]
pub enum Error {
    File(io::Error),
    InvalidPath,
    Database(turso::Error),
    UnsupportedVersion(i64),
    InvalidSchema,
    Corrupt,
    Exhausted,
    Duplicate,
    Missing,
    Stale,
    Regression,
    OutOfRange,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::File(_) => "checkpoint file access failed",
            Self::InvalidPath => "expected a dedicated local checkpoint file",
            Self::Database(_) => "checkpoint database operation failed",
            Self::UnsupportedVersion(v) => {
                return write!(f, "unsupported checkpoint schema version {v}");
            }
            Self::InvalidSchema => "unexpected checkpoint schema",
            Self::Corrupt => "invalid stored checkpoint state",
            Self::Exhausted => "checkpoint generation exhausted",
            Self::Duplicate => "checkpoint already exists",
            Self::Missing => "checkpoint not found",
            Self::Stale => "stale checkpoint generation",
            Self::Regression => "durable prefix would decrease",
            Self::OutOfRange => "checkpoint length exceeds total or database range",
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
pub struct Repository(Database);

impl Repository {
    pub async fn create(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let name = local_name(path)?;
        for suffix in ["-wal", "-shm", "-journal"] {
            if Path::new(&format!("{name}{suffix}")).try_exists()? {
                return Err(Error::InvalidPath);
            }
        }
        fs::File::create_new(path)?;
        let repo = Self(Builder::new_local(name).build().await?);
        repo.write(async |conn| {
            conn.execute(CLOCK, ()).await?;
            conn.execute(JOBS, ()).await?;
            conn.execute("INSERT INTO checkpoint_clock VALUES (1, 0)", ())
                .await?;
            conn.execute("PRAGMA user_version = 1", ()).await?;
            Ok(())
        })
        .await?;
        Ok(repo)
    }

    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let name = local_name(path)?;
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(Error::InvalidPath);
        }
        let repo = Self(Builder::new_local(name).build().await?);
        let conn = repo.0.connect()?;
        let version = scalar(&conn, "PRAGMA user_version").await?;
        if version != 1 {
            return Err(Error::UnsupportedVersion(version));
        }
        let mut rows = conn
            .query("SELECT sql FROM sqlite_schema ORDER BY name", ())
            .await?;
        for expected in [CLOCK, JOBS] {
            let sql = rows
                .next()
                .await?
                .ok_or(Error::InvalidSchema)?
                .get::<String>(0)?;
            if sql != expected {
                return Err(Error::InvalidSchema);
            }
        }
        if rows.next().await?.is_some() {
            return Err(Error::InvalidSchema);
        }
        let latest = clock(&conn).await?;
        let highest = scalar(
            &conn,
            "SELECT coalesce(max(generation), 0) FROM checkpoints",
        )
        .await?;
        if highest > latest {
            return Err(Error::Corrupt);
        }
        Ok(repo)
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

    pub async fn read(&self, job: JobId) -> Result<Option<Checkpoint>> {
        load(&self.0.connect()?, job).await
    }

    pub async fn insert(&self, job: JobId, total: u64) -> Result<Checkpoint> {
        let size = i64::try_from(total).map_err(|_| Error::OutOfRange)?;
        self.write(async move |conn| {
            if load(conn, job).await?.is_some() {
                return Err(Error::Duplicate);
            }
            let generation = next_generation(conn).await?;
            let changed = conn
                .execute(
                    "INSERT INTO checkpoints(job,total,prefix,generation) VALUES (?, ?, 0, ?)",
                    [job.0.cast_signed(), size, generation.0],
                )
                .await?;
            require_one(changed)?;
            Ok(Checkpoint {
                job,
                total,
                prefix: 0,
                generation,
            })
        })
        .await
    }

    pub async fn advance(
        &self,
        job: JobId,
        expected: Generation,
        prefix: u64,
    ) -> Result<Checkpoint> {
        self.write(async move |conn| {
            let old = current(conn, job, expected).await?;
            if prefix < old.prefix {
                return Err(Error::Regression);
            }
            if prefix > old.total {
                return Err(Error::OutOfRange);
            }
            let generation = next_generation(conn).await?;
            let changed = conn
                .execute(
                    "UPDATE checkpoints SET prefix = ?, generation = ? \
                     WHERE job = ? AND generation = ?",
                    [
                        prefix.cast_signed(),
                        generation.0,
                        job.0.cast_signed(),
                        expected.0,
                    ],
                )
                .await?;
            require_one(changed)?;
            Ok(Checkpoint {
                prefix,
                generation,
                ..old
            })
        })
        .await
    }

    pub async fn delete(&self, job: JobId, expected: Generation) -> Result<()> {
        self.write(async move |conn| {
            current(conn, job, expected).await?;
            require_one(
                conn.execute(
                    "DELETE FROM checkpoints WHERE job = ? AND generation = ?",
                    [job.0.cast_signed(), expected.0],
                )
                .await?,
            )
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
    Ok(name)
}

async fn scalar(conn: &Connection, sql: &str) -> Result<i64> {
    Ok(conn.prepare(sql).await?.query_row(()).await?.get(0)?)
}

async fn clock(conn: &Connection) -> Result<i64> {
    let value = scalar(
        conn,
        "SELECT generation FROM checkpoint_clock WHERE singleton = 1",
    )
    .await?;
    if value < 0 {
        return Err(Error::Corrupt);
    }
    Ok(value)
}

async fn next_generation(conn: &Connection) -> Result<Generation> {
    let next = clock(conn).await?.checked_add(1).ok_or(Error::Exhausted)?;
    require_one(
        conn.execute(
            "UPDATE checkpoint_clock SET generation = ? WHERE singleton = 1",
            [next],
        )
        .await?,
    )?;
    Ok(Generation(next))
}

fn require_one(count: u64) -> Result<()> {
    if count == 1 {
        Ok(())
    } else {
        Err(Error::Corrupt)
    }
}

async fn current(conn: &Connection, job: JobId, expected: Generation) -> Result<Checkpoint> {
    let row = load(conn, job).await?.ok_or(Error::Missing)?;
    if row.generation != expected {
        return Err(Error::Stale);
    }
    Ok(row)
}

async fn load(conn: &Connection, job: JobId) -> Result<Option<Checkpoint>> {
    let mut rows = conn
        .query(
            "SELECT total, prefix, generation, \
             (SELECT generation FROM checkpoint_clock WHERE singleton = 1) \
             FROM checkpoints WHERE job = ?",
            [job.0.cast_signed()],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let total = row.get::<i64>(0)?;
    let prefix = row.get::<i64>(1)?;
    let generation = row.get::<i64>(2)?;
    if prefix < 0 || prefix > total || generation <= 0 || generation > row.get::<i64>(3)? {
        return Err(Error::Corrupt);
    }
    Ok(Some(Checkpoint {
        job,
        total: total.cast_unsigned(),
        prefix: prefix.cast_unsigned(),
        generation: Generation(generation),
    }))
}
