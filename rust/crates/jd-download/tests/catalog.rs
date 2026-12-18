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

#[tokio::test]
async fn history_survives_retry_forget_and_path_reuse() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("catalog.db");
    let output = dir.path().join("file");
    let catalog = Catalog::open(&db).await?;
    let url = "https://example.test/file";
    let id = catalog.add(url, &output, None).await?.id;
    for (from, to) in [
        (State::Queued, State::Paused),
        (State::Paused, State::Queued),
        (State::Queued, State::Running),
        (State::Running, State::Failed),
        (State::Failed, State::Queued),
        (State::Queued, State::Running),
        (State::Running, State::Completed),
    ] {
        assert_eq!(catalog.forget(id).await, Err(Error::InvalidTransition));
        catalog.transition(id, from, to).await?;
    }
    assert_eq!(
        catalog.transition(id, State::Running, State::Failed).await,
        Err(Error::Stale)
    );
    assert_eq!(catalog.add(url, &output, None).await, Err(Error::Duplicate));
    std::fs::write(&output, b"published")?;
    catalog.forget(id).await?;
    assert_eq!(catalog.forget(id).await, Err(Error::Stale));
    drop(catalog);
    let catalog = Catalog::open(&db).await?;
    assert_eq!(catalog.list().await?, []);
    let next = catalog.add(url, &output, None).await?.id;
    assert_eq!(next, JobId(2));
    catalog
        .transition(next, State::Queued, State::Cancelled)
        .await?;
    catalog.forget(next).await?;
    drop(catalog);
    let catalog = Catalog::open(&db).await?;
    let entries = catalog.history().await?;
    assert_eq!(
        entries.iter().map(|e| (e.id, e.state)).collect::<Vec<_>>(),
        [
            (id, State::Failed),
            (id, State::Completed),
            (next, State::Cancelled)
        ]
    );
    assert!(entries.iter().all(|e| e.output == output));
    assert_eq!(catalog.add(url, &output, None).await?.id, JobId(3));
    assert_eq!(std::fs::read(output)?, b"published");
    Ok(())
}

async fn legacy(path: &Path) -> Result<turso::Connection> {
    let db = turso::Builder::new_local(path.to_str().ok_or("invalid path")?)
        .build()
        .await?;
    let conn = db.connect()?;
    conn.execute(
        "CREATE TABLE catalog_jobs (id INTEGER PRIMARY KEY CHECK (id > 0), \
        url TEXT NOT NULL, output TEXT NOT NULL, digest TEXT, \
        state INTEGER NOT NULL CHECK (state BETWEEN 0 AND 5)) STRICT",
        (),
    )
    .await?;
    conn.execute(
        "CREATE UNIQUE INDEX catalog_output ON catalog_jobs (output)",
        (),
    )
    .await?;
    conn.execute("PRAGMA user_version = 1", ()).await?;
    Ok(conn)
}

#[tokio::test]
async fn migrates_v1_once_without_losing_reservations() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("catalog.db");
    let conn = legacy(&db).await?;
    for state in 0..=5 {
        let output = dir.path().join(state.to_string());
        conn.execute(
            "INSERT INTO catalog_jobs VALUES (?, 'https://example.test/file', ?, NULL, ?)",
            (state + 10, output.to_str().ok_or("path")?, state),
        )
        .await?;
    }
    drop(conn);
    for _ in 0..2 {
        let catalog = Catalog::open(&db).await?;
        assert_eq!(catalog.list().await?.len(), 6);
        let entries = catalog.history().await?;
        assert_eq!(
            entries.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [JobId(13), JobId(14), JobId(15)]
        );
        assert_eq!(
            catalog
                .add("https://example.test/x", &dir.path().join("4"), None)
                .await,
            Err(Error::Duplicate)
        );
    }
    let catalog = Catalog::open(&db).await?;
    catalog.forget(JobId(14)).await?;
    assert_eq!(
        catalog
            .add("https://example.test/x", &dir.path().join("4"), None)
            .await?
            .id,
        JobId(16)
    );
    Ok(())
}

#[tokio::test]
async fn rejects_unexpected_legacy_schema_before_migration() -> Result {
    let dir = tempdir()?;
    let db = dir.path().join("catalog.db");
    let conn = legacy(&db).await?;
    conn.execute("CREATE TABLE other (id INTEGER)", ()).await?;
    drop(conn);
    assert!(matches!(
        Catalog::open(&db).await,
        Err(Error::InvalidSchema)
    ));
    let store = turso::Builder::new_local(db.to_str().ok_or("path")?)
        .build()
        .await?;
    let conn = store.connect()?;
    assert_eq!(
        conn.prepare("PRAGMA user_version")
            .await?
            .query_row(())
            .await?
            .get::<i64>(0)?,
        1
    );
    assert_eq!(
        conn.prepare("SELECT count(*) FROM sqlite_schema")
            .await?
            .query_row(())
            .await?
            .get::<i64>(0)?,
        3
    );
    Ok(())
}

#[tokio::test]
async fn media_job_persistence_dedup_and_v2_migration() {
    use jd_download::catalog::{Catalog, Error, MediaJobSpec, State};
    let dir = tempfile::TempDir::new().ok();
    let Some(dir) = dir else { return };
    let db = dir.path().join("catalog.db");
    let catalog = Catalog::open(&db).await;
    assert!(catalog.is_ok());
    let Ok(catalog) = catalog else { return };

    let spec = MediaJobSpec {
        extractor: "YouTube".to_owned(),
        media_id: "abc123".to_owned(),
        public_url: "https://example.org/watch?v=abc123".to_owned(),
        title: "Sample Media".to_owned(),
        duration_secs: Some(90),
        variant_key: "best".to_owned(),
        playlist_id: None,
        playlist_index: None,
        preferences_json: r#"{"quality":"best"}"#.to_owned(),
    };
    let out1 = dir.path().join("Sample Media.mp4");
    let out2 = dir.path().join("Sample Media (2).mp4");
    let job = catalog.add_media(&spec, &out1).await;
    assert!(job.is_ok());
    let Ok(job) = job else { return };

    let dup = catalog.add_media(&spec, &out2).await;
    assert_eq!(dup, Err(Error::Duplicate));

    let fetched = catalog.get_media(job.id).await;
    assert_eq!(fetched.ok().flatten().map(|r| r.spec), Some(spec.clone()));

    let reopened = Catalog::open(&db).await;
    assert!(reopened.is_ok());
    let Ok(reopened) = reopened else { return };
    let all_media = reopened.list_media().await.unwrap_or_default();
    assert_eq!(all_media.len(), 1);
    assert_eq!(all_media[0].job, job.id);

    assert!(
        reopened
            .transition(job.id, State::Queued, State::Running)
            .await
            .is_ok()
    );
    assert!(
        reopened
            .transition(job.id, State::Running, State::Completed)
            .await
            .is_ok()
    );
    assert!(reopened.forget(job.id).await.is_ok());
    assert_eq!(reopened.list_media().await.unwrap_or_default().len(), 0);
}
