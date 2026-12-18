use super::{
    CommandState, Error, JobOrderEntry, MoveOp, PackageMoveOp, PackageOrderEntry, Priority,
    QueueCommand, Result, StopMark, StoredCommand, StoredEvent, reorder,
};
use crate::checkpoint::JobId;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex as Gate, OwnedMutexGuard};
use turso::{Builder, Connection, Database, transaction::TransactionBehavior};

const PKG_ORDER: &str = "CREATE TABLE IF NOT EXISTS package_order (\
    name TEXT PRIMARY KEY, position INTEGER NOT NULL) STRICT";
const JOB_ORDER: &str = "CREATE TABLE IF NOT EXISTS job_order (\
    job INTEGER PRIMARY KEY CHECK (job > 0), \
    package TEXT NOT NULL, \
    position INTEGER NOT NULL, \
    priority INTEGER NOT NULL DEFAULT 0 CHECK (priority BETWEEN -3 AND 3), \
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)), \
    skipped INTEGER NOT NULL DEFAULT 0 CHECK (skipped IN (0, 1))) STRICT";
const JOB_ORDER_PKG_IDX: &str =
    "CREATE INDEX IF NOT EXISTS job_order_pkg_pos ON job_order (package, position)";
const QUEUE_STATE: &str = "CREATE TABLE IF NOT EXISTS queue_state (\
    key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT";
const QUEUE_COMMANDS: &str = "CREATE TABLE IF NOT EXISTS queue_commands (\
    seq INTEGER PRIMARY KEY AUTOINCREMENT, \
    kind TEXT NOT NULL, \
    payload TEXT NOT NULL, \
    state INTEGER NOT NULL DEFAULT 0 CHECK (state BETWEEN 0 AND 2), \
    error TEXT, \
    created_ms INTEGER NOT NULL, \
    applied_ms INTEGER) STRICT";
const QUEUE_EVENTS: &str = "CREATE TABLE IF NOT EXISTS queue_events (\
    seq INTEGER PRIMARY KEY AUTOINCREMENT, \
    command_seq INTEGER, \
    kind TEXT NOT NULL, \
    payload TEXT NOT NULL, \
    created_ms INTEGER NOT NULL) STRICT";

const KEY_STOP_MARK: &str = "stop_mark";

type Gates = Mutex<HashMap<PathBuf, Arc<Gate<()>>>>;

static GATES: LazyLock<Gates> = LazyLock::new(Gates::default);

fn gate(name: &str) -> Arc<Gate<()>> {
    let mut gates = GATES.lock().unwrap_or_else(PoisonError::into_inner);
    Arc::clone(gates.entry(PathBuf::from(name)).or_default())
}

fn checked(path: &Path) -> Result<&str> {
    let name = path.to_str().ok_or(Error::InvalidPath)?;
    if name.is_empty() || name == ":memory:" || name.starts_with("file:") || name.contains('\0') {
        return Err(Error::InvalidPath);
    }
    Ok(name)
}

#[derive(Clone)]
enum Access {
    Shared(Arc<str>),
    Held {
        name: Arc<str>,
        db: Database,
        _lock: Arc<(File, OwnedMutexGuard<()>)>,
    },
}

const WAL_LIMIT: u64 = 1 << 20;

#[derive(Clone)]
pub struct LiveQueueStore {
    access: Access,
}

struct Session {
    conn: Connection,
    _db: Option<Database>,
    _lock: Option<(File, OwnedMutexGuard<()>)>,
}

impl Deref for Session {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.conn
    }
}

impl DerefMut for Session {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

async fn acquire(name: &str) -> Result<(File, OwnedMutexGuard<()>)> {
    let held = gate(name).lock_owned().await;
    let file = lock_file(&PathBuf::from(format!("{name}.lock")))?;
    Ok((file, held))
}

fn session(db: &Database) -> Result<Connection> {
    let conn = db.connect()?;
    conn.busy_timeout(Duration::from_secs(2))?;
    Ok(conn)
}

impl LiveQueueStore {
    pub async fn open(path: &Path) -> Result<Self> {
        let name = checked(path)?;
        let store = Self {
            access: Access::Shared(Arc::from(name)),
        };
        store.write_locked(initialize).await?;
        Ok(store)
    }

