use jd_download::{
    catalog::Catalog,
    checkpoint::JobId,
    live_queue::{LiveQueueStore, Priority},
};
use std::path::Path;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn wal(path: &Path) -> u64 {
    let mut name = path.as_os_str().to_owned();
    name.push("-wal");
    std::fs::metadata(name).map_or(0, |m| m.len())
}

#[tokio::test]
async fn per_operation_stores_keep_their_write_ahead_log_bounded() -> TestResult {
    let dir = tempfile::tempdir()?;
    let queue = dir.path().join("live_queue.db");
    let store = LiveQueueStore::open(&queue).await?;
    for id in 1..=600 {
        store
            .ensure_job(JobId(id), "Various files", Priority::Default)
            .await?;
    }
    assert!(wal(&queue) <= 2 << 20, "live queue wal {}", wal(&queue));
    assert_eq!(store.list_jobs().await?.len(), 600);
    let path = dir.path().join("catalog.db");
    let catalog = Catalog::open(&path).await?;
    for id in 0..600 {
        let output = dir.path().join(format!("f{id}.bin"));
        catalog
            .add(&format!("https://example.test/{id}"), &output, None)
            .await?;
    }
    assert!(wal(&path) <= 2 << 20, "catalog wal {}", wal(&path));
    assert_eq!(catalog.list().await?.len(), 600);
    Ok(())
}
