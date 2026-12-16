use jd_download::{
    checkpoint::Repository,
    queue::{Error, JobId, Queue, State},
};
use std::path::Path;
use tempfile::tempdir;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

async fn raw(path: &Path) -> Result<turso::Connection> {
    let db = turso::Builder::new_local(path.to_str().ok_or("invalid fixture path")?)
        .build()
        .await?;
    Ok(db.connect()?)
}

#[tokio::test]
async fn dedicated_files_only() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("queue.db");
    assert!(Queue::open(&path).await.is_err());
    assert!(!path.exists());
    for name in [":memory:", "file:queue", "queue?mode=memory"] {
        assert!(matches!(Queue::create(name).await, Err(Error::InvalidPath)));
    }
    std::fs::write(dir.path().join("queue.db-wal"), b"orphan")?;
    assert!(matches!(
        Queue::create(&path).await,
        Err(Error::InvalidPath)
    ));
    assert!(!path.exists());
    let other = dir.path().join("checkpoints.db");
    let repo = Repository::create(&other).await?;
    let saved = repo.insert(JobId(7), 99).await?;
    drop(repo);
    assert!(Queue::create(&other).await.is_err());
    assert!(matches!(
        Queue::open(&other).await,
        Err(Error::InvalidSchema)
    ));
    assert_eq!(
        Repository::open(other).await?.read(saved.job).await?,
        Some(saved)
    );
    Ok(())
}

#[tokio::test]
async fn enqueue_is_durable_and_rejections_do_not_advance_order() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("queue.db");
    let queue = Queue::create(&path).await?;
    let id = JobId(u64::MAX);
    assert_eq!(queue.read(id).await?, None);
    let max = i64::MAX.cast_unsigned();
    let first = queue.enqueue(id, i32::MIN, max).await?;
    assert_eq!(
        (
            first.job,
            first.priority,
            first.total,
            first.order,
            first.state
        ),
        (id, i32::MIN, max, 1, State::Pending)
    );
    assert!(matches!(
        queue.enqueue(id, 10, 0).await,
        Err(Error::Duplicate)
    ));
    assert!(matches!(
        queue.enqueue(JobId(0), 0, max + 1).await,
        Err(Error::OutOfRange)
    ));
    let conn = raw(&path).await?;
    conn.execute("CREATE TRIGGER stop_insert BEFORE INSERT ON queue_jobs BEGIN SELECT RAISE(ABORT, 'injected'); END", ()).await?;
    assert!(matches!(
        queue.enqueue(JobId(0), 0, 23).await,
        Err(Error::Database(_))
    ));
    conn.execute("DROP TRIGGER stop_insert", ()).await?;
    drop(conn);
    drop(queue);
    let queue = Queue::open(&path).await?;
    assert_eq!(queue.read(id).await?, Some(first));
    assert_eq!(queue.read(JobId(0)).await?, None);
    assert_eq!(queue.enqueue(JobId(0), i32::MAX, 0).await?.order, 2);
    Ok(())
}

async fn legacy(path: &Path, total: i64) -> Result {
    let conn = raw(path).await?;
    conn.execute_batch("CREATE TABLE queue_pending (job INTEGER PRIMARY KEY, total INTEGER NOT NULL, ordinal INTEGER NOT NULL) STRICT; PRAGMA user_version = 1; INSERT INTO queue_pending VALUES (9, 12, 7);").await?;
    conn.execute("INSERT INTO queue_pending VALUES (-1, ?, 3)", [total])
        .await?;
    Ok(())
}

#[tokio::test]
async fn migration_preserves_pending_order_and_resumes_counter() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("legacy.db");
    legacy(&path, 55).await?;
    let queue = Queue::open(&path).await?;
    let entry = queue
        .read(JobId(u64::MAX))
        .await?
        .ok_or("missing migrated job")?;
    assert_eq!(
        (entry.state, entry.priority, entry.total, entry.order),
        (State::Pending, 0, 55, 3)
    );
    assert_eq!(queue.enqueue(JobId(4), 0, 1).await?.order, 8);
    drop(queue);
    assert_eq!(Queue::open(path).await?.read(entry.job).await?, Some(entry));
    Ok(())
}

#[tokio::test]
async fn failed_migration_rolls_back_schema_and_version() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("legacy.db");
    legacy(&path, -1).await?;
    assert!(Queue::open(&path).await.is_err());
    let conn = raw(&path).await?;
    assert_eq!(
        conn.prepare("PRAGMA user_version")
            .await?
            .query_row(())
            .await?
            .get::<i64>(0)?,
        1
    );
    assert_eq!(
        conn.execute("UPDATE queue_pending SET total = 7 WHERE total = -1", ())
            .await?,
        1
    );
    drop(conn);
    drop(Queue::open(&path).await?);
    let conn = raw(&path).await?;
    conn.execute("PRAGMA user_version = 99", ()).await?;
    drop(conn);
    assert!(matches!(
        Queue::open(path).await,
        Err(Error::UnsupportedVersion(99))
    ));
    Ok(())
}
