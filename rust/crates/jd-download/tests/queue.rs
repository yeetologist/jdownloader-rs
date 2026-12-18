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

#[tokio::test]
async fn generated_priority_then_fifo_matches_stable_sort() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("priority.db");
    let queue = Queue::create(&path).await?;
    let mut expected = Vec::new();
    for i in 0..64_i32 {
        let priority = match i {
            0 => i32::MIN,
            63 => i32::MAX,
            n => n * 13 % 7 - 3,
        };
        let job =
            JobId(u64::MAX.wrapping_sub(u64::try_from(i)?.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        expected.push(queue.enqueue(job, priority, u64::try_from(i)?).await?);
    }
    drop(queue);
    let queue = Queue::open(&path).await?;
    expected.sort_by_key(|entry| std::cmp::Reverse(entry.priority));
    for mut entry in expected {
        let claim = queue.claim().await?.ok_or("lost pending job")?;
        entry.state = State::Claimed;
        assert_eq!(claim.entry(), entry);
        queue.complete(claim).await?;
        assert!(matches!(queue.requeue(claim).await, Err(Error::Stale)));
    }
    assert_eq!(queue.claim().await?, None);
    Ok(())
}

#[tokio::test]
async fn requeue_goes_to_back_and_invalidates_prior_attempt() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("retry.db");
    let queue = Queue::create(&path).await?;
    let first = JobId(8);
    queue.enqueue(first, 1, 90).await?;
    queue.enqueue(JobId(2), 1, 1).await?;
    let old = queue.claim().await?.ok_or("missing first claim")?;
    queue.requeue(old).await?;
    assert!(matches!(queue.complete(old).await, Err(Error::Stale)));
    let second = queue.claim().await?.ok_or("missing equal priority job")?;
    assert_eq!(second.entry().job, JobId(2));
    let retry = queue.claim().await?.ok_or("missing retry")?;
    assert_eq!(retry.entry().job, first);
    assert_eq!(retry.entry().order, 3);
    assert!(matches!(queue.requeue(old).await, Err(Error::Stale)));
    assert!(matches!(queue.complete(old).await, Err(Error::Stale)));
    queue.complete(retry).await?;
    assert_eq!(queue.enqueue(JobId(7), 0, 0).await?.order, 4);
    Ok(())
}

#[tokio::test]
async fn explicit_restart_recovers_only_claimed_and_invalidates_tokens() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("restart.db");
    let queue = Queue::create(&path).await?;
    for id in 0..4 {
        queue.enqueue(JobId(id), 0, 20).await?;
    }
    let done = queue.claim().await?.ok_or("missing first job")?;
    queue.complete(done).await?;
    let old = queue.claim().await?.ok_or("missing second job")?;
    let other = queue.claim().await?.ok_or("missing third job")?;
    drop(queue);
    let queue = Queue::open(&path).await?;
    assert_eq!(queue.read(JobId(1)).await?, Some(old.entry()));
    assert_eq!(queue.recover_interrupted().await?, 2);
    assert_eq!(queue.recover_interrupted().await?, 0);
    assert!(matches!(queue.requeue(other).await, Err(Error::Stale)));
    for id in 1..4 {
        let current = queue.claim().await?.ok_or("missing recovered job")?;
        assert_eq!(current.entry().job, JobId(id));
        assert!(matches!(queue.complete(old).await, Err(Error::Stale)));
        assert!(matches!(queue.requeue(other).await, Err(Error::Stale)));
        queue.complete(current).await?;
    }
    drop(queue);
    let queue = Queue::open(path).await?;
    assert_eq!(queue.claim().await?, None);
    assert_eq!(
        queue
            .read(JobId(0))
            .await?
            .ok_or("lost completed row")?
            .state,
        State::Complete
    );
    assert!(matches!(
        queue.enqueue(JobId(0), 0, 0).await,
        Err(Error::Duplicate)
    ));
    Ok(())
}

#[tokio::test]
async fn competing_handles_and_independent_databases() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("writers.db");
    let queue = Queue::create(&path).await?;
    let peer = Queue::open(&path).await?;
    let foreign = Queue::create(dir.path().join("other.db")).await?;
    for q in [&queue, &foreign] {
        q.enqueue(JobId(42), 0, 1).await?;
    }
    let (a, b) = tokio::join!(queue.claim(), peer.claim());
    let (a, b) = (a?, b?);
    assert_ne!(a.is_some(), b.is_some());
    let claim = a.or(b).ok_or("no winner")?;
    let other = foreign.claim().await?.ok_or("no independent claim")?;
    assert!(matches!(foreign.complete(claim).await, Err(Error::Stale)));
    assert!(matches!(queue.requeue(other).await, Err(Error::Stale)));
    foreign.complete(other).await?;
    let (finish, retry) = tokio::join!(queue.complete(claim), peer.requeue(claim));
    assert!(matches!(
        (finish, retry),
        (Ok(()), Err(Error::Stale)) | (Err(Error::Stale), Ok(()))
    ));
    Ok(())
}

#[tokio::test]
async fn counters_never_wrap_or_lose_a_claim() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("full.db");
    let queue = Queue::create(&path).await?;
    queue.enqueue(JobId(0), 0, 10).await?;
    queue.enqueue(JobId(1), 0, 10).await?;
    let claim = queue.claim().await?.ok_or("no initial claim")?;
    drop(queue);
    let conn = raw(&path).await?;
    conn.execute("UPDATE queue_clock SET last_order = ?", [i64::MAX])
        .await?;
    conn.execute(
        "UPDATE queue_jobs SET attempt = ? WHERE job = 1",
        [i64::MAX],
    )
    .await?;
    drop(conn);
    let queue = Queue::open(path).await?;
    assert!(matches!(queue.requeue(claim).await, Err(Error::Exhausted)));
    assert!(matches!(
        queue.enqueue(JobId(2), 1, 0).await,
        Err(Error::Exhausted)
    ));
    assert!(matches!(queue.claim().await, Err(Error::Exhausted)));
    assert_eq!(queue.read(JobId(0)).await?, Some(claim.entry()));
    queue.complete(claim).await?;
    Ok(())
}

#[tokio::test]
async fn reopen_rejects_a_regressed_order_counter_or_extra_schema() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("corrupt.db");
    let queue = Queue::create(&path).await?;
    queue.enqueue(JobId(1), 1, 100).await?;
    drop(queue);
    raw(&path)
        .await?
        .execute("UPDATE queue_clock SET last_order = 0", ())
        .await?;
    assert!(matches!(Queue::open(&path).await, Err(Error::Corrupt)));
    raw(&path)
        .await?
        .execute_batch(
            "UPDATE queue_clock SET last_order = 1; CREATE TABLE unexpected (number INTEGER);",
        )
        .await?;
    assert!(matches!(Queue::open(path).await, Err(Error::InvalidSchema)));
    Ok(())
}
