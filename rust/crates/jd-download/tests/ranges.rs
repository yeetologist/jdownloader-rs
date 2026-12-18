use http::header::{ACCEPT_ENCODING, HeaderName, IF_RANGE, RANGE};
use http::{HeaderMap, HeaderValue, Method, Request};
use jd_download::ranges::{ApplyError, ByteRange, PlanError, RangeError, Segments};

const MAX: u64 = u64::MAX;

#[test]
fn canonical_examples() -> Result<(), RangeError> {
    for (text, range) in [
        ("bytes=0-0", ByteRange::closed(0, 0)?),
        ("bytes=200-999", ByteRange::closed(200, 999)?),
        ("bytes=0-", ByteRange::OpenEnded(0)),
        ("bytes=-1024", ByteRange::suffix(1024)?),
        ("bytes=18446744073709551615-", ByteRange::OpenEnded(MAX)),
        ("bytes=-18446744073709551615", ByteRange::suffix(MAX)?),
    ] {
        assert_eq!(text.parse::<ByteRange>()?, range);
        assert_eq!(range.to_string(), text);
    }
    assert_eq!(ByteRange::closed(1, 0), Err(RangeError::Reversed));
    assert_eq!(ByteRange::suffix(0), Err(RangeError::ZeroSuffix));
    Ok(())
}

#[test]
fn generated_decimal_and_binary_boundaries() -> Result<(), RangeError> {
    let mut points = vec![0, MAX];
    for base in [2_u64, 10] {
        let mut power = 1_u64;
        while let Some(next) = power.checked_mul(base) {
            points.extend([power - 1, power, power + 1, MAX - power]);
            power = next;
        }
    }
    for &first in &points {
        let open = ByteRange::OpenEnded(first);
        assert_eq!(open.to_string().parse::<ByteRange>()?, open);
        if first != 0 {
            let suffix = ByteRange::suffix(first)?;
            assert_eq!(suffix.to_string().parse::<ByteRange>()?, suffix);
        }
        for &last in &points {
            let text = format!("bytes={first}-{last}");
            let parsed = text.parse::<ByteRange>();
            if first > last {
                assert_eq!(parsed, Err(RangeError::Reversed));
            } else {
                let range = parsed?;
                assert_eq!(range, ByteRange::closed(first, last)?);
                assert_eq!(range.to_string(), text);
            }
        }
    }
    Ok(())
}

#[test]
fn rejects_noncanonical_or_ambiguous_input() {
    for text in [
        "",
        "bytes",
        "bytes=",
        "0-1",
        "bytes=-",
        "bytes=12",
        "Bytes=0-1",
        "items=0-1",
        " bytes=0-1",
        "bytes =0-1",
        "bytes= 0-1",
        "bytes=1-2 ",
        "bytes=0-1,2-3",
        "bytes=0-1,",
        "bytes=0--1",
        "bytes=1-2-3",
        "bytes=--1",
        "bytes=+1-2",
        "bytes=1-+2",
        "bytes=1-２",
        "bytes=00-",
        "bytes=0-01",
        "bytes=-01",
        "bytes=1-2\r\nX: y",
        "bytes=-1\0",
    ] {
        assert_eq!(
            text.parse::<ByteRange>(),
            Err(RangeError::Syntax),
            "{text:?}"
        );
    }
    assert_eq!("bytes=-0".parse::<ByteRange>(), Err(RangeError::ZeroSuffix));
    for number in ["18446744073709551616".to_owned(), "9".repeat(100_000)] {
        for text in [
            format!("bytes=-{number}"),
            format!("bytes={number}-"),
            format!("bytes=0-{number}"),
        ] {
            assert_eq!(text.parse::<ByteRange>(), Err(RangeError::Overflow));
        }
    }
}

#[test]
fn applies_only_to_get_and_preserves_unrelated_fields() -> Result<(), Box<dyn std::error::Error>> {
    for method in [
        Method::HEAD,
        Method::POST,
        Method::PUT,
        Method::DELETE,
        Method::PATCH,
        Method::OPTIONS,
        Method::from_bytes(b"get")?,
    ] {
        let mut headers = HeaderMap::new();
        assert_eq!(
            ByteRange::OpenEnded(0).apply(&method, &mut headers),
            Err(ApplyError::NotGet)
        );
        assert!(headers.is_empty());
    }
    let request = Request::get("/object")
        .header(IF_RANGE, "\"v2\"")
        .header("x-tag", "a")
        .header("x-tag", "b")
        .body(())?;
    let (mut parts, ()) = request.into_parts();
    ByteRange::closed(8, 11)?.apply(&parts.method, &mut parts.headers)?;
    assert_eq!(parts.headers[RANGE], "bytes=8-11");
    assert_eq!(parts.headers[ACCEPT_ENCODING], "identity");
    assert_eq!(parts.headers[IF_RANGE], "\"v2\"");
    assert!(parts.headers.get_all("x-tag").iter().eq(["a", "b"]));
    Ok(())
}

