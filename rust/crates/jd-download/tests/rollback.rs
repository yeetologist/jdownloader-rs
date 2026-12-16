use jd_download::rollback::{AppendTransaction, Decision, Error, Operation, Recovery};
use jd_form::transfer;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use tempfile::{NamedTempFile, tempfile};

fn seeded(bytes: &[u8]) -> io::Result<File> {
    let mut file = tempfile()?;
    file.write_all(bytes)?;
    file.sync_all()?;
    file.rewind()?;
    Ok(file)
}

fn verify(mut file: File, expected: &[u8]) -> io::Result<()> {
    assert_eq!(file.stream_position()?, expected.len() as u64);
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    assert_eq!(bytes, expected);
    Ok(())
}

#[test]
fn begin_refuses_both_kinds_of_mismatch_without_mutation() {
    for baseline in [0, 3, 5, u64::MAX] {
        let file = seeded(b"keep").unwrap();
        let mut observer = file.try_clone().unwrap();
        assert!(
            matches!(AppendTransaction::begin(file, baseline), Err(Error::Length {expected, actual: 4}) if expected == baseline)
        );
        assert_eq!(observer.stream_position().unwrap(), 0);
        observer.seek(io::SeekFrom::End(0)).unwrap();
        verify(observer, b"keep").unwrap();
    }
}

#[test]
fn checkpoint_guards_both_offsets_and_abort_keeps_only_synced_prefix() {
    let mut tx = AppendTransaction::begin(seeded(b"ab").unwrap(), 2).unwrap();
    tx.write_all(b"cde").unwrap();
    tx.flush().unwrap();
    assert_eq!((tx.baseline(), tx.offset()), (2, 5));
    for end in [0, 2, 4, 6, u64::MAX] {
        assert!(
            matches!(tx.checkpoint(2, end), Err(Error::Length {expected, actual: 5}) if expected == end)
        );
        assert_eq!(tx.baseline(), 2);
    }
    tx.checkpoint(2, 5).unwrap();
    tx.write_all(b"fg").unwrap();
    assert!(matches!(
        tx.checkpoint(2, 7),
        Err(Error::StaleCheckpoint {
            expected: 2,
            actual: 5
        })
    ));
    tx.checkpoint(5, 7).unwrap();
    tx.write_all(b"bad").unwrap();
    verify(tx.abort().unwrap(), b"abcdefg").unwrap();
    assert_eq!((tx.baseline(), tx.offset()), (7, 7));
    assert!(matches!(tx.commit(7), Err(Error::Closed)));
    assert!(matches!(tx.abort(), Err(Error::Closed)));
    assert!(tx.write_all(b"late").is_err());
}

#[test]
fn exact_commit_is_terminal_and_counts_prefix() {
    let mut tx = AppendTransaction::begin(seeded(b"prefix").unwrap(), 6).unwrap();
    assert_eq!(transfer::copy(&mut &b"payload"[..], &mut tx, 7).unwrap(), 7);
    for wrong in [7, 12, 14, u64::MAX] {
        assert!(matches!(
            tx.commit(wrong),
            Err(Error::Length { actual: 13, .. })
        ));
        assert_eq!(tx.baseline(), 6);
    }
    verify(tx.commit(13).unwrap(), b"prefixpayload").unwrap();
    assert_eq!(tx.baseline(), 13);
    assert!(tx.flush().is_err());
    assert!(matches!(tx.checkpoint(13, 13), Err(Error::Closed)));
    assert!(matches!(tx.abort(), Err(Error::Closed)));
}

#[test]
fn late_transfer_limit_error_can_be_rolled_back() {
    let mut tx = AppendTransaction::begin(seeded(b"ok").unwrap(), 2).unwrap();
    let error = transfer::copy(&mut &[1; 8193][..], &mut tx, 8192).unwrap_err();
    assert!(matches!(error.kind, transfer::ErrorKind::Limit));
    assert_eq!(tx.offset(), 8194);
    verify(tx.abort().unwrap(), b"ok").unwrap();
}

