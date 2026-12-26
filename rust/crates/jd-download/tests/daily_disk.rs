use jd_download::{
    catalog::Catalog,
    extraction::{Status, store::Store},
    insights::disk::collect_from_state,
};
use std::{error::Error, fs};

#[tokio::test]
async fn disk_overview_counts_extraction_queue_volumes_once() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    let out = dir.path().join("out");
    fs::create_dir_all(&state)?;
    fs::create_dir_all(&out)?;
    let queued = out.join("queued.zip");
    let running = out.join("running.zip");
    let done = out.join("done.zip");
    fs::write(&queued, vec![0u8; 1_000])?;
    fs::write(&running, vec![0u8; 3_000])?;
    fs::write(&done, vec![0u8; 7_000])?;
    let catalog = Catalog::open(&state.join("catalog.db")).await?;
    let empty = collect_from_state(&state, &catalog, true).await?;
    assert_eq!(empty.total_extraction_estimate_bytes, 0);

    let store = Store::open(&state.join("extraction.db")).await?;
    store.insert(&queued, "", "", Status::Queued, "").await?;
    let (run_id, _) = store.insert(&running, "", "", Status::Queued, "").await?;
    let (done_id, _) = store.insert(&done, "", "", Status::Queued, "").await?;
    store
        .transition(done_id, &[Status::Queued], Status::Done, "extracted")
        .await?;
    store
        .transition(run_id, &[Status::Queued], Status::Running, "")
        .await?;
    store.progress(run_id, 1_200, 3_000).await?;
    store.insert(&queued, "", "", Status::Queued, "").await?;

    let overview = collect_from_state(&state, &catalog, true).await?;
    assert_eq!(overview.total_extraction_estimate_bytes, 1_000 + 1_800);
    let counted: usize = overview.volumes.iter().map(|v| v.extraction_count).sum();
    assert_eq!(counted, 2);
    Ok(())
}
