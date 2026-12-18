use jd_download::checkpoint::{Error, JobId, Repository};
use std::path::Path;
use tempfile::tempdir;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

async fn raw(path: &Path) -> std::result::Result<turso::Connection, Box<dyn std::error::Error>> {
    let db = turso::Builder::new_local(path.to_str().ok_or("invalid fixture path")?)
        .build()
        .await?;
    Ok(db.connect()?)
}

#[tokio::test]
async fn durable_restart_delete_and_reuse() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("resume.db");
    let id = JobId(42);
    assert!(Repository::open(&path).await.is_err());
    assert!(!path.exists());
    let repo = Repository::create(&path).await?;
    assert!(Repository::create(&path).await.is_err());
    assert_eq!(repo.read(id).await?, None);
    let start = repo.insert(id, 124).await?;
    assert_eq!((start.job, start.prefix, start.total), (id, 0, 124));
    assert!(matches!(repo.insert(id, 1).await, Err(Error::Duplicate)));
    let saved = repo.advance(id, start.generation, 95).await?;
    assert_eq!(saved.prefix, 95);
    drop(repo);
    let repo = Repository::open(&path).await?;
    assert_eq!(repo.read(id).await?, Some(saved));
    assert!(matches!(
        repo.delete(id, start.generation).await,
        Err(Error::Stale)
    ));
    let end = repo.advance(id, saved.generation, 124).await?;
    assert_eq!(end.prefix, end.total);
    repo.delete(id, end.generation).await?;
    assert!(matches!(
        repo.advance(id, end.generation, 0).await,
        Err(Error::Missing)
    ));
    drop(repo);
    let repo = Repository::open(&path).await?;
    assert_eq!(repo.read(id).await?, None);
    let fresh = repo.insert(id, 124).await?;
    for old in [start, saved, end] {
        assert!(matches!(
            repo.advance(id, old.generation, 1).await,
            Err(Error::Stale)
        ));
    }
    assert_eq!(repo.read(id).await?, Some(fresh));
    Ok(())
}

#[tokio::test]
async fn generated_size_and_job_boundaries() -> Result {
    let dir = tempdir()?;
    let repo = Repository::create(dir.path().join("sizes.db")).await?;
    let max = i64::MAX.cast_unsigned();
    for total in [max + 1, u64::MAX] {
        assert!(matches!(
            repo.insert(JobId(0), total).await,
            Err(Error::OutOfRange)
        ));
    }
    for total in (0..=62).map(|shift| 1_u64 << shift).chain([0, max]) {
        let id = JobId(total.wrapping_mul(2) + 1);
        let initial = repo.insert(id, total).await?;
        let saved = repo.advance(id, initial.generation, total).await?;
        assert_ne!(saved.generation, initial.generation);
        assert_eq!(saved.prefix, total);
        if total > 0 {
            assert!(matches!(
                repo.advance(id, saved.generation, total - 1).await,
                Err(Error::Regression)
            ));
        }
        assert!(matches!(
            repo.advance(id, saved.generation, total + 1).await,
            Err(Error::OutOfRange)
        ));
        assert_eq!(repo.read(id).await?, Some(saved));
    }
    Ok(())
}

#[tokio::test]
async fn writers_compete_for_one_generation() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("writers.db");
    let repo = Repository::create(&path).await?;
    let peer = Repository::open(&path).await?;
    let job = JobId(0);
    let initial = repo.insert(job, 100).await?;
    let (a, b) = tokio::join!(
        repo.advance(job, initial.generation, 25),
        peer.advance(job, initial.generation, 60)
    );
    let (winner, loser) = if a.is_ok() { (a?, b) } else { (b?, a) };
    assert!(matches!(loser, Err(Error::Stale)));
    assert_eq!(repo.read(job).await?, Some(winner));
    Ok(())
}

#[tokio::test]
async fn independent_files_and_rejected_schemas() -> Result {
    let dir = tempdir()?;
    let a = dir.path().join("a.db");
    let b = dir.path().join("b.db");
    let job = JobId(123);
    let first = Repository::create(&a).await?;
    let second = Repository::create(&b).await?;
    let row = first.insert(job, 5).await?;
    second.insert(job, 100).await?;
    drop(second);
    raw(&b)
        .await?
        .execute("PRAGMA user_version = 99", ())
        .await?;
    assert!(matches!(
        Repository::open(&b).await,
        Err(Error::UnsupportedVersion(99))
    ));
    assert!(matches!(
        Repository::open(&b).await,
        Err(Error::UnsupportedVersion(99))
    ));
    assert_eq!(first.read(job).await?, Some(row));
    let foreign = dir.path().join("foreign.db");
    raw(&foreign)
        .await?
        .execute_batch("CREATE TABLE other(x INTEGER); PRAGMA user_version = 1;")
        .await?;
    assert!(matches!(
        Repository::open(&foreign).await,
        Err(Error::InvalidSchema)
    ));
    Ok(())
}

#[tokio::test]
async fn failed_write_rolls_back_generation_and_prefix() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("failure.db");
    let repo = Repository::create(&path).await?;
    let job = JobId(5);
    let saved = repo.insert(job, 32).await?;
    let conn = raw(&path).await?;
    conn.execute(
        "CREATE TRIGGER stop_write BEFORE UPDATE ON checkpoints \
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
        (),
    )
    .await?;
    assert!(matches!(
        repo.advance(job, saved.generation, 16).await,
        Err(Error::Database(_))
    ));
    conn.execute("DROP TRIGGER stop_write", ()).await?;
    drop(conn);
    drop(repo);
    let repo = Repository::open(&path).await?;
    assert_eq!(repo.read(job).await?, Some(saved));
    let next = repo.advance(job, saved.generation, 16).await?;
    assert_eq!(next.generation.value(), saved.generation.value() + 1);
    Ok(())
}

#[tokio::test]
async fn regressed_clock_is_rejected_and_exhaustion_never_wraps() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("clock.db");
    let repo = Repository::create(&path).await?;
    let job = JobId(u64::MAX);
    let saved = repo.insert(job, 17).await?;
    drop(repo);
    raw(&path)
        .await?
        .execute("UPDATE checkpoint_clock SET generation = 0", ())
        .await?;
    assert!(matches!(Repository::open(&path).await, Err(Error::Corrupt)));
    raw(&path)
        .await?
        .execute("UPDATE checkpoint_clock SET generation = ?", [i64::MAX])
        .await?;
    let repo = Repository::open(&path).await?;
    assert!(matches!(
        repo.advance(job, saved.generation, 10).await,
        Err(Error::Exhausted)
    ));
    assert!(matches!(
        repo.insert(JobId(2), 0).await,
        Err(Error::Exhausted)
    ));
    assert_eq!(repo.read(job).await?, Some(saved));
    assert_eq!(repo.read(JobId(2)).await?, None);
    Ok(())
}

#[tokio::test]
async fn creation_refuses_an_orphan_wal_and_unversioned_files() -> Result {
    let dir = tempdir()?;
    let path = dir.path().join("orphan.db");
    let wal = dir.path().join("orphan.db-wal");
    std::fs::write(&wal, b"fixture")?;
    assert!(matches!(
        Repository::create(&path).await,
        Err(Error::InvalidPath)
    ));
    assert!(!path.exists());
    assert_eq!(std::fs::read(wal)?, b"fixture");
    let empty = dir.path().join("empty.db");
    std::fs::File::create_new(&empty)?;
    assert!(matches!(
        Repository::open(empty).await,
        Err(Error::UnsupportedVersion(0))
    ));
    Ok(())
}
