use jd_download::{integrity::Digest, reconcile};
use jd_form::cancel::CancelToken;
use sha2::Digest as _;
use std::fs;

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const DATA: &[u8] = b"reconciled bytes";

fn digest() -> Digest {
    let mut hash = sha2::Sha256::new();
    sha2::Digest::update(&mut hash, DATA);
    Digest::from(<[u8; 32]>::from(hash.finalize()))
}

#[test]
fn proof_reconciles_only_the_matching_published_file() -> Result {
    let root = tempfile::tempdir()?;
    let job = root.path().join("job");
    fs::create_dir(&job)?;
    let output = root.path().join("output.bin");
    fs::write(&output, DATA)?;
    reconcile::record(&job, DATA.len() as u64, digest())?;
    assert!(reconcile::inspect(
        &job,
        &output,
        Some(digest()),
        &CancelToken::default()
    )?);
    fs::write(&output, b"changed")?;
    assert!(reconcile::inspect(&job, &output, None, &CancelToken::default()).is_err());
    Ok(())
}

#[test]
fn absent_output_fails_closed_and_retry_replaces_proof() -> Result {
    let root = tempfile::tempdir()?;
    let job = root.path().join("job");
    fs::create_dir(&job)?;
    let output = root.path().join("output.bin");
    reconcile::record(&job, DATA.len() as u64, digest())?;
    assert!(!reconcile::inspect(
        &job,
        &output,
        None,
        &CancelToken::default()
    )?);
    reconcile::record(&job, 0, Digest::from([0; 32]))?;
    fs::write(&output, [])?;
    assert!(reconcile::inspect(&job, &output, None, &CancelToken::default()).is_err());
    Ok(())
}

#[test]
fn malformed_or_untrusted_paths_are_rejected() -> Result {
    let root = tempfile::tempdir()?;
    let job = root.path().join("job");
    fs::create_dir(&job)?;
    let output = root.path().join("output.bin");
    fs::write(&output, DATA)?;
    reconcile::record(&job, DATA.len() as u64, digest())?;
    let proof = job.join("completion.proof");
    fs::write(&proof, b"bad")?;
    assert!(reconcile::inspect(&job, &output, None, &CancelToken::default()).is_err());
    fs::remove_file(&proof)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&output, job.join("completion.proof"))?;
        assert!(reconcile::inspect(&job, &output, None, &CancelToken::default()).is_err());
        fs::remove_file(job.join("completion.proof"))?;
        symlink(&output, root.path().join("alias"))?;
        assert!(
            reconcile::inspect(
                &job,
                &root.path().join("alias"),
                None,
                &CancelToken::default()
            )
            .is_err()
        );
    }
    Ok(())
}

#[test]
fn cancellation_interrupts_reconciliation() -> Result {
    let root = tempfile::tempdir()?;
    let job = root.path().join("job");
    fs::create_dir(&job)?;
    let output = root.path().join("output.bin");
    fs::write(&output, DATA)?;
    reconcile::record(&job, DATA.len() as u64, digest())?;
    let token = CancelToken::default();
    token.cancel();
    assert!(matches!(
        reconcile::inspect(&job, &output, None, &token),
        Err(reconcile::Error::Cancelled)
    ));
    Ok(())
}
