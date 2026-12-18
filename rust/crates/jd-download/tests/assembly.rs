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

#[test]
fn generated_response_orders_match_an_independent_gap_model() -> Result {
    use http::{HeaderMap, StatusCode, header::CONTENT_RANGE};
    use jd_download::contentrange::{Decision, Request};

    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    for case in 0..120_usize {
        let width = 1 + case % 17;
        let length = 4 * width + 1 + case % width;
        let data: Vec<_> = (0..length).map(|n| (n ^ case).to_le_bytes()[0]).collect();
        let total = u64::try_from(length)?;
        let mut job = Assembly::new(dir.path(), total, u64::try_from(width)?, digest(&data))?;
        let mut remaining = Vec::new();
        for (index, body) in data.chunks(width).enumerate() {
            let start = u64::try_from(index * width)?;
            let end = start + u64::try_from(body.len())? - 1;
            remaining.push((ByteRange::closed(start, end)?, body));
        }
        let mut order = case;
        while !remaining.is_empty() {
            assert!(job.missing().eq(remaining.iter().map(|r| r.0)));
            let index = order % remaining.len();
            order /= remaining.len();
            let (ByteRange::Closed(range), mut body) = remaining.remove(index) else {
                return Err("expected a closed range".into());
            };
            let request = Request {
                start: range.first(),
                end_inclusive: Some(range.last()),
                expected_total: Some(total),
            };
            let mut headers = HeaderMap::new();
            let value = format!("bytes {}-{}/{total}", range.first(), range.last());
            headers.insert(CONTENT_RANGE, value.parse()?);
            let Decision::Append(response) =
                request.decide(StatusCode::PARTIAL_CONTENT, &headers)?
            else {
                return Err("expected a partial response".into());
            };
            job.write(response, &mut body, &token)?;
            let pending: usize = remaining.iter().map(|r| r.1.len()).sum();
            assert_eq!(job.written(), u64::try_from(length - pending)?);
        }
        let sealed = job.seal(&token)?;
        assert_eq!(fs::read(sealed.path())?, data);
    }
    assert_eq!(fs::read_dir(dir.path())?.count(), 0);
    Ok(())
}

struct CancelOnRead<'a>(&'a CancelToken);

impl Read for CancelOnRead<'_> {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        self.0.cancel();
        Ok(0)
    }
}

#[test]
fn cancellation_after_a_partial_or_exact_body_preserves_the_retry_slot() -> Result {
    let dir = tempfile::tempdir()?;
    let mut job = Assembly::new(dir.path(), 4, 2, digest(b"abcd"))?;
    let token = CancelToken::default();
    job.write(segment("bytes 2-3/4")?, &mut &b"cd"[..], &token)?;
    let head = segment("bytes 0-1/4")?;
    for prefix in [&b"x"[..], &b"xx"[..]] {
        let cancelled = CancelToken::default();
        let mut input = prefix.chain(CancelOnRead(&cancelled));
        assert!(matches!(
            job.write(head, &mut input, &cancelled),
            Err(Error::Cancelled)
        ));
        assert_eq!(job.written(), 2);
        assert_eq!(job.missing().next(), Some(ByteRange::closed(0, 1)?));
        let mut untouched = &b"ab"[..];
        assert!(matches!(
            job.write(head, &mut untouched, &cancelled),
            Err(Error::Cancelled)
        ));
        assert_eq!(untouched, b"ab");
    }
    job.write(head, &mut &b"ab"[..], &token)?;
    job.seal(&token)?;
    Ok(())
}

struct Stream {
    remaining: usize,
    interrupted: bool,
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        assert!(buf.len() <= writecancel::MAX_WRITE);
        self.interrupted = !self.interrupted;
        if self.interrupted {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = self.remaining.min(buf.len()).min(997);
        buf[..n].fill(37);
        self.remaining -= n;
        Ok(n)
    }
}

#[test]
fn large_body_uses_bounded_reads_and_retries_interrupts() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let mut hash = Sha256::new();
    for _ in 0..1024 {
        hash.update([37; 1024]);
    }
    let expected = Digest::from(<[u8; 32]>::from(hash.finalize()));
    let mut job = Assembly::new(dir.path(), 1 << 20, u64::MAX, expected)?;
    let mut body = Stream {
        remaining: 1 << 20,
        interrupted: false,
    };
    job.write(segment("bytes 0-1048575/1048576")?, &mut body, &token)?;
    assert_eq!(body.remaining, 0);
    job.seal(&token)?;
    Ok(())
}

#[test]
fn assembly_reserves_full_length_before_segments_arrive() -> Result {
    let dir = tempfile::tempdir()?;
    let token = CancelToken::default();
    let data = vec![7u8; 3 * 4096 + 5];
    let total = u64::try_from(data.len())?;
    let mut job = Assembly::new(dir.path(), total, 4096, digest(&data))?;
    let staged: u64 = fs::read_dir(dir.path())?
        .map(|entry| entry.and_then(|e| e.metadata()).map(|m| m.len()))
        .sum::<io::Result<u64>>()?;
    assert_eq!(staged, total);
    for (index, chunk) in data.chunks(4096).enumerate().rev() {
        let first = index * 4096;
        let spec = format!("bytes {first}-{}/{total}", first + chunk.len() - 1);
        job.write(segment(&spec)?, &mut &chunk[..], &token)?;
    }
    let sealed = job.seal(&token)?;
    assert_eq!(fs::read(sealed.path())?, data);
    Ok(())
}
