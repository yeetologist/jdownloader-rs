use jd_download::staging::{Error, Stage};
use jd_form::{incremental, limits::Limits, redirect::Method};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::thread;
use tempfile::tempdir;

type Test = Result<(), Box<dyn std::error::Error + Send + Sync>>;

#[test]
fn only_uses_existing_directory() -> Test {
    let dir = tempdir()?;
    let missing = dir.path().join("missing");
    assert!(
        matches!(Stage::new(&missing, 1), Err(Error::Create(e)) if e.kind() == io::ErrorKind::NotFound)
    );
    assert!(!missing.exists());
    fs::write(&missing, b"original")?;
    assert!(matches!(Stage::new(&missing, 1), Err(Error::Create(_))));
    assert_eq!(fs::read(&missing)?, b"original");
    Ok(())
}

#[test]
fn seal_hands_off_without_publishing() -> Test {
    let dir = tempdir()?;
    let destination = dir.path().join("object");
    fs::write(&destination, b"old")?;
    let mut stage = Stage::new(dir.path(), u64::MAX)?;
    assert_eq!(stage.progress(), 0);
    stage.write_all(b"new")?;
    stage.flush()?;
    stage.write_all(b" bytes")?;
    assert_eq!(stage.progress(), 9);
    let sealed = stage.seal(9)?;
    assert_eq!(sealed.path().parent(), Some(dir.path()));
    assert_eq!(fs::read(sealed.path())?, b"new bytes");
    assert_eq!(fs::read(destination)?, b"old");
    drop(sealed);
    assert_eq!(dir.path().read_dir()?.count(), 1);
    Ok(())
}

