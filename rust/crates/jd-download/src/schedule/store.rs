use super::{
    ActionDispatcher, Clock, DueRun, Error, NotificationRecord, Result, RunStatus, ScheduleEntry,
    ScheduleRun, ScheduleSpec, evaluate_entry, validate_spec,
};
use chrono::{DateTime, Utc};
use std::{
    fs,
    path::{Component, Path},
    time::Duration,
};
use turso::{Builder, Connection, Database, Row, Value, transaction::TransactionBehavior};

const SCHEDULES_SQL: &str = "CREATE TABLE IF NOT EXISTS schedules (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    name TEXT NOT NULL, \
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)), \
    trigger_json TEXT NOT NULL, \
    timezone TEXT NOT NULL, \
    dst_json TEXT NOT NULL, \
    window_json TEXT, \
    missed_json TEXT NOT NULL, \
    action_json TEXT NOT NULL, \
    created_at TEXT NOT NULL, \
    last_evaluated_at TEXT, \
    last_slot_key TEXT, \
    last_run_at TEXT\
)";

const RUNS_SQL: &str = "CREATE TABLE IF NOT EXISTS schedule_runs (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    schedule_id INTEGER NOT NULL, \
    slot_key TEXT NOT NULL, \
    scheduled_at TEXT NOT NULL, \
    executed_at TEXT NOT NULL, \
    boot_id TEXT NOT NULL, \
    status TEXT NOT NULL, \
    detail TEXT NOT NULL, \
    UNIQUE(schedule_id, slot_key)\
)";

const NOTIFICATIONS_SQL: &str = "CREATE TABLE IF NOT EXISTS schedule_notifications (\
    id INTEGER PRIMARY KEY AUTOINCREMENT, \
    schedule_id INTEGER NOT NULL, \
    created_at TEXT NOT NULL, \
    title TEXT NOT NULL, \
    message TEXT NOT NULL\
)";

#[derive(Clone)]
pub struct ScheduleStore(Database);

