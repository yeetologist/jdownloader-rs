use jd_download::{
    catalog::{Catalog, Error, State},
    checkpoint::JobId,
    integrity::Digest,
};
use std::path::Path;
use tempfile::tempdir;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn digest() -> Digest {
    Digest::from([42; 32])
}

#[tokio::test]
async fn adds_lists_and_reopens_durable_jobs() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("catalog.db");
    let output = dir.path().join("download.bin");
    let catalog = Catalog::open(&db).await?;
    let job = catalog
        .add("https://example.test/file", &output, Some(digest()))
        .await?;
    assert_eq!(job.id, JobId(1));
    assert_eq!(catalog.list().await?, vec![job.clone()]);
    drop(catalog);
    let reopened = Catalog::open(&db).await?;
    assert_eq!(reopened.list().await?, vec![job]);
    Ok(())
}

#[tokio::test]
async fn validates_urls_outputs_and_unique_destinations() -> Result {
    let dir = tempdir()?;
    let catalog = Catalog::open(&dir.path().join("catalog.db")).await?;
    let output = dir.path().join("file");
    for url in [
        "ftp://example.test/file",
        "https://user@example.test/file",
        "https://example.test/file?secret=1",
        "https://example.test/file#part",
        "https://example.test/file with space",
    ] {
        assert!(matches!(
            catalog.add(url, &output, None).await,
            Err(Error::InvalidUrl)
        ));
    }
    for path in [Path::new("relative"), Path::new("/tmp/../file")] {
        assert!(matches!(
            catalog.add("https://example.test/file", path, None).await,
            Err(Error::InvalidOutput)
        ));
    }
    catalog.add("https://example.test/a", &output, None).await?;
    assert!(matches!(
        catalog.add("https://example.test/b", &output, None).await,
        Err(Error::Duplicate)
    ));
    Ok(())
}

#[tokio::test]
async fn compare_and_swap_transitions_are_rejected_or_applied() -> Result {
    let dir = tempdir()?;
    let catalog = Catalog::open(&dir.path().join("catalog.db")).await?;
    let output = dir.path().join("file");
    let job = catalog
        .add("http://example.test/file", &output, None)
        .await?;
    assert!(matches!(
        catalog
            .transition(job.id, State::Queued, State::Completed)
            .await,
        Err(Error::InvalidTransition)
    ));
    catalog
        .transition(job.id, State::Queued, State::Running)
        .await?;
    assert!(matches!(
        catalog
            .transition(job.id, State::Queued, State::Paused)
            .await,
        Err(Error::Stale)
    ));
    catalog
        .transition(job.id, State::Running, State::Paused)
        .await?;
    catalog
        .transition(job.id, State::Paused, State::Queued)
        .await?;
    catalog
        .transition(job.id, State::Queued, State::Cancelled)
        .await?;
    assert!(matches!(
        catalog
            .transition(job.id, State::Cancelled, State::Queued)
            .await,
        Err(Error::InvalidTransition)
    ));
    let second = catalog
        .add(
            "https://example.test/second",
            &dir.path().join("second"),
            None,
        )
        .await?;
    catalog
        .transition(second.id, State::Queued, State::Running)
        .await?;
    catalog
        .transition(second.id, State::Running, State::Failed)
        .await?;
    catalog
        .transition(second.id, State::Failed, State::Queued)
        .await?;
    catalog
        .transition(second.id, State::Queued, State::Running)
        .await?;
    catalog
        .transition(second.id, State::Running, State::Completed)
        .await?;
    Ok(())
}

#[tokio::test]
async fn dedicated_paths_are_required() -> Result {
    let dir = tempdir()?;
    assert!(matches!(
        Catalog::open(Path::new(":memory:")).await,
        Err(Error::InvalidPath)
    ));
    let database = dir.path().join("catalog.db");
    std::fs::create_dir(&database)?;
    assert!(matches!(
        Catalog::open(&database).await,
        Err(Error::InvalidPath)
    ));
    Ok(())
}
