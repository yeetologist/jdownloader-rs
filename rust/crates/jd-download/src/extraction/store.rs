use super::{Cleanup, Entry, Settings, Status, identity::Volume};
use crate::session_lock::{Handle, Session};
use std::{fmt, path::Path, path::PathBuf};
use turso::{Connection, Row, transaction::TransactionBehavior};

const ENTRIES: &str = "CREATE TABLE extraction_entries (id INTEGER PRIMARY KEY, \
    source TEXT NOT NULL, package TEXT NOT NULL, host TEXT NOT NULL, status TEXT NOT NULL, \
    detail TEXT NOT NULL, dest TEXT NOT NULL, stage TEXT NOT NULL, identity TEXT NOT NULL, \
    attempts INTEGER NOT NULL, processed INTEGER NOT NULL, total INTEGER NOT NULL, \
    cancel INTEGER NOT NULL) STRICT";
const SOURCES: &str = "CREATE UNIQUE INDEX extraction_sources ON extraction_entries (source)";
const STATUSES: &str = "CREATE INDEX extraction_statuses ON extraction_entries (status, id)";
const SETTINGS: &str = "CREATE TABLE extraction_settings (name TEXT PRIMARY KEY, \
    value TEXT NOT NULL) STRICT";
const WAL_LIMIT: u64 = 1024 * 1024;
const COLUMNS: &str = "id, source, package, host, status, detail, dest, stage, identity, \
    attempts, processed, total, cancel";

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    InvalidSetting,
    Corrupt,
    Missing,
    Busy,
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local extraction database file",
            Self::InvalidSchema => "unsupported extraction queue schema",
            Self::InvalidSetting => "invalid extraction setting",
            Self::Corrupt => "invalid stored extraction entry",
            Self::Missing => "extraction entry not found",
            Self::Busy => "extraction entry is not in a state that permits this action",
            Self::Database => "extraction database operation failed",
        })
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(_: turso::Error) -> Self {
        Self::Database
    }
}

impl From<crate::packages::Error> for Error {
    fn from(_: crate::packages::Error) -> Self {
        Self::InvalidPath
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone)]
pub struct Store(String);

#[derive(Clone, Copy, Default)]
pub struct Fields<'a> {
    pub dest: Option<&'a Path>,
    pub stage: Option<&'a Path>,
    pub identity: Option<&'a [Volume]>,
}

fn text(path: &Path) -> Result<&str> {
    let value = path.to_str().ok_or(Error::InvalidPath)?;
    if value.chars().any(char::is_control) {
        return Err(Error::InvalidPath);
    }
    Ok(value)
}

fn optional(value: String) -> Option<PathBuf> {
    (!value.is_empty()).then(|| PathBuf::from(value))
}

fn decode(row: &Row) -> Result<Entry> {
    let number = |index: usize| -> Result<u64> {
        u64::try_from(row.get::<i64>(index)?).map_err(|_| Error::Corrupt)
    };
    let identity: Vec<Volume> =
        serde_json::from_str(&row.get::<String>(8)?).map_err(|_| Error::Corrupt)?;
    Ok(Entry {
        id: number(0)?,
        source: PathBuf::from(row.get::<String>(1)?),
        package: row.get(2)?,
        host: row.get(3)?,
        status: row.get::<String>(4)?.parse()?,
        detail: row.get(5)?,
        dest: optional(row.get(6)?),
        stage: optional(row.get(7)?),
        identity,
        attempts: u32::try_from(number(9)?).map_err(|_| Error::Corrupt)?,
        processed: number(10)?,
        total: number(11)?,
        cancel: number(12)? != 0,
    })
}

fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl Store {
    pub async fn open(path: &Path) -> Result<Self> {
        let store = Self(crate::packages::local_name(path)?.to_owned());
        store.write(initialize).await?;
        Ok(store)
    }

    async fn connect(&self) -> Result<Handle> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    async fn compact(&self, conn: &Connection) {
        let wal = std::fs::metadata(format!("{}-wal", self.0)).map_or(0, |meta| meta.len());
        if wal > WAL_LIMIT {
            let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE)", ()).await;
        }
    }

    async fn write<T>(&self, apply: impl AsyncFnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        match apply(&tx).await {
            Ok(value) => {
                tx.commit().await?;
                self.compact(&conn).await;
                Ok(value)
            }
            Err(error) => {
                tx.finish().await?;
                Err(error)
            }
        }
    }

    pub async fn settings(&self) -> Result<Settings> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT name, value FROM extraction_settings", ())
            .await?;
        let mut settings = Settings::default();
        while let Some(row) = rows.next().await? {
            apply_setting(
                &mut settings,
                &row.get::<String>(0)?,
                &row.get::<String>(1)?,
            )
            .map_err(|_| Error::Corrupt)?;
        }
        Ok(settings)
    }

    pub async fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        apply_setting(&mut Settings::default(), key, value)?;
        let conn = self.connect().await?;
        conn.execute(
            "INSERT INTO extraction_settings (name, value) VALUES (?, ?) \
                 ON CONFLICT(name) DO UPDATE SET value = excluded.value",
            (key, value),
        )
        .await?;
        self.compact(&conn).await;
        Ok(())
    }

    pub async fn insert(
        &self,
        source: &Path,
        package: &str,
        host: &str,
        status: Status,
        detail: &str,
    ) -> Result<(u64, bool)> {
        let source = text(source)?.to_owned();
        let (package, host, detail) = (package.to_owned(), host.to_owned(), detail.to_owned());
        self.write(async move |conn| {
            if let Some(row) = conn
                .query(
                    "SELECT id FROM extraction_entries WHERE source = ?",
                    [source.as_str()],
                )
                .await?
                .next()
                .await?
            {
                let id = u64::try_from(row.get::<i64>(0)?).map_err(|_| Error::Corrupt)?;
                return Ok((id, false));
            }
            conn.execute(
                "INSERT INTO extraction_entries (source, package, host, status, detail, dest, \
                 stage, identity, attempts, processed, total, cancel) \
                 VALUES (?, ?, ?, ?, ?, '', '', '[]', 0, 0, 0, 0)",
                (
                    source.as_str(),
                    package.as_str(),
                    host.as_str(),
                    status.as_str(),
                    detail.as_str(),
                ),
            )
            .await?;
            let row = conn
                .query("SELECT last_insert_rowid()", ())
                .await?
                .next()
                .await?
                .ok_or(Error::Database)?;
            let id = u64::try_from(row.get::<i64>(0)?).map_err(|_| Error::Corrupt)?;
            Ok((id, true))
        })
        .await
    }

    pub async fn list(&self) -> Result<Vec<Entry>> {
        self.select("SELECT {} FROM extraction_entries ORDER BY id", ())
            .await
    }

    pub async fn with_status(&self, status: Status) -> Result<Vec<Entry>> {
        self.select(
            "SELECT {} FROM extraction_entries WHERE status = ? ORDER BY id",
            [status.as_str()],
        )
        .await
    }

    pub async fn get(&self, id: u64) -> Result<Entry> {
        self.select(
            "SELECT {} FROM extraction_entries WHERE id = ?",
            [signed(id)],
        )
        .await?
        .pop()
        .ok_or(Error::Missing)
    }

    async fn select(
        &self,
        sql: &str,
        params: impl turso::params::IntoParams,
    ) -> Result<Vec<Entry>> {
        let conn = self.connect().await?;
        let mut rows = conn.query(&sql.replace("{}", COLUMNS), params).await?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next().await? {
            entries.push(decode(&row)?);
        }
        Ok(entries)
    }

    pub async fn transition(
        &self,
        id: u64,
        from: &[Status],
        to: Status,
        detail: &str,
    ) -> Result<bool> {
        self.update(id, from, to, detail, Fields::default()).await
    }

    pub async fn update(
        &self,
        id: u64,
        from: &[Status],
        to: Status,
        detail: &str,
        fields: Fields<'_>,
    ) -> Result<bool> {
        let id = signed(id);
        let (from, detail) = (from.to_vec(), detail.to_owned());
        let dest = fields.dest.map(text).transpose()?.map(str::to_owned);
        let stage = fields.stage.map(text).transpose()?.map(str::to_owned);
        let identity = fields
            .identity
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| Error::Corrupt)?;
        self.write(async move |conn| {
            let Some(row) = conn
                .query("SELECT status FROM extraction_entries WHERE id = ?", [id])
                .await?
                .next()
                .await?
            else {
                return Err(Error::Missing);
            };
            let current: Status = row.get::<String>(0)?.parse()?;
            if !from.contains(&current) {
                return Ok(false);
            }
            let reset = i64::from(to == Status::Queued);
            conn.execute(
                "UPDATE extraction_entries SET status = ?, detail = ?, \
                 cancel = CASE WHEN ? = 1 THEN 0 ELSE cancel END, \
                 dest = COALESCE(?, dest), stage = COALESCE(?, stage), \
                 identity = COALESCE(?, identity) WHERE id = ?",
                (
                    to.as_str(),
                    detail.as_str(),
                    reset,
                    dest,
                    stage,
                    identity,
                    id,
                ),
            )
            .await?;
            Ok(true)
        })
        .await
    }

    pub async fn settle(
        &self,
        status: Status,
        mut decide: impl FnMut(&Entry) -> Option<(Status, String)>,
    ) -> Result<usize> {
        self.write(async move |conn| {
            let mut rows = conn
                .query(
                    &format!(
                        "SELECT {COLUMNS} FROM extraction_entries WHERE status = ? ORDER BY id"
                    ),
                    [status.as_str()],
                )
                .await?;
            let mut entries = Vec::new();
            while let Some(row) = rows.next().await? {
                entries.push(decode(&row)?);
            }
            drop(rows);
            let mut changed = 0;
            for entry in &entries {
                if let Some((to, detail)) = decide(entry) {
                    conn.execute(
                        "UPDATE extraction_entries SET status = ?, detail = ? WHERE id = ?",
                        (to.as_str(), detail.as_str(), signed(entry.id)),
                    )
                    .await?;
                    changed += 1;
                }
            }
            Ok(changed)
        })
        .await
    }

    pub async fn claim(&self) -> Result<Option<Entry>> {
        self.write(async |conn| {
            let Some(row) = conn
                .query(
                    &format!(
                        "SELECT {COLUMNS} FROM extraction_entries WHERE status = 'queued' \
                         ORDER BY id LIMIT 1"
                    ),
                    (),
                )
                .await?
                .next()
                .await?
            else {
                return Ok(None);
            };
            let mut entry = decode(&row)?;
            drop(row);
            conn.execute(
                "UPDATE extraction_entries SET status = 'running', detail = '', \
                 attempts = attempts + 1, processed = 0, total = 0, cancel = 0 WHERE id = ?",
                [signed(entry.id)],
            )
            .await?;
            entry.status = Status::Running;
            entry.detail.clear();
            entry.attempts += 1;
            entry.processed = 0;
            entry.total = 0;
            entry.cancel = false;
            Ok(Some(entry))
        })
        .await
    }

    pub async fn progress(&self, id: u64, processed: u64, total: u64) -> Result<bool> {
        let conn = self.connect().await?;
        conn.execute(
            "UPDATE extraction_entries SET processed = ?, total = ? WHERE id = ?",
            (signed(processed), signed(total), signed(id)),
        )
        .await?;
        let row = conn
            .query(
                "SELECT cancel FROM extraction_entries WHERE id = ?",
                [signed(id)],
            )
            .await?
            .next()
            .await?
            .ok_or(Error::Missing)?;
        let cancel = row.get::<i64>(0)? != 0;
        self.compact(&conn).await;
        Ok(cancel)
    }

    pub async fn request_cancel(&self, id: u64) -> Result<Status> {
        let id = signed(id);
        self.write(async move |conn| {
            let Some(row) = conn
                .query("SELECT status FROM extraction_entries WHERE id = ?", [id])
                .await?
                .next()
                .await?
            else {
                return Err(Error::Missing);
            };
            let status: Status = row.get::<String>(0)?.parse()?;
            match status {
                Status::Running => {
                    conn.execute(
                        "UPDATE extraction_entries SET cancel = 1 WHERE id = ?",
                        [id],
                    )
                    .await?;
                }
                Status::Waiting | Status::Queued | Status::Password => {
                    conn.execute(
                        "UPDATE extraction_entries SET status = 'cancelled', \
                         detail = 'cancelled' WHERE id = ?",
                        [id],
                    )
                    .await?;
                }
                _ => return Err(Error::Busy),
            }
            Ok(status)
        })
        .await
    }

    pub async fn remove(&self, id: u64) -> Result<()> {
        let id = signed(id);
        self.write(async move |conn| {
            let changed = conn
                .execute(
                    "DELETE FROM extraction_entries WHERE id = ? AND status NOT IN \
                     ('running', 'staged')",
                    [id],
                )
                .await?;
            if changed == 0 {
                return Err(Error::Busy);
            }
            Ok(())
        })
        .await
    }
}