impl ScheduleStore {
    pub async fn open(path: &Path) -> Result<Self> {
        let name = local_name(path)?;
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

    pub async fn add(&self, spec: ScheduleSpec, now: DateTime<Utc>) -> Result<ScheduleEntry> {
        validate_spec(&spec)?;
        let trigger_json = serde_json::to_string(&spec.trigger).map_err(|_| Error::Corrupt)?;
        let dst_json = serde_json::to_string(&spec.dst).map_err(|_| Error::Corrupt)?;
        let window_json = spec
            .window
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| Error::Corrupt)?;
        let missed_json = serde_json::to_string(&spec.missed).map_err(|_| Error::Corrupt)?;
        let action_json = serde_json::to_string(&spec.action).map_err(|_| Error::Corrupt)?;
        let created_str = now.to_rfc3339();
        let enabled_i64 = i64::from(spec.enabled);
        let name = spec.name.trim().to_owned();
        let timezone = spec.timezone.trim().to_owned();
        let id = self
            .write(async |conn| {
                conn.execute(
                    "INSERT INTO schedules (\
                        name, enabled, trigger_json, timezone, dst_json, window_json, \
                        missed_json, action_json, created_at\
                    ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    (
                        name.clone(),
                        enabled_i64,
                        trigger_json,
                        timezone.clone(),
                        dst_json,
                        window_json,
                        missed_json,
                        action_json,
                        created_str,
                    ),
                )
                .await?;
                let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
                let row = rows.next().await?.ok_or(Error::Corrupt)?;
                read_u64(&row, 0)
            })
            .await?;
        self.get(id).await
    }

    pub async fn get(&self, id: u64) -> Result<ScheduleEntry> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, name, enabled, trigger_json, timezone, dst_json, window_json, \
                 missed_json, action_json, created_at, last_evaluated_at, last_slot_key, last_run_at \
                 FROM schedules WHERE id = ?",
                [i64::try_from(id).map_err(|_| Error::NotFound)?],
            )
            .await?;
        let row = rows.next().await?.ok_or(Error::NotFound)?;
        row_to_entry(&row)
    }

    pub async fn list(&self) -> Result<Vec<ScheduleEntry>> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, name, enabled, trigger_json, timezone, dst_json, window_json, \
                 missed_json, action_json, created_at, last_evaluated_at, last_slot_key, last_run_at \
                 FROM schedules ORDER BY id",
                (),
            )
            .await?;
        let mut entries = Vec::new();
        while let Some(row) = rows.next().await? {
            entries.push(row_to_entry(&row)?);
        }
        Ok(entries)
    }

    pub async fn set_enabled(&self, id: u64, enabled: bool) -> Result<()> {
        let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
        let enabled_i64 = i64::from(enabled);
        self.write(async |conn| {
            let changed = conn
                .execute(
                    "UPDATE schedules SET enabled = ? WHERE id = ?",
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

    pub async fn remove(&self, id: u64) -> Result<()> {
        let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
        self.write(async |conn| {
            let changed = conn
                .execute("DELETE FROM schedules WHERE id = ?", [id_i64])
                .await?;
            if changed == 0 {
                return Err(Error::NotFound);
            }
            conn.execute("DELETE FROM schedule_runs WHERE schedule_id = ?", [id_i64])
                .await?;
            Ok(())
        })
        .await
    }

    pub async fn runs(&self, schedule_id: Option<u64>) -> Result<Vec<ScheduleRun>> {
        let conn = self.connect()?;
        let mut rows = if let Some(id) = schedule_id {
            let id_i64 = i64::try_from(id).map_err(|_| Error::NotFound)?;
            conn.query(
                "SELECT id, schedule_id, slot_key, scheduled_at, executed_at, boot_id, status, detail \
                 FROM schedule_runs WHERE schedule_id = ? ORDER BY id",
                [id_i64],
            )
            .await?
        } else {
            conn.query(
                "SELECT id, schedule_id, slot_key, scheduled_at, executed_at, boot_id, status, detail \
                 FROM schedule_runs ORDER BY id",
                (),
            )
            .await?
        };
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(row_to_run(&row)?);
        }
        Ok(out)
    }

    pub async fn record_notification(
        &self,
        schedule_id: u64,
        title: &str,
        message: &str,
        now: DateTime<Utc>,
    ) -> Result<NotificationRecord> {
        let schedule_i64 = i64::try_from(schedule_id).map_err(|_| Error::Corrupt)?;
        let created_str = now.to_rfc3339();
        let title_owned = title.to_owned();
        let msg_owned = message.to_owned();
        let id = self
            .write(async |conn| {
                conn.execute(
                    "INSERT INTO schedule_notifications (schedule_id, created_at, title, message) \
                     VALUES (?, ?, ?, ?)",
                    (
                        schedule_i64,
                        created_str,
                        title_owned.clone(),
                        msg_owned.clone(),
                    ),
                )
                .await?;
                let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
                let row = rows.next().await?.ok_or(Error::Corrupt)?;
                read_u64(&row, 0)
            })
            .await?;
        Ok(NotificationRecord {
            id,
            schedule_id,
            created_at: now,
            title: title_owned,
            message: msg_owned,
        })
    }

    pub async fn notifications(&self) -> Result<Vec<NotificationRecord>> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, schedule_id, created_at, title, message \
                 FROM schedule_notifications ORDER BY id",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(NotificationRecord {
                id: read_u64(&row, 0)?,
                schedule_id: read_u64(&row, 1)?,
                created_at: read_dt(&row, 2)?,
                title: read_text(&row, 3)?,
                message: read_text(&row, 4)?,
            });
        }
        Ok(out)
    }

    pub async fn tick<C: Clock, D: ActionDispatcher>(
        &self,
        clock: &C,
        boot_id: &str,
        dispatcher: &mut D,
    ) -> Result<Vec<ScheduleRun>> {
        let now = clock.now();
        let entries = self.list().await?;
        let mut executed = Vec::new();
        for entry in entries {
            if !entry.enabled {
                continue;
            }
            let due = evaluate_entry(&entry, now, boot_id);
            let claimed = self
                .claim_and_advance(&entry, due.as_ref(), now, boot_id)
                .await?;
            if let (Some(due_run), Some(run_id)) = (due, claimed) {
                let (status, detail) = match dispatcher.dispatch(&entry, &due_run).await {
                    Ok(outcome) => (RunStatus::Succeeded, outcome.detail),
                    Err(err) => (RunStatus::Failed, err),
                };
                self.finish_run(run_id, entry.id, &due_run.slot_key, now, status, &detail)
                    .await?;
                executed.push(ScheduleRun {
                    id: run_id,
                    schedule_id: entry.id,
                    slot_key: due_run.slot_key,
                    scheduled_at: due_run.scheduled_at,
                    executed_at: now,
                    boot_id: boot_id.to_owned(),
                    status,
                    detail,
                });
            }
        }
        Ok(executed)
    }

    async fn claim_and_advance(
        &self,
        entry: &ScheduleEntry,
        due: Option<&DueRun>,
        now: DateTime<Utc>,
        boot_id: &str,
    ) -> Result<Option<u64>> {
        let anchor = entry.last_evaluated_at.unwrap_or(entry.created_at);
        if now < anchor {
            return Ok(None);
        }
        let id_i64 = i64::try_from(entry.id).map_err(|_| Error::Corrupt)?;
        let now_str = now.to_rfc3339();
        let due_owned = due.cloned();
        let boot_owned = boot_id.to_owned();
        self.write(async |conn| {
            conn.execute(
                "UPDATE schedules SET last_evaluated_at = ? WHERE id = ?",
                (now_str.clone(), id_i64),
            )
            .await?;
            let Some(due_run) = due_owned else {
                return Ok(None);
            };
            let mut existing = conn
                .query(
                    "SELECT id FROM schedule_runs WHERE schedule_id = ? AND slot_key = ?",
                    (id_i64, due_run.slot_key.clone()),
                )
                .await?;
            if existing.next().await?.is_some() {
                return Ok(None);
            }
            conn.execute(
                "INSERT INTO schedule_runs (\
                    schedule_id, slot_key, scheduled_at, executed_at, boot_id, status, detail\
                ) VALUES (?, ?, ?, ?, ?, ?, ?)",
                (
                    id_i64,
                    due_run.slot_key,
                    due_run.scheduled_at.to_rfc3339(),
                    now_str,
                    boot_owned,
                    "dispatched",
                    "",
                ),
            )
            .await?;
            let mut rows = conn.query("SELECT last_insert_rowid()", ()).await?;
            let row = rows.next().await?.ok_or(Error::Corrupt)?;
            Ok(Some(read_u64(&row, 0)?))
        })
        .await
    }

    async fn finish_run(
        &self,
        run_id: u64,
        schedule_id: u64,
        slot_key: &str,
        now: DateTime<Utc>,
        status: RunStatus,
        detail: &str,
    ) -> Result<()> {
        let run_i64 = i64::try_from(run_id).map_err(|_| Error::Corrupt)?;
        let schedule_i64 = i64::try_from(schedule_id).map_err(|_| Error::Corrupt)?;
        let status_str = match status {
            RunStatus::Dispatched => "dispatched",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Failed => "failed",
        };
        let slot_owned = slot_key.to_owned();
        let now_str = now.to_rfc3339();
        let detail_owned = detail.to_owned();
        self.write(async |conn| {
            conn.execute(
                "UPDATE schedule_runs SET status = ?, detail = ? WHERE id = ?",
                (status_str, detail_owned, run_i64),
            )
            .await?;
            conn.execute(
                "UPDATE schedules SET last_slot_key = ?, last_run_at = ? WHERE id = ?",
                (slot_owned, now_str, schedule_i64),
            )
            .await?;
            Ok(())
        })
        .await
    }
}

