use jd_download::{
    assembly::{Assembly, Error, MAX_SEGMENTS},
    contentrange::{self, ContentRange, Segment},
    integrity::{self, Digest},
    publish::{self, Collision},
    ranges::{ByteRange, PlanError},
    writecancel::{self, Failure},
};
use jd_form::cancel::CancelToken;
use sha2::{Digest as _, Sha256};
use std::{
    fs,
    io::{self, Read, Seek},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn digest(data: &[u8]) -> Digest {
    Digest::from(<[u8; 32]>::from(Sha256::digest(data)))
}

fn segment(spec: &str) -> Result<Segment> {
    let ContentRange::Satisfied(segment) = spec.parse()? else {
        return Err("expected a satisfied range".into());
    };
    Ok(segment)
}

#[test]
fn shuffled_tail_first_seals_only_after_filling_the_gap() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut job = Assembly::new(dir.path(), 7, 3, digest(b"abcdefg"))?;
    job.write(segment("bytes 6-6/7")?, &mut &b"g"[..], &token)?;
    job.write(segment("bytes 0-2/7")?, &mut &b"abc"[..], &token)?;
    assert_eq!(job.written(), 4);
    assert_eq!(
        job.missing().collect::<Vec<_>>(),
        [ByteRange::closed(3, 5)?]
    );
    job.write(segment("bytes 3-5/7")?, &mut &b"def"[..], &token)?;
    assert_eq!(job.written(), 7);
    assert_eq!(job.missing().next(), None);
    let mut sealed = job.seal(&token)?;
    assert_eq!(sealed.stream_position()?, 0);
    let path = publish::publish(sealed, "verified", Collision::Fail)?;
    assert_eq!(fs::read(path)?, b"abcdefg");
    Ok(())
}

#[test]
fn sparse_zeroes_do_not_count_even_when_the_digest_would_match() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut job = Assembly::new(dir.path(), 5, 2, digest(b"ab\0\0e"))?;
    job.write(segment("bytes 0-1/5")?, &mut &b"ab"[..], &token)?;
    job.write(segment("bytes 4-4/5")?, &mut &b"e"[..], &token)?;
    let first = ByteRange::closed(2, 3)?;
    assert!(
        matches!(job.seal(&token), Err(Error::Incomplete { first_missing }) if first_missing == first)
    );
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

#[test]
fn rejects_duplicates_overlaps_and_inconsistent_totals_before_reading() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut job = Assembly::new(dir.path(), 6, 3, digest(b"abcdef"))?;
    let first = segment("bytes 0-2/6")?;
    job.write(first, &mut &b"abc"[..], &token)?;
    let mut untouched = &b"xxxxxx"[..];
    assert!(
        matches!(job.write(first, &mut untouched, &token), Err(Error::Duplicate(s)) if s == first)
    );
    for spec in [
        "bytes 2-4/6",
        "bytes 0-5/6",
        "bytes 3-4/6",
        "bytes 4-5/6",
        "bytes 3-5/*",
        "bytes 3-5/7",
        "bytes 18446744073709551614-18446744073709551614/*",
    ] {
        assert!(
            matches!(
                job.write(segment(spec)?, &mut untouched, &token),
                Err(Error::Unplanned(_))
            ),
            "{spec}"
        );
    }
    assert_eq!(untouched, b"xxxxxx");
    assert_eq!(job.written(), 3);
    job.write(segment("bytes 3-5/6")?, &mut &b"def"[..], &token)?;
    job.seal(&token)?;
    Ok(())
}

#[test]
fn short_long_and_failed_bodies_never_commit_or_overwrite_neighbors() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut job = Assembly::new(dir.path(), 9, 3, digest(b"abcdefghi"))?;
    job.write(segment("bytes 0-2/9")?, &mut &b"abc"[..], &token)?;
    job.write(segment("bytes 6-8/9")?, &mut &b"ghi"[..], &token)?;
    let middle = segment("bytes 3-5/9")?;
    assert!(matches!(
        job.write(middle, &mut &b"xy"[..], &token),
        Err(Error::Range(contentrange::Error::DeliveryMismatch {
            expected: 3,
            actual: 2
        }))
    ));
    let mut excess = &b"xxxxrest"[..];
    assert!(matches!(
        job.write(middle, &mut excess, &token),
        Err(Error::Copy(writecancel::CopyError {
            kind: Failure::Limit,
            written: 3,
            ..
        }))
    ));
    assert_eq!(excess, b"rest");
    let mut failure = (&b"x"[..]).chain(Failing);
    assert!(matches!(
        job.write(middle, &mut failure, &token),
        Err(Error::Copy(writecancel::CopyError {
            kind: Failure::Io(writecancel::Stage::Read, _),
            written: 1,
            ..
        }))
    ));
    assert_eq!(job.written(), 6);
    assert_eq!(job.missing().count(), 1);
    job.write(middle, &mut &b"def"[..], &token)?;
    job.seal(&token)?;
    Ok(())
}

struct Failing;
impl Read for Failing {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("synthetic failure"))
    }
}

#[test]
fn digest_failure_and_cancelled_seal_discard_the_tempfile() -> Result {
    let dir = tempfile::tempdir()?;
    for cancel in [false, true] {
        let token = CancelToken::default();
        let mut job = Assembly::new(dir.path(), 3, 3, digest(b"abc"))?;
        job.write(segment("bytes 0-2/3")?, &mut &b"bad"[..], &token)?;
        if cancel {
            token.cancel();
            assert!(matches!(job.seal(&token), Err(Error::Cancelled)));
        } else {
            assert!(
                matches!(job.seal(&token), Err(Error::Verify(integrity::Error::Mismatch {actual, ..})) if actual == digest(b"bad"))
            );
        }
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    }
    Ok(())
}

#[test]
fn bounded_plans_reject_impossible_lengths_before_creation() -> Result {
    let dir = tempfile::tempdir()?;
    let empty = digest(b"");
    assert!(matches!(
        Assembly::new(dir.path(), 0, 0, empty),
        Err(Error::Plan(PlanError::ZeroSegmentSize))
    ));
    assert!(matches!(
        Assembly::new(dir.path(), u64::MAX, u64::MAX, empty),
        Err(Error::Verify(integrity::Error::TooLong(_)))
    ));
    assert!(matches!(
        Assembly::new(dir.path(), MAX_SEGMENTS + 1, 1, empty),
        Err(Error::TooManySegments(_))
    ));
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    let max = Assembly::new(dir.path(), MAX_SEGMENTS, 1, empty)?;
    assert_eq!(max.missing().next(), Some(ByteRange::closed(0, 0)?));
    drop(max);
    let zero = Assembly::new(dir.path(), 0, u64::MAX, empty)?;
    assert_eq!(zero.missing().count(), 0);
    zero.seal(&CancelToken::default())?;
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}
