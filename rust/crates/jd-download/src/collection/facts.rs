use crate::session_lock::{Handle, Session};
use std::{collections::HashMap, fmt, fs, io, path::Path};
use turso::{Connection, transaction::TransactionBehavior};

const FACTS: &str = "CREATE TABLE link_facts (url TEXT PRIMARY KEY, filename TEXT, \
    size INTEGER, available INTEGER NOT NULL, sha256 TEXT, checked_at INTEGER NOT NULL) STRICT";
const BYPASS: &str = "CREATE TABLE link_bypass (url TEXT PRIMARY KEY, rule TEXT NOT NULL) STRICT";
const EXTRACTION: &str =
    "CREATE TABLE job_extraction (job INTEGER PRIMARY KEY, extract INTEGER NOT NULL) STRICT";
const TABLES: [&str; 3] = ["job_extraction", "link_bypass", "link_facts"];

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Facts {
    pub filename: Option<String>,
    pub size: Option<u64>,
    pub available: bool,
    pub sha256: Option<String>,
    pub checked_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidPath,
    InvalidSchema,
    Database,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPath => "expected a dedicated local collection facts database file",
            Self::InvalidSchema => "unsupported collection facts schema",
            Self::Database => "collection facts database operation failed",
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
pub struct FactStore(String);

fn local_name(path: &Path) -> Result<&str> {
    let name = path.to_str().ok_or(Error::InvalidPath)?;
    if name.is_empty() || name.starts_with("file:") || name.contains(['?', '#', '\0']) {
        return Err(Error::InvalidPath);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(name),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(name),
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
    let mut rows = conn
        .query(
            "SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name",
            (),
        )
        .await?;
    let mut names = Vec::new();
    while let Some(row) = rows.next().await? {
        names.push(row.get::<String>(0)?);
    }
    drop(rows);
    match version {
        0 if names.is_empty() => {
            for statement in [FACTS, BYPASS, EXTRACTION] {
                conn.execute(statement, ()).await?;
            }
            conn.execute("PRAGMA user_version = 1", ()).await?;
            Ok(())
        }
        1 if names == TABLES => Ok(()),
        _ => Err(Error::InvalidSchema),
    }
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

impl FactStore {
    pub async fn open(path: &Path) -> Result<Self> {
        let store = Self(local_name(path)?.to_owned());
        let mut conn = store.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        if let Err(error) = initialize(&tx).await {
            tx.finish().await?;
            return Err(error);
        }
        tx.commit().await?;
        Ok(store)
    }

    async fn connect(&self) -> Result<Handle> {
        Ok(Handle::new(Session::open(&self.0).await?)?)
    }

    pub async fn record(&self, url: &str, facts: &Facts) -> Result<()> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        tx.execute("DELETE FROM link_facts WHERE url = ?", [url])
            .await?;
        tx.execute(
            "INSERT INTO link_facts (url, filename, size, available, sha256, checked_at) \
             VALUES (?, ?, ?, ?, ?, ?)",
            (
                url,
                facts.filename.clone(),
                facts.size.map(to_i64),
                i64::from(facts.available),
                facts.sha256.clone(),
                to_i64(facts.checked_at),
            ),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn all(&self) -> Result<HashMap<String, Facts>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT url, filename, size, available, sha256, checked_at FROM link_facts",
                (),
            )
            .await?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next().await? {
            let size = row.get::<Option<i64>>(2)?;
            out.insert(
                row.get::<String>(0)?,
                Facts {
                    filename: row.get::<Option<String>>(1)?,
                    size: size.and_then(|s| u64::try_from(s).ok()),
                    available: row.get::<i64>(3)? != 0,
                    sha256: row.get::<Option<String>>(4)?,
                    checked_at: u64::try_from(row.get::<i64>(5)?).unwrap_or_default(),
                },
            );
        }
        Ok(out)
    }

    pub async fn get(&self, url: &str) -> Result<Option<Facts>> {
        Ok(self.all().await?.remove(url))
    }

    pub async fn set_bypass(&self, url: &str, rule: &str) -> Result<()> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        tx.execute("DELETE FROM link_bypass WHERE url = ?", [url])
            .await?;
        tx.execute(
            "INSERT INTO link_bypass (url, rule) VALUES (?, ?)",
            (url, rule),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn bypasses(&self) -> Result<HashMap<String, String>> {
        let conn = self.connect().await?;
        let mut rows = conn.query("SELECT url, rule FROM link_bypass", ()).await?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next().await? {
            out.insert(row.get::<String>(0)?, row.get::<String>(1)?);
        }
        Ok(out)
    }

    pub async fn set_extraction(&self, job: u64, extract: bool) -> Result<()> {
        let mut conn = self.connect().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        let job = to_i64(job);
        tx.execute("DELETE FROM job_extraction WHERE job = ?", [job])
            .await?;
        tx.execute(
            "INSERT INTO job_extraction (job, extract) VALUES (?, ?)",
            (job, i64::from(extract)),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn extractions(&self) -> Result<HashMap<u64, bool>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT job, extract FROM job_extraction", ())
            .await?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next().await? {
            if let Ok(job) = u64::try_from(row.get::<i64>(0)?) {
                out.insert(job, row.get::<i64>(1)? != 0);
            }
        }
        Ok(out)
    }

    pub async fn extraction(&self, job: u64) -> Result<Option<bool>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT extract FROM job_extraction WHERE job = ?",
                [to_i64(job)],
            )
            .await?;
        Ok(match rows.next().await? {
            Some(row) => Some(row.get::<i64>(0)? != 0),
            None => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn facts_bypass_and_extraction_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("collection.db");
        let store = FactStore::open(&path).await.unwrap();
        let facts = Facts {
            filename: Some("a.zip".into()),
            size: Some(42),
            available: true,
            sha256: None,
            checked_at: 7,
        };
        store.record("https://x.test/a", &facts).await.unwrap();
        store.record("https://x.test/a", &facts).await.unwrap();
        store
            .set_bypass("https://x.test/a", "deny-1")
            .await
            .unwrap();
        store.set_extraction(3, false).await.unwrap();
        drop(store);
        let store = FactStore::open(&path).await.unwrap();
        assert_eq!(store.get("https://x.test/a").await.unwrap(), Some(facts));
        assert_eq!(
            store.bypasses().await.unwrap()["https://x.test/a"],
            "deny-1"
        );
        assert_eq!(store.extraction(3).await.unwrap(), Some(false));
        assert_eq!(store.extraction(4).await.unwrap(), None);
    }
}