#[test]
fn over_limit_is_atomic_and_terminal() -> Test {
    let dir = tempdir()?;
    let mut stage = Stage::new(dir.path(), 5)?;
    stage.write_all(b"abc")?;
    let error = stage.write(b"def").err().ok_or("write succeeded")?;
    assert!(matches!(
        error.get_ref().and_then(|e| e.downcast_ref::<Error>()),
        Some(Error::Limit { max_len: 5, .. })
    ));
    assert_eq!(stage.progress(), 3);
    assert!(stage.is_poisoned());
    assert!(stage.write_all(b"de").is_err());
    assert!(stage.flush().is_err());
    assert!(matches!(stage.seal(3), Err(Error::Poisoned)));
    assert_eq!(dir.path().read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn exact_length_boundaries() -> Test {
    let dir = tempdir()?;
    for len in [0, 1, 2, 127, 4095, 4096, 4097, 8191, 8192, 8193, 32769] {
        let bytes: Vec<_> = (0..len).map(|i: usize| (i * 31).to_le_bytes()[0]).collect();
        for chunk in [1, 73, 8192] {
            let mut stage = Stage::new(dir.path(), len as u64)?;
            for part in bytes.chunks(chunk) {
                stage.write_all(part)?;
            }
            assert_eq!(stage.write(&[])?, 0);
            let sealed = stage.seal(len as u64)?;
            assert_eq!(fs::read(sealed.path())?, bytes);
        }
        for expected in [(len as u64).wrapping_sub(1), len as u64 + 1] {
            let mut stage = Stage::new(dir.path(), u64::MAX)?;
            stage.write_all(&bytes)?;
            assert!(
                matches!(stage.seal(expected), Err(Error::Length { actual, .. }) if actual == len as u64)
            );
        }
        assert_eq!(dir.path().read_dir()?.count(), 0);
    }
    Ok(())
}

#[test]
fn concurrent_stages_are_independent() -> Test {
    let dir = tempdir()?;
    let workers: Vec<_> = (0..12_u8)
        .map(|id| {
            let path = dir.path().to_owned();
            thread::spawn(
                move || -> Result<_, Box<dyn std::error::Error + Send + Sync>> {
                    let mut stage = Stage::new(&path, 512)?;
                    stage.write_all(&[id; 512])?;
                    match id % 3 {
                        0 => stage.abort()?,
                        1 => drop(stage),
                        _ => return Ok(Some((id, stage.seal(512)?))),
                    }
                    Ok(None)
                },
            )
        })
        .collect();
    let mut files = Vec::new();
    for worker in workers {
        if let Some(file) = worker.join().map_err(|_| "worker failed")?? {
            files.push(file);
        }
    }
    assert_eq!(files.len(), 4);
    assert_eq!(dir.path().read_dir()?.count(), 4);
    for (id, file) in files {
        assert_eq!(fs::read(file.path())?, [id; 512]);
    }
    assert_eq!(dir.path().read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn abort_after_late_replay_error_and_retry() -> Test {
    let dir = tempdir()?;
    let limits = Limits {
        head: 1024,
        encoded: 1024,
        decoded: 1024,
        ratio: 10,
    };
    let mut stage = Stage::new(dir.path(), 3)?;
    let mut bad = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nHost: invalid\r\n\r\n".as_slice();
    assert!(matches!(
        incremental::replay(&mut bad, &mut stage, Method::Get, limits),
        Err(incremental::Error::Trailer(_))
    ));
    assert_eq!(stage.progress(), 3);
    stage.abort()?;
    assert_eq!(dir.path().read_dir()?.count(), 0);
    let mut good = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nxyz".as_slice();
    let mut retry = Stage::new(dir.path(), 3)?;
    let receipt = incremental::replay(&mut good, &mut retry, Method::Get, limits)?;
    let file = retry.seal(receipt.written)?;
    assert_eq!(fs::read(file.path())?, b"xyz");
    Ok(())
}

#[test]
fn seal_rechecks_file_length() -> Test {
    let dir = tempdir()?;
    let mut stage = Stage::new(dir.path(), 8)?;
    stage.write_all(b"complete")?;
    let path = dir
        .path()
        .read_dir()?
        .next()
        .ok_or("missing stage")??
        .path();
    fs::OpenOptions::new().write(true).open(&path)?.set_len(2)?;
    assert!(matches!(
        stage.seal(8),
        Err(Error::Length {
            expected: 8,
            actual: 2
        })
    ));
    assert!(!path.exists());
    Ok(())
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[test]
fn resume_from_open_file_copies_only_authenticated_prefix() -> Test {
    let dir = tempdir()?;
    let path = dir.path().join("old.partial");
    fs::write(&path, b"prefixSTALE")?;
    let mut original = fs::File::open(&path)?;
    let mut stage = Stage::new(dir.path(), 9)?;
    stage.copy_prefix(&mut original, 6, digest(b"prefix"))?;
    assert_eq!(stage.progress(), 6);
    let mut tail = Vec::new();
    original.read_to_end(&mut tail)?;
    assert_eq!(tail, b"STALE");
    stage.write_all(b"new")?;
    let sealed = stage.seal(9)?;
    assert_eq!(fs::read(sealed.path())?, b"prefixnew");
    assert_eq!(fs::read(path)?, b"prefixSTALE");
    Ok(())
}

struct Fragmented<'a> {
    bytes: &'a [u8],
    interrupt: bool,
    fragment: usize,
}

impl Read for Fragmented<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.interrupt = !self.interrupt;
        if self.interrupt {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.bytes.is_empty() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let n = buf.len().min(self.fragment);
        self.bytes.read(&mut buf[..n])
    }
}

#[test]
fn retries_interruptions_and_never_probes_past_prefix() -> Test {
    let dir = tempdir()?;
    let data: Vec<u8> = (0..=255).cycle().take(32771).collect();
    for len in [0, 1, 55, 56, 64, 8191, 8192, 8193, 16384, data.len()] {
        for fragment in [7, 1000, usize::MAX] {
            let bytes = &data[..len];
            let mut reader = Fragmented {
                bytes,
                interrupt: false,
                fragment,
            };
            let mut stage = Stage::new(dir.path(), len as u64)?;
            stage.copy_prefix(&mut reader, len as u64, digest(bytes))?;
            assert_eq!(reader.bytes, b"");
            let file = stage.seal(len as u64)?;
            assert_eq!(fs::read(file.path())?, bytes);
        }
    }
    Ok(())
}

#[test]
fn partial_failures_poison_even_when_seal_matches_progress() -> Test {
    let dir = tempdir()?;
    for len in [0, 1, 2, 8191, 8192, 8193, 20000] {
        let bytes = vec![5; len];
        let mut source = Fragmented {
            bytes: &bytes,
            interrupt: false,
            fragment: 37,
        };
        let mut stage = Stage::new(dir.path(), u64::MAX)?;
        assert!(
            matches!(stage.copy_prefix(&mut source, u64::MAX, [0;32]), Err(Error::Read(e)) if e.kind() == io::ErrorKind::BrokenPipe)
        );
        assert_eq!(stage.progress(), len as u64);
        assert!(stage.is_poisoned());
        assert!(matches!(stage.seal(len as u64), Err(Error::Poisoned)));
        let mut stage = Stage::new(dir.path(), u64::MAX)?;
        assert!(
            matches!(stage.copy_prefix(&mut bytes.as_slice(), u64::MAX, [0;32]), Err(Error::Length { expected: u64::MAX, actual }) if actual == len as u64)
        );
        assert!(stage.write_all(b"more").is_err());
        stage.abort()?;
        assert_eq!(dir.path().read_dir()?.count(), 0);
    }
    Ok(())
}

#[test]
fn invalid_prefix_is_never_sealable() -> Test {
    let dir = tempdir()?;
    let mut stage = Stage::new(dir.path(), 4)?;
    let mut source = b"abcd".as_slice();
    assert!(matches!(
        stage.copy_prefix(&mut source, 5, digest(b"abcde")),
        Err(Error::Limit { .. })
    ));
    assert_eq!(source, b"abcd");
    assert!(matches!(
        stage.copy_prefix(&mut source, 4, digest(b"abcd")),
        Err(Error::Poisoned)
    ));
    stage.abort()?;
    let mut stage = Stage::new(dir.path(), 5)?;
    stage.write_all(b"a")?;
    assert!(matches!(
        stage.copy_prefix(&mut source, 4, digest(b"abcd")),
        Err(Error::NotEmpty)
    ));
    assert_eq!(source, b"abcd");
    assert!(stage.is_poisoned());
    drop(stage);
    let mut stage = Stage::new(dir.path(), 4)?;
    assert!(matches!(
        stage.copy_prefix(&mut source, 4, digest(b"abce")),
        Err(Error::DigestMismatch)
    ));
    assert_eq!(stage.progress(), 4);
    assert!(matches!(stage.seal(4), Err(Error::Poisoned)));
    assert_eq!(dir.path().read_dir()?.count(), 0);
    Ok(())
}

#[test]
fn reader_cannot_claim_more_bytes_than_requested() -> Test {
    struct Invalid;
    impl Read for Invalid {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            Ok(buf.len() + 1)
        }
    }
    let dir = tempdir()?;
    let mut stage = Stage::new(dir.path(), 10)?;
    assert!(
        matches!(stage.copy_prefix(&mut Invalid, 1, digest(&[0])), Err(Error::Read(e)) if e.kind() == io::ErrorKind::InvalidData)
    );
    assert_eq!(stage.progress(), 0);
    assert!(stage.is_poisoned());
    stage.abort()?;
    Ok(())
}

#[test]
fn preallocated_stage_seals_only_at_reserved_length() -> Test {
    let dir = tempdir()?;
    let mut stage = Stage::new(dir.path(), 8)?;
    stage.preallocate(8)?;
    stage.write_all(b"abcd")?;
    assert!(matches!(
        stage.seal(8),
        Err(Error::Length {
            expected: 8,
            actual: 4
        })
    ));
    let mut stage = Stage::new(dir.path(), 8)?;
    stage.preallocate(8)?;
    stage.write_all(b"abcdefgh")?;
    let sealed = stage.seal(8)?;
    assert_eq!(fs::read(sealed.path())?, b"abcdefgh");
    Ok(())
}

#[test]
fn preallocation_respects_limit_and_requires_empty_stage() -> Test {
    let dir = tempdir()?;
    let mut stage = Stage::new(dir.path(), 4)?;
    assert!(matches!(stage.preallocate(5), Err(Error::Limit { .. })));
    let mut stage = Stage::new(dir.path(), 4)?;
    stage.write_all(b"a")?;
    assert!(matches!(stage.preallocate(4), Err(Error::NotEmpty)));
    Ok(())
}

#[test]
fn length_accounting_spans_beyond_four_gib() -> Test {
    let dir = tempdir()?;
    let large = (5u64 << 30) + 3;
    let mut stage = Stage::new(dir.path(), large)?;
    stage.write_all(b"xyz")?;
    assert!(matches!(
        stage.seal(large),
        Err(Error::Length { expected, actual: 3 }) if expected == large
    ));
    let mut stage = Stage::new(dir.path(), u64::from(u32::MAX) + 2)?;
    stage.write_all(b"x")?;
    assert_eq!(stage.progress(), 1);
    assert!(stage.seal(1).is_ok());
    Ok(())
}