#[test]
fn length_drift_blocks_writes_sync_and_truncation() {
    for len in [0, 2, 4, 5, 7, 64] {
        let file = seeded(b"base").unwrap();
        let observer = file.try_clone().unwrap();
        let mut tx = AppendTransaction::begin(file, 4).unwrap();
        tx.write_all(b"xy").unwrap();
        observer.set_len(len).unwrap();
        assert!(
            matches!(tx.checkpoint(4, 6), Err(Error::Length {expected: 6, actual}) if actual == len)
        );
        assert!(matches!(tx.commit(6), Err(Error::Length { .. })));
        assert!(tx.write_all(b"z").is_err());
        assert!(matches!(tx.abort(), Err(Error::Length { .. })));
        assert_eq!(observer.metadata().unwrap().len(), len);
    }
}

#[test]
fn displaced_cursor_cannot_overwrite_prefix() {
    let file = seeded(b"prefix").unwrap();
    let mut alias = file.try_clone().unwrap();
    let mut tx = AppendTransaction::begin(file, 6).unwrap();
    alias.rewind().unwrap();
    assert!(matches!(
        tx.commit(6),
        Err(Error::Position {
            expected: 6,
            actual: 0
        })
    ));
    assert!(tx.write_all(b"x").is_err());
    verify(tx.abort().unwrap(), b"prefix").unwrap();
}

#[test]
fn failed_write_is_typed_and_requires_abort() {
    let mut temp = NamedTempFile::new().unwrap();
    temp.write_all(b"prefix").unwrap();
    let mut tx = AppendTransaction::begin(File::open(temp.path()).unwrap(), 6).unwrap();
    let error = tx.write_all(b"x").unwrap_err();
    assert!(matches!(
        error.get_ref().and_then(|e| e.downcast_ref::<Error>()),
        Some(Error::Io {
            operation: Operation::Write,
            ..
        })
    ));
    assert_eq!(tx.offset(), 6);
    assert!(matches!(tx.commit(6), Err(Error::AbortRequired)));
    assert!(matches!(tx.checkpoint(6, 6), Err(Error::AbortRequired)));
    assert_eq!(temp.as_file().metadata().unwrap().len(), 6);
}

#[test]
fn generated_splits_commit_or_restore_the_last_checkpoint() {
    let bytes: Vec<u8> = (0..=255).cycle().take(8193).collect();
    for end in [0, 1, 2, 31, 255, 4095, 4096, 8191, 8192, 8193] {
        for split in [0, end / 2, end] {
            for commit in [false, true] {
                let mut tx = AppendTransaction::begin(seeded(b"").unwrap(), 0).unwrap();
                tx.write_all(&bytes[..split]).unwrap();
                tx.checkpoint(0, split as u64).unwrap();
                tx.write_all(&bytes[split..end]).unwrap();
                if commit {
                    verify(tx.commit(end as u64).unwrap(), &bytes[..end]).unwrap();
                } else {
                    verify(tx.abort().unwrap(), &bytes[..split]).unwrap();
                }
            }
        }
    }
}

#[test]
fn crash_after_multiple_checkpoints_requires_explicit_tail_discard() {
    let temp = NamedTempFile::new().unwrap();
    let mut tx = AppendTransaction::begin(temp.reopen().unwrap(), 0).unwrap();
    tx.write_all(b"one").unwrap();
    tx.checkpoint(0, 3).unwrap();
    tx.write_all(b"two").unwrap();
    tx.checkpoint(3, 6).unwrap();
    tx.write_all(b"unverified").unwrap();
    drop(tx);
    let plan = Recovery::inspect(temp.reopen().unwrap(), 6).unwrap();
    assert_eq!(plan.decision(), Decision::Ahead { excess: 10 });
    assert!(matches!(
        plan.resume(),
        Err(Error::Length {
            expected: 6,
            actual: 16
        })
    ));
    let plan = Recovery::inspect(temp.reopen().unwrap(), 6).unwrap();
    assert!(matches!(
        plan.discard_tail(3),
        Err(Error::StaleCheckpoint {
            expected: 3,
            actual: 6
        })
    ));
    assert_eq!(temp.as_file().metadata().unwrap().len(), 16);
    let plan = Recovery::inspect(temp.reopen().unwrap(), 6).unwrap();
    let tx = plan.discard_tail(6).unwrap();
    assert_eq!((tx.baseline(), tx.offset()), (6, 6));
    drop(tx);
    let plan = Recovery::inspect(temp.reopen().unwrap(), 6).unwrap();
    assert_eq!(plan.decision(), Decision::Resume);
    let mut tx = plan.resume().unwrap();
    tx.write_all(b"three").unwrap();
    verify(tx.commit(11).unwrap(), b"onetwothree").unwrap();
}