    async fn connect(&self) -> Result<Session> {
        match &self.access {
            Access::Held { db, .. } => Ok(Session {
                conn: session(db)?,
                _db: None,
                _lock: None,
            }),
            Access::Shared(name) => {
                let lock = acquire(name).await?;
                let db = Builder::new_local(name).build().await?;
                Ok(Session {
                    conn: session(&db)?,
                    _db: Some(db),
                    _lock: Some(lock),
                })
            }
        }
    }

    async fn write<T>(&self, apply: impl AsyncFnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.write_locked(apply).await
    }

    async fn write_locked<T>(
        &self,
        apply: impl AsyncFnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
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

    async fn compact(&self, conn: &Connection) {
        let (Access::Shared(name) | Access::Held { name, .. }) = &self.access;
        let wal = PathBuf::from(format!("{name}-wal"));
        if !std::fs::metadata(&wal).is_ok_and(|m| m.len() > WAL_LIMIT) {
            return;
        }
        if let Ok(mut rows) = conn.query("PRAGMA wal_checkpoint(TRUNCATE)", ()).await {
            while let Ok(Some(_)) = rows.next().await {}
        }
    }

    pub async fn ensure_package(&self, name: &str) -> Result<()> {
        validate_name(name)?;
        self.write(async |conn| ensure_package_tx(conn, name).await)
            .await
    }

    pub async fn ensure_job(&self, job: JobId, package: &str, priority: Priority) -> Result<()> {
        validate_name(package)?;
        let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
        self.write(async |conn| {
            ensure_package_tx(conn, package).await?;
            let next_pos = next_job_position(conn, package).await?;
            conn.execute(
                "INSERT OR IGNORE INTO job_order (job, package, position, priority, enabled, skipped) \
                 VALUES (?, ?, ?, ?, 1, 0)",
                (raw_id, package, next_pos, i64::from(priority.as_signed())),
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn list_packages(&self) -> Result<Vec<PackageOrderEntry>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT name, position FROM package_order ORDER BY position ASC, name ASC",
                (),
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(PackageOrderEntry {
                name: row.get::<String>(0)?,
                position: row.get::<i64>(1)?,
            });
        }
        Ok(out)
    }

    pub async fn list_jobs(&self) -> Result<Vec<JobOrderEntry>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT j.job, j.package, j.position, j.priority, j.enabled, j.skipped \
                 FROM job_order j \
                 LEFT JOIN package_order p ON p.name = j.package \
                 ORDER BY coalesce(p.position, 9223372036854775807) ASC, j.position ASC, j.job ASC",
                (),
            )
            .await?;
        decode_jobs(&mut rows).await
    }

    pub async fn list_package_jobs(&self, package: &str) -> Result<Vec<JobOrderEntry>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT job, package, position, priority, enabled, skipped \
                 FROM job_order WHERE package = ? ORDER BY position ASC, job ASC",
                [package],
            )
            .await?;
        decode_jobs(&mut rows).await
    }