#[test]
fn conflicts_are_atomic_and_caller_can_retry() -> Result<(), Box<dyn std::error::Error>> {
    let range = ByteRange::suffix(3)?;
    for values in [
        vec!["gzip"],
        vec![""],
        vec!["*"],
        vec!["identity, gzip"],
        vec!["identity;q=0"],
        vec!["identity", "identity"],
        vec!["identity", "br"],
    ] {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.try_append(ACCEPT_ENCODING, HeaderValue::from_static(value))?;
        }
        let original = headers.clone();
        assert_eq!(
            range.apply(&Method::GET, &mut headers),
            Err(ApplyError::EncodingConflict)
        );
        assert_eq!(headers, original);
        headers.try_insert(ACCEPT_ENCODING, HeaderValue::from_static("IdEnTiTy"))?;
        range.apply(&Method::GET, &mut headers)?;
        assert_eq!(headers[ACCEPT_ENCODING], "IdEnTiTy");
        assert_eq!(headers[RANGE], "bytes=-3");
        assert_eq!(headers.len(), 2);
        let applied = headers.clone();
        assert_eq!(
            range.apply(&Method::GET, &mut headers),
            Err(ApplyError::RangeConflict)
        );
        assert_eq!(headers, applied);
    }
    let mut headers = HeaderMap::new();
    headers.try_insert("rAnGe", HeaderValue::from_static("bytes=0-"))?;
    assert_eq!(
        range.apply(&Method::GET, &mut headers),
        Err(ApplyError::RangeConflict)
    );
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[RANGE], "bytes=0-");
    Ok(())
}

#[test]
fn one_header_slot_is_not_enough_for_two_fields() -> Result<(), Box<dyn std::error::Error>> {
    let mut headers = HeaderMap::new();
    for index in 0..=u16::MAX {
        let name = HeaderName::from_bytes(format!("x-test-{index}").as_bytes())?;
        if headers
            .try_insert(name, HeaderValue::from_static("v"))
            .is_err()
        {
            break;
        }
    }
    headers.remove("x-test-0");
    let original = headers.clone();
    let range = ByteRange::OpenEnded(7);
    assert_eq!(
        range.apply(&Method::GET, &mut headers),
        Err(ApplyError::Capacity)
    );
    assert_eq!(headers, original);
    headers.remove("x-test-1");
    range.apply(&Method::GET, &mut headers)?;
    assert_eq!(headers[RANGE], "bytes=7-");
    assert_eq!(headers[ACCEPT_ENCODING], "identity");
    Ok(())
}

#[test]
fn rejects_inconsistent_checkpoints_and_zero_segment_size() {
    for length in [None, Some(0), Some(7), Some(MAX)] {
        assert!(matches!(
            Segments::new(0, length, 0),
            Err(PlanError::ZeroSegmentSize)
        ));
    }
    for length in [0, 1, 4096, MAX - 1] {
        assert!(
            matches!(Segments::new(MAX, Some(length), 1), Err(PlanError::PrefixBeyondLength { prefix: MAX, length: actual }) if actual == length)
        );
    }
}

#[test]
fn unknown_length_is_one_open_request_then_fused() -> Result<(), PlanError> {
    fn fused(_: &impl std::iter::FusedIterator) {}
    for prefix in [0, 1, 256, MAX - 1, MAX] {
        let mut plan = Segments::new(prefix, None, 64)?;
        fused(&plan);
        assert_eq!(plan.size_hint(), (1, Some(1)));
        assert_eq!(plan.clone().nth(1), None);
        assert_eq!(plan.next(), Some(ByteRange::OpenEnded(prefix)));
        assert_eq!(plan.size_hint(), (0, Some(0)));
        assert_eq!(plan.next(), None);
        assert_eq!(plan.next(), None);
    }
    Ok(())
}