#[test]
fn synced_data_without_a_persisted_checkpoint_is_still_an_uncommitted_tail() {
    let temp = NamedTempFile::new().unwrap();
    let mut tx = AppendTransaction::begin(temp.reopen().unwrap(), 0).unwrap();
    tx.write_all(b"payload").unwrap();
    tx.checkpoint(0, 7).unwrap();
    drop(tx);
    let plan = Recovery::inspect(temp.reopen().unwrap(), 0).unwrap();
    let mut tx = plan.discard_tail(0).unwrap();
    verify(tx.commit(0).unwrap(), b"").unwrap();
}

#[test]
fn short_file_is_never_extended_or_truncated_even_at_offset_extremes() {
    for checkpoint in [4, 8192, u64::MAX] {
        let file = seeded(b"abc").unwrap();
        let observer = file.try_clone().unwrap();
        let plan = Recovery::inspect(file, checkpoint).unwrap();
        assert_eq!(
            plan.decision(),
            Decision::Behind {
                missing: checkpoint - 3
            }
        );
        assert!(matches!(
            plan.discard_tail(checkpoint),
            Err(Error::Length { actual: 3, .. })
        ));
        let plan = Recovery::inspect(observer.try_clone().unwrap(), checkpoint).unwrap();
        assert!(matches!(
            plan.resume(),
            Err(Error::Length { actual: 3, .. })
        ));
        verify(
            AppendTransaction::begin(observer, 3)
                .unwrap()
                .commit(3)
                .unwrap(),
            b"abc",
        )
        .unwrap();
    }
}

#[test]
fn stale_inspection_cannot_authorize_truncation() {
    for changed in [0, 2, 3, 4, 9, 4096] {
        let file = seeded(b"abcde").unwrap();
        let observer = file.try_clone().unwrap();
        let plan = Recovery::inspect(file, 3).unwrap();
        observer.set_len(changed).unwrap();
        assert!(
            matches!(plan.discard_tail(3), Err(Error::Length { expected: 5, actual }) if actual == changed)
        );
        assert_eq!(observer.metadata().unwrap().len(), changed);
    }
    let file = seeded(b"abc").unwrap();
    let observer = file.try_clone().unwrap();
    let plan = Recovery::inspect(file, 3).unwrap();
    observer.set_len(4).unwrap();
    assert!(matches!(
        plan.resume(),
        Err(Error::Length {
            expected: 3,
            actual: 4
        })
    ));
}

#[test]
fn recovery_surfaces_truncation_failure_without_claiming_success() {
    let mut temp = NamedTempFile::new().unwrap();
    temp.write_all(b"prefix-tail").unwrap();
    let plan = Recovery::inspect(File::open(temp.path()).unwrap(), 6).unwrap();
    assert!(matches!(
        plan.discard_tail(6),
        Err(Error::Io {
            operation: Operation::Truncate,
            ..
        })
    ));
    assert_eq!(temp.as_file().metadata().unwrap().len(), 11);
}

#[cfg(unix)]
#[test]
fn directory_handles_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Recovery::inspect(File::open(dir.path()).unwrap(), 0),
        Err(Error::NotRegularFile)
    ));
    assert!(matches!(
        AppendTransaction::begin(File::open(dir.path()).unwrap(), 0),
        Err(Error::NotRegularFile)
    ));
}