fn apply_setting(settings: &mut Settings, key: &str, value: &str) -> Result<()> {
    match key {
        "concurrency" => {
            let parsed: usize = value.parse().map_err(|_| Error::InvalidSetting)?;
            if !(1..=super::MAX_CONCURRENCY).contains(&parsed) {
                return Err(Error::InvalidSetting);
            }
            settings.concurrency = parsed;
        }
        "cleanup" => settings.cleanup = value.parse::<Cleanup>()?,
        "existing" => settings.existing = super::existing_from_str(value)?,
        "template" => {
            if value.chars().any(char::is_control) || value.len() > 1024 {
                return Err(Error::InvalidSetting);
            }
            value.clone_into(&mut settings.template);
        }
        _ => return Err(Error::InvalidSetting),
    }
    Ok(())
}

async fn initialize(conn: &Connection) -> Result<()> {
    let version = conn
        .prepare("PRAGMA user_version")
        .await?
        .query_row(())
        .await?
        .get::<i64>(0)?;
    let expected: &[&str] = match version {
        0 => &[],
        1 => &[ENTRIES, SETTINGS, SOURCES, STATUSES],
        _ => return Err(Error::InvalidSchema),
    };
    let mut schema = conn
        .query(
            "SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name",
            (),
        )
        .await?;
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
        for statement in [ENTRIES, SOURCES, STATUSES, SETTINGS] {
            conn.execute(statement, ()).await?;
        }
        conn.execute("PRAGMA user_version = 1", ()).await?;
    }
    Ok(())
}