async fn initialize(conn: &Connection) -> Result<()> {
    conn.execute(SCHEDULES_SQL, ()).await?;
    conn.execute(RUNS_SQL, ()).await?;
    conn.execute(NOTIFICATIONS_SQL, ()).await?;
    Ok(())
}

fn local_name(path: &Path) -> Result<String> {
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
    if let Ok(meta) = fs::symlink_metadata(path)
        && !meta.is_file()
    {
        return Err(Error::InvalidPath);
    }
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

fn read_opt_dt(row: &Row, idx: usize) -> Result<Option<DateTime<Utc>>> {
    match read_opt_text(row, idx)? {
        None => Ok(None),
        Some(raw) => DateTime::parse_from_rfc3339(&raw)
            .map(|dt| Some(dt.with_timezone(&Utc)))
            .map_err(|_| Error::Corrupt),
    }
}

fn row_to_entry(row: &Row) -> Result<ScheduleEntry> {
    let enabled = match row.get_value(2)? {
        Value::Integer(0) => false,
        Value::Integer(1) => true,
        _ => return Err(Error::Corrupt),
    };
    let trigger = serde_json::from_str(&read_text(row, 3)?).map_err(|_| Error::Corrupt)?;
    let dst = serde_json::from_str(&read_text(row, 5)?).map_err(|_| Error::Corrupt)?;
    let window = read_opt_text(row, 6)?
        .map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(|_| Error::Corrupt)?;
    let missed = serde_json::from_str(&read_text(row, 7)?).map_err(|_| Error::Corrupt)?;
    let action = serde_json::from_str(&read_text(row, 8)?).map_err(|_| Error::Corrupt)?;
    Ok(ScheduleEntry {
        id: read_u64(row, 0)?,
        name: read_text(row, 1)?,
        enabled,
        trigger,
        timezone: read_text(row, 4)?,
        dst,
        window,
        missed,
        action,
        created_at: read_dt(row, 9)?,
        last_evaluated_at: read_opt_dt(row, 10)?,
        last_slot_key: read_opt_text(row, 11)?,
        last_run_at: read_opt_dt(row, 12)?,
    })
}

fn row_to_run(row: &Row) -> Result<ScheduleRun> {
    let status = match read_text(row, 6)?.as_str() {
        "dispatched" => RunStatus::Dispatched,
        "succeeded" => RunStatus::Succeeded,
        "failed" => RunStatus::Failed,
        _ => return Err(Error::Corrupt),
    };
    Ok(ScheduleRun {
        id: read_u64(row, 0)?,
        schedule_id: read_u64(row, 1)?,
        slot_key: read_text(row, 2)?,
        scheduled_at: read_dt(row, 3)?,
        executed_at: read_dt(row, 4)?,
        boot_id: read_text(row, 5)?,
        status,
        detail: read_text(row, 7)?,
    })
}