    pub async fn set_job_priority(&self, jobs: &[JobId], priority: Priority) -> Result<()> {
        let prio = i64::from(priority.as_signed());
        self.write(async |conn| {
            for job in jobs {
                let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
                conn.execute(
                    "UPDATE job_order SET priority = ? WHERE job = ?",
                    [prio, raw_id],
                )
                .await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn set_job_enabled(&self, jobs: &[JobId], enabled: bool) -> Result<()> {
        let flag = i64::from(enabled);
        self.write(async |conn| {
            for job in jobs {
                let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
                conn.execute(
                    "UPDATE job_order SET enabled = ? WHERE job = ?",
                    [flag, raw_id],
                )
                .await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn set_job_skipped(&self, jobs: &[JobId], skipped: bool) -> Result<()> {
        let flag = i64::from(skipped);
        self.write(async |conn| {
            for job in jobs {
                let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
                conn.execute(
                    "UPDATE job_order SET skipped = ? WHERE job = ?",
                    [flag, raw_id],
                )
                .await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn move_packages(
        &self,
        selected: &[String],
        op: &PackageMoveOp,
    ) -> Result<Vec<String>> {
        let target = match op {
            PackageMoveOp::Up => reorder::Target::Up,
            PackageMoveOp::Down => reorder::Target::Down,
            PackageMoveOp::Top => reorder::Target::Top,
            PackageMoveOp::Bottom => reorder::Target::Bottom,
            PackageMoveOp::Before(name) => reorder::Target::Before(name.clone()),
            PackageMoveOp::After(name) => reorder::Target::After(name.clone()),
            PackageMoveOp::ToIndex(idx) => reorder::Target::ToIndex(*idx),
        };
        self.write(async |conn| {
            let current = fetch_package_names(conn).await?;
            let updated = reorder::apply(&current, selected, &target);
            for (idx, name) in updated.iter().enumerate() {
                let pos = i64::try_from(idx).map_err(|_| Error::Corrupt)?;
                conn.execute(
                    "UPDATE package_order SET position = ? WHERE name = ?",
                    (pos, name.as_str()),
                )
                .await?;
            }
            Ok(updated)
        })
        .await
    }

    pub async fn move_jobs(&self, selected: &[JobId], op: &MoveOp) -> Result<()> {
        if selected.is_empty() {
            return Ok(());
        }
        let target = match op {
            MoveOp::Up => reorder::Target::Up,
            MoveOp::Down => reorder::Target::Down,
            MoveOp::Top => reorder::Target::Top,
            MoveOp::Bottom => reorder::Target::Bottom,
            MoveOp::Before(id) => reorder::Target::Before(*id),
            MoveOp::After(id) => reorder::Target::After(*id),
            MoveOp::ToIndex(idx) => reorder::Target::ToIndex(*idx),
        };
        self.write(async |conn| {
            let pkgs = packages_for_jobs(conn, selected).await?;
            for pkg in pkgs {
                let current = fetch_package_job_ids(conn, &pkg).await?;
                let updated = reorder::apply(&current, selected, &target);
                write_job_positions(conn, &pkg, &updated).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn move_jobs_to_package(&self, jobs: &[JobId], target: &str) -> Result<()> {
        validate_name(target)?;
        if jobs.is_empty() {
            return Ok(());
        }
        self.write(async |conn| {
            ensure_package_tx(conn, target).await?;
            let mut next_pos = next_job_position(conn, target).await?;
            let mut touched_sources = HashSet::new();
            for job in jobs {
                let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
                let mut rows = conn
                    .query("SELECT package FROM job_order WHERE job = ?", [raw_id])
                    .await?;
                if let Some(row) = rows.next().await? {
                    let prev = row.get::<String>(0)?;
                    drop(rows);
                    if prev != target {
                        touched_sources.insert(prev);
                        conn.execute(
                            "UPDATE job_order SET package = ?, position = ? WHERE job = ?",
                            (target, next_pos, raw_id),
                        )
                        .await?;
                        next_pos = next_pos.checked_add(1).ok_or(Error::Corrupt)?;
                    }
                }
            }
            for source in touched_sources {
                let remaining = fetch_package_job_ids(conn, &source).await?;
                write_job_positions(conn, &source, &remaining).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn merge_packages(&self, sources: &[String], target: &str) -> Result<()> {
        validate_name(target)?;
        self.write(async |conn| {
            ensure_package_tx(conn, target).await?;
            let mut next_pos = next_job_position(conn, target).await?;
            for source in sources {
                if source == target {
                    continue;
                }
                let ids = fetch_package_job_ids(conn, source).await?;
                for id in ids {
                    let raw_id = i64::try_from(id.0).map_err(|_| Error::Corrupt)?;
                    conn.execute(
                        "UPDATE job_order SET package = ?, position = ? WHERE job = ?",
                        (target, next_pos, raw_id),
                    )
                    .await?;
                    next_pos = next_pos.checked_add(1).ok_or(Error::Corrupt)?;
                }
                conn.execute(
                    "DELETE FROM package_order WHERE name = ?",
                    [source.as_str()],
                )
                .await?;
                hide_stop_mark_if_package(conn, source).await?;
            }
            renumber_packages(conn).await?;
            Ok(())
        })
        .await
    }

    pub async fn split_package(
        &self,
        source: &str,
        jobs: &[JobId],
        new_package: &str,
    ) -> Result<()> {
        validate_name(source)?;
        validate_name(new_package)?;
        if source == new_package || jobs.is_empty() {
            return Err(Error::InvalidName);
        }
        self.write(async |conn| {
            ensure_package_tx(conn, new_package).await?;
            let mut next_pos = next_job_position(conn, new_package).await?;
            for job in jobs {
                let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
                let changed = conn
                    .execute(
                        "UPDATE job_order SET package = ?, position = ? WHERE job = ? AND package = ?",
                        (new_package, next_pos, raw_id, source),
                    )
                    .await?;
                if changed == 1 {
                    next_pos = next_pos.checked_add(1).ok_or(Error::Corrupt)?;
                }
            }
            let remaining = fetch_package_job_ids(conn, source).await?;
            write_job_positions(conn, source, &remaining).await?;
            Ok(())
        })
        .await
    }

    pub async fn remove_job(&self, job: JobId) -> Result<()> {
        let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
        self.write(async |conn| {
            conn.execute("DELETE FROM job_order WHERE job = ?", [raw_id])
                .await?;
            let mut mark = load_stop_mark_tx(conn).await?;
            let before = mark.clone();
            mark.on_job_removed(job);
            if mark != before {
                save_stop_mark_tx(conn, &mark).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn remove_package(&self, name: &str) -> Result<()> {
        validate_name(name)?;
        self.write(async |conn| {
            conn.execute("DELETE FROM package_order WHERE name = ?", [name])
                .await?;
            hide_stop_mark_if_package(conn, name).await?;
            renumber_packages(conn).await?;
            Ok(())
        })
        .await
    }

    pub async fn rename_package(&self, old_name: &str, new_name: &str) -> Result<()> {
        validate_name(old_name)?;
        validate_name(new_name)?;
        if old_name == new_name {
            return Ok(());
        }
        self.write(async |conn| {
            let mut exists = conn
                .query(
                    "SELECT 1 FROM package_order WHERE name = ? LIMIT 1",
                    [new_name],
                )
                .await?;
            if exists.next().await?.is_some() {
                return Err(Error::Duplicate);
            }
            drop(exists);
            conn.execute(
                "UPDATE package_order SET name = ? WHERE name = ?",
                (new_name, old_name),
            )
            .await?;
            conn.execute(
                "UPDATE job_order SET package = ? WHERE package = ?",
                (new_name, old_name),
            )
            .await?;
            let mark = load_stop_mark_tx(conn).await?;
            if matches!(mark, StopMark::Package(ref p) if p == old_name) {
                save_stop_mark_tx(conn, &StopMark::Package(new_name.to_owned())).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn stop_mark(&self) -> Result<StopMark> {
        let conn = self.connect().await?;
        load_stop_mark_tx(&conn).await
    }

    pub async fn set_stop_mark(&self, mark: &StopMark) -> Result<()> {
        self.write(async |conn| save_stop_mark_tx(conn, mark).await)
            .await
    }

    pub async fn set_state_value(&self, key: &str, value: &str) -> Result<()> {
        self.write(async |conn| {
            conn.execute(
                "INSERT INTO queue_state (key, value) VALUES (?, ?) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                (key, value),
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn get_state_value(&self, key: &str) -> Result<Option<String>> {
        let conn = self.connect().await?;
        let mut rows = conn
            .query("SELECT value FROM queue_state WHERE key = ?", [key])
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        Ok(Some(row.get::<String>(0)?))
    }

    pub async fn open_exclusive(path: &Path) -> Result<(Self, File)> {
        let name = checked(path)?;
        let (file, held) = acquire(name).await?;
        let guard = file.try_clone()?;
        let db = Builder::new_local(name).build().await?;
        let store = Self {
            access: Access::Held {
                name: Arc::from(name),
                db,
                _lock: Arc::new((file, held)),
            },
        };
        store.write_locked(initialize).await?;
        Ok((store, guard))
    }

    pub async fn submit(path: &Path, command: &QueueCommand) -> Result<i64> {
        let store = Self::open(path).await?;
        let payload = serde_json::to_string(command).map_err(|_| Error::Serialization)?;
        let kind = command.kind_name();
        let now = now_ms();
        store
            .write_locked(async |conn| {
                conn.execute(
                    "INSERT INTO queue_commands (kind, payload, state, created_ms) VALUES (?, ?, 0, ?)",
                    (kind, payload.as_str(), now),
                )
                .await?;
                let seq = conn
                    .prepare("SELECT last_insert_rowid()")
                    .await?
                    .query_row(())
                    .await?
                    .get::<i64>(0)?;
                Ok(seq)
            })
            .await
    }

    pub async fn enqueue_command(&self, command: &QueueCommand) -> Result<i64> {
        let payload = serde_json::to_string(command).map_err(|_| Error::Serialization)?;
        let kind = command.kind_name();
        let now = now_ms();
        self.write(async |conn| {
            conn.execute(
                "INSERT INTO queue_commands (kind, payload, state, created_ms) VALUES (?, ?, 0, ?)",
                (kind, payload.as_str(), now),
            )
            .await?;
            let seq = conn
                .prepare("SELECT last_insert_rowid()")
                .await?
                .query_row(())
                .await?
                .get::<i64>(0)?;
            Ok(seq)
        })
        .await
    }

    pub async fn pending_commands(&self, limit: usize) -> Result<Vec<StoredCommand>> {
        let limit = i64::try_from(limit).map_err(|_| Error::Corrupt)?;
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT seq, payload, state, error, created_ms, applied_ms \
                 FROM queue_commands WHERE state = 0 ORDER BY seq ASC LIMIT ?",
                [limit],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            let payload = row.get::<String>(1)?;
            let command: QueueCommand =
                serde_json::from_str(&payload).map_err(|_| Error::Corrupt)?;
            let state = match row.get::<i64>(2)? {
                0 => CommandState::Pending,
                1 => CommandState::Applied,
                2 => CommandState::Rejected,
                _ => return Err(Error::Corrupt),
            };
            out.push(StoredCommand {
                seq: row.get::<i64>(0)?,
                command,
                state,
                error: row.get::<Option<String>>(3)?,
                created_ms: row.get::<i64>(4)?,
                applied_ms: row.get::<Option<i64>>(5)?,
            });
        }
        Ok(out)
    }

    pub async fn mark_command_applied(
        &self,
        seq: i64,
        event_kind: &str,
        event_payload: &str,
    ) -> Result<()> {
        let now = now_ms();
        self.write(async |conn| {
            conn.execute(
                "UPDATE queue_commands SET state = 1, error = NULL, applied_ms = ? WHERE seq = ?",
                (now, seq),
            )
            .await?;
            conn.execute(
                "INSERT INTO queue_events (command_seq, kind, payload, created_ms) VALUES (?, ?, ?, ?)",
                (seq, event_kind, event_payload, now),
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn mark_command_rejected(&self, seq: i64, reason: &str) -> Result<()> {
        let now = now_ms();
        self.write(async |conn| {
            conn.execute(
                "UPDATE queue_commands SET state = 2, error = ?, applied_ms = ? WHERE seq = ?",
                (reason, now, seq),
            )
            .await?;
            conn.execute(
                "INSERT INTO queue_events (command_seq, kind, payload, created_ms) VALUES (?, ?, ?, ?)",
                (seq, "command_rejected", reason, now),
            )
            .await?;
            Ok(())
        })
        .await
    }

    pub async fn events_since(&self, after_seq: i64, limit: usize) -> Result<Vec<StoredEvent>> {
        let limit = i64::try_from(limit).map_err(|_| Error::Corrupt)?;
        let conn = self.connect().await?;
        let mut rows = conn
            .query(
                "SELECT seq, command_seq, kind, payload, created_ms \
                 FROM queue_events WHERE seq > ? ORDER BY seq ASC LIMIT ?",
                [after_seq, limit],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(StoredEvent {
                seq: row.get::<i64>(0)?,
                command_seq: row.get::<Option<i64>>(1)?,
                kind: row.get::<String>(2)?,
                payload: row.get::<String>(3)?,
                created_ms: row.get::<i64>(4)?,
            });
        }
        Ok(out)
    }
}

async fn initialize(conn: &Connection) -> Result<()> {
    for ddl in [
        PKG_ORDER,
        JOB_ORDER,
        JOB_ORDER_PKG_IDX,
        QUEUE_STATE,
        QUEUE_COMMANDS,
        QUEUE_EVENTS,
    ] {
        conn.execute(ddl, ()).await?;
    }
    Ok(())
}

fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() || name.trim() != name || name.len() > 255 || name.contains('\0') {
        return Err(Error::InvalidName);
    }
    Ok(())
}

fn now_ms() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    i64::try_from(millis).unwrap_or(i64::MAX)
}

async fn ensure_package_tx(conn: &Connection, name: &str) -> Result<()> {
    let next_pos = conn
        .prepare("SELECT coalesce(max(position) + 1, 0) FROM package_order")
        .await?
        .query_row(())
        .await?
        .get::<i64>(0)?;
    conn.execute(
        "INSERT OR IGNORE INTO package_order (name, position) VALUES (?, ?)",
        (name, next_pos),
    )
    .await?;
    Ok(())
}

async fn next_job_position(conn: &Connection, package: &str) -> Result<i64> {
    let mut rows = conn
        .query(
            "SELECT coalesce(max(position) + 1, 0) FROM job_order WHERE package = ?",
            [package],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(0);
    };
    Ok(row.get::<i64>(0)?)
}

async fn fetch_package_names(conn: &Connection) -> Result<Vec<String>> {
    let mut rows = conn
        .query(
            "SELECT name FROM package_order ORDER BY position ASC, name ASC",
            (),
        )
        .await?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        out.push(row.get::<String>(0)?);
    }
    Ok(out)
}

async fn fetch_package_job_ids(conn: &Connection, package: &str) -> Result<Vec<JobId>> {
    let mut rows = conn
        .query(
            "SELECT job FROM job_order WHERE package = ? ORDER BY position ASC, job ASC",
            [package],
        )
        .await?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        let raw = u64::try_from(row.get::<i64>(0)?).map_err(|_| Error::Corrupt)?;
        out.push(JobId(raw));
    }
    Ok(out)
}

async fn packages_for_jobs(conn: &Connection, jobs: &[JobId]) -> Result<Vec<String>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for job in jobs {
        let raw_id = i64::try_from(job.0).map_err(|_| Error::Corrupt)?;
        let mut rows = conn
            .query("SELECT package FROM job_order WHERE job = ?", [raw_id])
            .await?;
        if let Some(row) = rows.next().await? {
            let pkg = row.get::<String>(0)?;
            if seen.insert(pkg.clone()) {
                out.push(pkg);
            }
        }
    }
    Ok(out)
}

async fn write_job_positions(conn: &Connection, package: &str, ids: &[JobId]) -> Result<()> {
    for (idx, id) in ids.iter().enumerate() {
        let pos = i64::try_from(idx).map_err(|_| Error::Corrupt)?;
        let raw_id = i64::try_from(id.0).map_err(|_| Error::Corrupt)?;
        conn.execute(
            "UPDATE job_order SET position = ? WHERE job = ? AND package = ?",
            (pos, raw_id, package),
        )
        .await?;
    }
    Ok(())
}

async fn renumber_packages(conn: &Connection) -> Result<()> {
    let names = fetch_package_names(conn).await?;
    for (idx, name) in names.iter().enumerate() {
        let pos = i64::try_from(idx).map_err(|_| Error::Corrupt)?;
        conn.execute(
            "UPDATE package_order SET position = ? WHERE name = ?",
            (pos, name.as_str()),
        )
        .await?;
    }
    Ok(())
}

async fn load_stop_mark_tx(conn: &Connection) -> Result<StopMark> {
    let mut rows = conn
        .query(
            "SELECT value FROM queue_state WHERE key = ?",
            [KEY_STOP_MARK],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(StopMark::None);
    };
    let raw = row.get::<String>(0)?;
    StopMark::decode(&raw).ok_or(Error::Corrupt)
}

async fn save_stop_mark_tx(conn: &Connection, mark: &StopMark) -> Result<()> {
    let encoded = mark.encode();
    conn.execute(
        "INSERT INTO queue_state (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (KEY_STOP_MARK, encoded.as_str()),
    )
    .await?;
    Ok(())
}

async fn hide_stop_mark_if_package(conn: &Connection, package: &str) -> Result<()> {
    let mut mark = load_stop_mark_tx(conn).await?;
    let before = mark.clone();
    mark.on_package_removed(package);
    if mark != before {
        save_stop_mark_tx(conn, &mark).await?;
    }
    Ok(())
}

async fn decode_jobs(rows: &mut turso::Rows) -> Result<Vec<JobOrderEntry>> {
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        let raw_id = u64::try_from(row.get::<i64>(0)?).map_err(|_| Error::Corrupt)?;
        let raw_prio = i32::try_from(row.get::<i64>(3)?).map_err(|_| Error::Corrupt)?;
        out.push(JobOrderEntry {
            job: JobId(raw_id),
            package: row.get::<String>(1)?,
            position: row.get::<i64>(2)?,
            priority: Priority::from_signed(raw_prio),
            enabled: row.get::<i64>(4)? != 0,
            skipped: row.get::<i64>(5)? != 0,
        });
    }
    Ok(out)
}

fn lock_file(path: &Path) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}