#[test]
fn generated_known_segments_are_contiguous_bounded_and_exact()
-> Result<(), Box<dyn std::error::Error>> {
    for remaining in 0..=130 {
        for prefix in [0, 1, 4096, MAX - remaining] {
            let length = prefix + remaining;
            for limit in [1, 2, 3, 7, 64, 128, 129, MAX - 1, MAX] {
                let mut plan = Segments::new(prefix, Some(length), limit)?;
                let mut cursor = prefix;
                let mut count = usize::try_from(remaining.div_ceil(limit))?;
                while count > 0 {
                    assert_eq!(plan.size_hint(), (count, Some(count)));
                    let Some(ByteRange::Closed(range)) = plan.next() else {
                        return Err("expected a closed segment".into());
                    };
                    assert_eq!(range.first(), cursor);
                    assert!(range.last() < length);
                    assert_eq!(range.last() - range.first() + 1, limit.min(length - cursor));
                    cursor = range.last() + 1;
                    count -= 1;
                }
                assert_eq!(cursor, length);
                assert_eq!(plan.size_hint(), (0, Some(0)));
                assert_eq!(plan.next(), None);
                assert_eq!(plan.next(), None);
            }
        }
    }
    Ok(())
}

#[test]
fn huge_plans_can_skip_directly_to_tail_without_wrapping() -> Result<(), Box<dyn std::error::Error>>
{
    let mut bytes = Segments::new(0, Some(MAX), 1)?;
    let upper = usize::try_from(MAX).ok();
    assert_eq!(bytes.size_hint(), (usize::MAX, upper));
    assert_eq!(
        bytes.clone().last(),
        Some(ByteRange::closed(MAX - 1, MAX - 1)?)
    );
    if let Some(count) = upper {
        assert_eq!(
            bytes.nth(count - 2),
            Some(ByteRange::closed(MAX - 2, MAX - 2)?)
        );
        assert_eq!(bytes.size_hint(), (1, Some(1)));
        assert_eq!(bytes.next(), Some(ByteRange::closed(MAX - 1, MAX - 1)?));
        assert_eq!(bytes.next(), None);
    }
    let mut two = Segments::new(3, Some(MAX), MAX / 2 - 1)?;
    assert_eq!(
        two.clone().nth(1),
        Some(ByteRange::closed(MAX / 2 + 2, MAX - 1)?)
    );
    assert_eq!(two.nth(usize::MAX), None);
    assert_eq!(two.next(), None);
    Ok(())
}

#[test]
fn restart_uses_only_durable_bytes_after_interrupted_write()
-> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("partial");
    let mut output = std::fs::File::create(&path)?;
    let mut initial = Segments::new(0, Some(12), 5)?;
    assert_eq!(initial.next(), Some(ByteRange::closed(0, 4)?));
    output.write_all(b"abcde")?;
    output.sync_data()?;
    let checkpoint = output.metadata()?.len();
    assert_eq!(initial.next(), Some(ByteRange::closed(5, 9)?));
    output.write_all(b"xx")?;
    drop(output);
    let mut resumed = std::fs::OpenOptions::new().write(true).open(&path)?;
    resumed.set_len(checkpoint)?;
    std::io::Seek::seek(&mut resumed, std::io::SeekFrom::Start(checkpoint))?;
    let mut requests = Vec::new();
    for range in Segments::new(checkpoint, Some(12), 4)? {
        let mut headers = HeaderMap::new();
        range.apply(&Method::GET, &mut headers)?;
        requests.push(headers[RANGE].clone());
        let ByteRange::Closed(span) = range else {
            return Err("expected known length".into());
        };
        resumed.write_all(
            &b"abcdefghijkl"[usize::try_from(span.first())?..=usize::try_from(span.last())?],
        )?;
    }
    resumed.sync_data()?;
    assert_eq!(requests, ["bytes=5-8", "bytes=9-11"]);
    assert_eq!(std::fs::read(path)?, b"abcdefghijkl");
    Ok(())
}

#[test]
fn skipping_after_progress_matches_sequential_iteration() -> Result<(), PlanError> {
    for length in [62, MAX] {
        for limit in [1, 2, 6, 15, 60, 61, MAX] {
            let mut plan = Segments::new(length - 61, Some(length), limit)?;
            let _ = plan.next();
            let sequential: Vec<_> = plan.clone().collect();
            assert_eq!(plan.clone().last(), sequential.last().copied());
            for skip in 0..=sequential.len() + 1 {
                let mut jumped = plan.clone();
                assert_eq!(jumped.nth(skip), sequential.get(skip).copied());
                assert!(jumped.eq(sequential.iter().copied().skip(skip + 1)));
            }
        }
    }
    Ok(())
}
