use super::{Connection, Error, JobId, Path, PathBuf, Result, State, destination, job_id};

pub(super) const TABLE: &str = "CREATE TABLE catalog_history (sequence INTEGER PRIMARY KEY, \
    job INTEGER NOT NULL CHECK (job > 0), output TEXT NOT NULL, \
    state INTEGER NOT NULL CHECK (state BETWEEN 3 AND 5)) STRICT";
pub(super) const INDEX: &str = "CREATE INDEX catalog_history_job ON catalog_history (job)";

#[derive(Clone, Eq, PartialEq)]
pub struct HistoryEntry {
    pub id: JobId,
    pub output: PathBuf,
    pub state: State,
}

impl std::fmt::Debug for HistoryEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HistoryEntry")
            .field("id", &self.id)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

pub(super) async fn migrate(conn: &Connection) -> Result<()> {
    conn.execute(TABLE, ()).await?;
    conn.execute(INDEX, ()).await?;
    conn.execute(
        "INSERT INTO catalog_history (job, output, state) \
         SELECT id, output, state FROM catalog_jobs WHERE state IN (3, 4, 5) ORDER BY id",
        (),
    )
    .await?;
    conn.execute("PRAGMA user_version = 2", ()).await?;
    Ok(())
}

pub(super) async fn record(conn: &Connection, id: i64) -> Result<()> {
    let changed = conn
        .execute(
            "INSERT INTO catalog_history (job, output, state) \
         SELECT id, output, state FROM catalog_jobs WHERE id = ?",
            [id],
        )
        .await?;
    if changed != 1 {
        return Err(Error::Corrupt);
    }
    Ok(())
}

pub(super) async fn list(conn: &Connection) -> Result<Vec<HistoryEntry>> {
    let mut rows = conn
        .query(
            "SELECT job, output, state FROM catalog_history ORDER BY sequence",
            (),
        )
        .await?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next().await? {
        let stored = row.get::<String>(1)?;
        let output = destination(Path::new(&stored)).map_err(|_| Error::Corrupt)?;
        if output.as_os_str() != stored.as_str() {
            return Err(Error::Corrupt);
        }
        entries.push(HistoryEntry {
            id: job_id(row.get(0)?)?,
            output,
            state: match row.get::<i64>(2)? {
                3 => State::Cancelled,
                4 => State::Completed,
                5 => State::Failed,
                _ => return Err(Error::Corrupt),
            },
        });
    }
    Ok(entries)
}
