use http::{
    HeaderMap, HeaderValue, Method, Request, StatusCode,
    header::{
        DATE, ETAG, IF_MATCH, IF_MODIFIED_SINCE, IF_NONE_MATCH, IF_RANGE, IF_UNMODIFIED_SINCE,
        LAST_MODIFIED, RANGE,
    },
};
use jd_download::validators::{
    Decision, EntityTag, MAX_TAG_BYTES, Validator, ValidatorError as Error, parse_date,
};
use std::time::{Duration, UNIX_EPOCH};

const MODIFIED: &str = "Sun, 06 Nov 1994 08:49:37 GMT";
const SERVED: &str = "Sun, 06 Nov 1994 08:50:37 GMT";

fn dates() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(LAST_MODIFIED, HeaderValue::from_static(MODIFIED));
    headers.insert(DATE, HeaderValue::from_static(SERVED));
    headers
}

fn capture(headers: &HeaderMap) -> Result<Validator, Error> {
    Validator::capture(StatusCode::OK, headers)
}

#[test]
fn opaque_tag_octets_and_weak_prefix_are_exact() -> Result<(), Box<dyn std::error::Error>> {
    for byte in 0..=255 {
        let Ok(value) = HeaderValue::from_bytes(&[b'"', byte, b'"']) else {
            continue;
        };
        let parsed = EntityTag::parse(&value);
        assert_eq!(
            parsed.is_ok(),
            matches!(byte, 33 | 35..=126 | 128..=255),
            "{byte}"
        );
    }
    for raw in ["\"\"", "\"a,b\"", "\"a\\\"", "\"W/abc\""] {
        let tag = EntityTag::parse(&format!(" \t{raw} ").parse()?)?;
        assert!(!tag.is_weak());
        assert_eq!(tag.as_header(), raw);
        assert!(EntityTag::parse(&format!("W/{raw}").parse()?)?.is_weak());
    }
    for raw in [
        "",
        "*",
        "\"",
        "bare",
        "w/\"x\"",
        "W/ \"x\"",
        "\"a\",\"b\"",
        "\"a\\\"b\"",
        "\"a b\"",
    ] {
        assert_eq!(EntityTag::parse(&raw.parse()?), Err(Error::Invalid(ETAG)));
    }
    Ok(())
}

#[test]
fn capture_never_downgrades_an_etag() -> Result<(), Box<dyn std::error::Error>> {
    let mut headers = dates();
    headers.insert(ETAG, "W/\"weak\"".parse()?);
    assert_eq!(capture(&headers), Err(Error::WeakTag));
    headers.insert(ETAG, "broken".parse()?);
    assert_eq!(capture(&headers), Err(Error::Invalid(ETAG)));
    headers.insert(ETAG, "\"opaque\"".parse()?);
    headers.insert(DATE, "bad".parse()?);
    let saved = capture(&headers)?;
    assert_eq!(saved.if_range()?, "\"opaque\"");
    assert!(saved.if_range()?.is_sensitive());
    assert!(!format!("{saved:?}").contains("opaque"));
    assert_eq!(
        Validator::capture(StatusCode::PARTIAL_CONTENT, &headers)?,
        saved
    );
    assert_eq!(
        Validator::capture(StatusCode::NOT_MODIFIED, &headers),
        Err(Error::UnexpectedStatus(StatusCode::NOT_MODIFIED))
    );
    headers.append(ETAG, "\"opaque\"".parse()?);
    assert_eq!(capture(&headers), Err(Error::Ambiguous(ETAG)));
    Ok(())
}

#[test]
fn fallback_needs_single_valid_fields() -> Result<(), Box<dyn std::error::Error>> {
    for name in [DATE, LAST_MODIFIED] {
        let mut headers = dates();
        let original = headers.remove(&name).ok_or("missing fixture")?;
        assert_eq!(capture(&headers), Err(Error::Missing(name.clone())));
        headers.insert(&name, "bad".parse()?);
        assert_eq!(capture(&headers), Err(Error::Invalid(name.clone())));
        headers.insert(&name, original.clone());
        headers.append(&name, original);
        assert_eq!(capture(&headers), Err(Error::Ambiguous(name)));
    }
    for name in [DATE, LAST_MODIFIED, ETAG] {
        let mut headers = dates();
        headers.insert(ETAG, "\"private\"".parse()?);
        if name != ETAG {
            headers.remove(ETAG);
        }
        headers.get_mut(&name).ok_or("fixture")?.set_sensitive(true);
        assert_eq!(capture(&headers), Err(Error::Sensitive(name)));
    }
    Ok(())
}

#[test]
fn fallback_uses_whole_seconds_across_calendar_boundaries() -> Result<(), Box<dyn std::error::Error>>
{
    for base in [0, 86_399, 951_782_399, 2_147_483_647, 253_402_300_600] {
        let mut headers = dates();
        let time = UNIX_EPOCH + Duration::from_secs(base);
        headers.insert(LAST_MODIFIED, httpdate::fmt_http_date(time).parse()?);
        for delta in 0..=121 {
            let served = time + Duration::from_secs(delta);
            headers.insert(DATE, httpdate::fmt_http_date(served).parse()?);
            assert_eq!(capture(&headers).is_ok(), delta >= 60, "{base}+{delta}");
        }
        headers.insert(DATE, httpdate::fmt_http_date(UNIX_EPOCH).parse()?);
        assert_eq!(capture(&headers), Err(Error::InsufficientAge));
    }
    Ok(())
}

#[test]
fn strict_http_dates_normalize_obsolete_forms() -> Result<(), Box<dyn std::error::Error>> {
    for raw in [
        MODIFIED,
        "Sunday, 06-Nov-94 08:49:37 GMT",
        "Sun Nov  6 08:49:37 1994",
    ] {
        let mut headers = dates();
        headers.insert(LAST_MODIFIED, format!("\t{raw} ").parse()?);
        assert_eq!(capture(&headers)?.if_range()?, MODIFIED);
    }
    for raw in [
        "Sun, 06 Nov 1994 08:49:37.0 GMT",
        "Sun, 06 Nov 1994 08:49:60 GMT",
        "Mon, 06 Nov 1994 08:49:37 GMT",
        "Sunday, 06-Nov-94T08:49:37 GMT",
        "Sun, 31 Feb 1994 08:49:37 GMT",
        "Sun, 06 Nov 1994 08:49:37 UTC",
        "Sun, 06 Nov 1994 08:49:37 GMT, junk",
    ] {
        assert!(parse_date(&raw.parse()?).is_err(), "{raw}");
    }
    Ok(())
}

#[test]
fn attach_only_to_unconditional_single_position_ranges() -> Result<(), Box<dyn std::error::Error>> {
    let saved = capture(&dates())?;
    for raw in [
        "bytes=0-",
        "bytes=17-17",
        "BYTES=8-10",
        "bytes=18446744073709551615-",
        " bytes=004-009\t",
    ] {
        let mut request = Request::get("/").header(RANGE, raw).body(())?;
        saved.attach(&mut request)?;
        assert_eq!(request.headers()[IF_RANGE], MODIFIED);
        assert_eq!(request.headers()[RANGE], raw);
        assert_eq!(saved.attach(&mut request), Err(Error::Conflict(IF_RANGE)));
    }
    for raw in [
        "bytes=-12",
        "bytes=-",
        "bytes=1",
        "bytes=1-2,3-",
        "bytes=1--2",
        "bytes=1-0",
        "bytes=3- 4",
        "bytes=+3-",
        "bytes=3-+5",
        "items=1-",
        "bytes=18446744073709551616-",
        "bytes=0-18446744073709551616",
    ] {
        let mut request = Request::get("/").header(RANGE, raw).body(())?;
        assert_eq!(
            saved.attach(&mut request),
            Err(Error::Invalid(RANGE)),
            "{raw}"
        );
        assert!(!request.headers().contains_key(IF_RANGE));
    }
    Ok(())
}

#[test]
fn request_errors_leave_headers_untouched() -> Result<(), Box<dyn std::error::Error>> {
    let saved = capture(&dates())?;
    let mut request = Request::get("/").body(())?;
    assert_eq!(saved.attach(&mut request), Err(Error::Missing(RANGE)));
    request.headers_mut().append(RANGE, "bytes=5-".parse()?);
    for field in [
        IF_RANGE,
        IF_MATCH,
        IF_NONE_MATCH,
        IF_MODIFIED_SINCE,
        IF_UNMODIFIED_SINCE,
    ] {
        request.headers_mut().insert(&field, "existing".parse()?);
        let before = request.headers().clone();
        assert_eq!(
            saved.attach(&mut request),
            Err(Error::Conflict(field.clone()))
        );
        assert_eq!(request.headers(), &before);
        request.headers_mut().remove(field);
    }
    for method in [Method::HEAD, Method::POST, Method::PUT] {
        *request.method_mut() = method;
        assert_eq!(saved.attach(&mut request), Err(Error::NotGet));
    }
    *request.method_mut() = Method::GET;
    request.headers_mut().append(RANGE, "bytes=5-".parse()?);
    assert_eq!(saved.attach(&mut request), Err(Error::Ambiguous(RANGE)));
    assert!(!request.headers().contains_key(IF_RANGE));
    Ok(())
}

#[test]
fn partial_requires_same_strong_tag_without_downgrade() -> Result<(), Box<dyn std::error::Error>> {
    let mut headers = dates();
    headers.insert(ETAG, "\"AbC\"".parse()?);
    let saved = capture(&headers)?;
    let check = |h: &HeaderMap| saved.check(StatusCode::PARTIAL_CONTENT, h);
    assert_eq!(check(&headers), Ok(Decision::Matched));
    headers.append(ETAG, "\"AbC\"".parse()?);
    assert_eq!(check(&headers), Err(Error::Ambiguous(ETAG)));
    headers.remove(ETAG);
    assert_eq!(check(&headers), Err(Error::Missing(ETAG)));
    for (raw, err) in [
        ("\"abc\"", Error::Changed),
        ("W/\"AbC\"", Error::WeakTag),
        ("*", Error::Invalid(ETAG)),
    ] {
        headers.insert(ETAG, raw.parse()?);
        assert_eq!(check(&headers), Err(err));
    }
    Ok(())
}

#[test]
fn dated_partial_requires_same_second_and_fresh_evidence() -> Result<(), Box<dyn std::error::Error>>
{
    let mut headers = dates();
    let saved = capture(&headers)?;
    let check = |h: &HeaderMap| saved.check(StatusCode::PARTIAL_CONTENT, h);
    headers.insert(DATE, "Sun, 06 Nov 1994 08:51:37 GMT".parse()?);
    headers.insert(LAST_MODIFIED, "Sun Nov  6 08:49:37 1994".parse()?);
    assert_eq!(check(&headers), Ok(Decision::Matched));
    headers.insert(ETAG, "\"new\"".parse()?);
    assert_eq!(check(&headers), Err(Error::Changed));
    headers.remove(ETAG);
    for second in [36, 38] {
        headers.insert(
            LAST_MODIFIED,
            format!("Sun, 06 Nov 1994 08:49:{second} GMT").parse()?,
        );
        assert_eq!(check(&headers), Err(Error::Changed));
    }
    for field in [DATE, LAST_MODIFIED] {
        let mut broken = dates();
        broken.remove(&field);
        assert_eq!(check(&broken), Err(Error::Missing(field)));
    }
    Ok(())
}

#[test]
fn ignored_range_restarts_even_if_headers_match() -> Result<(), Error> {
    let headers = dates();
    let saved = capture(&headers)?;
    for status in [
        StatusCode::OK,
        StatusCode::PRECONDITION_FAILED,
        StatusCode::RANGE_NOT_SATISFIABLE,
    ] {
        assert_eq!(saved.check(status, &headers)?, Decision::Restart(status));
    }
    for status in [
        StatusCode::FOUND,
        StatusCode::NOT_MODIFIED,
        StatusCode::BAD_GATEWAY,
        StatusCode::NO_CONTENT,
    ] {
        assert_eq!(
            saved.check(status, &headers),
            Err(Error::UnexpectedStatus(status))
        );
    }
    Ok(())
}

#[test]
fn persisted_records_are_bounded_canonical_and_detect_damage()
-> Result<(), Box<dyn std::error::Error>> {
    let mut headers = dates();
    headers.insert("x-extra", "unrelated".parse()?);
    let dated = capture(&headers)?;
    headers.insert(ETAG, HeaderValue::from_bytes(b"\"opaque,\xff\"")?);
    for saved in [dated, capture(&headers)?] {
        let record = saved.encode();
        assert!(
            record
                .bytes()
                .all(|byte| byte.is_ascii_graphic() || byte == b' ')
        );
        assert!(!record.contains("unrelated"));
        assert!(!record.contains("opaque"));
        let restored = Validator::decode(&record)?;
        assert_eq!(saved, restored);
        assert_eq!(restored.encode(), record);
        let mut request = Request::get("/").header(RANGE, "bytes=20-").body(())?;
        restored.attach(&mut request)?;
        assert_eq!(request.headers()[IF_RANGE], saved.if_range()?);
        for end in 0..record.len() {
            assert_eq!(Validator::decode(&record[..end]), Err(Error::InvalidRecord));
            let mut broken = record.clone();
            broken.replace_range(end..=end, if &record[end..=end] == "0" { "1" } else { "0" });
            assert_eq!(Validator::decode(&broken), Err(Error::InvalidRecord));
        }
        assert!(Validator::decode(&record.to_ascii_uppercase()).is_err());
        assert!(Validator::decode(&format!("{record}\n")).is_err());
    }
    for size in [MAX_TAG_BYTES - 1, MAX_TAG_BYTES, MAX_TAG_BYTES + 1] {
        headers.insert(ETAG, format!("\"{}\"", "a".repeat(size - 2)).parse()?);
        if size <= MAX_TAG_BYTES {
            let saved = capture(&headers)?;
            assert_eq!(Validator::decode(&saved.encode())?, saved);
        } else {
            assert_eq!(capture(&headers), Err(Error::Invalid(ETAG)));
        }
    }
    Ok(())
}

#[test]
fn checksum_does_not_bypass_capture_or_canonicalization() {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    for payload in [
        "v1:e:572f227822",
        "v1:e:20227822",
        "v1:e:22FF22",
        "v1:e:220d0a22",
        "v1:e:2",
        "v2:e:227822",
        "v1:d:Sun, 06 Nov 1994 08:49:37 GMT|Sun, 06 Nov 1994 08:50:36 GMT",
        "v1:d:Sun Nov  6 08:49:37 1994|Sun, 06 Nov 1994 08:50:37 GMT",
    ] {
        let mut record = format!("{payload}#");
        for byte in Sha256::digest(payload.as_bytes()) {
            assert!(write!(record, "{byte:02x}").is_ok());
        }
        assert_eq!(Validator::decode(&record), Err(Error::InvalidRecord));
    }
}

#[test]
fn restart_replaces_old_evidence_only_after_new_capture() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("validator");
    std::fs::write(&path, capture(&dates())?.encode())?;
    let saved = Validator::decode(&std::fs::read_to_string(&path)?)?;
    let mut request = Request::get("/").header(RANGE, "bytes=4096-").body(())?;
    saved.attach(&mut request)?;
    let mut replacement = HeaderMap::new();
    replacement.insert(ETAG, "\"revision-2\"".parse()?);
    assert_eq!(
        saved.check(StatusCode::OK, &replacement)?,
        Decision::Restart(StatusCode::OK)
    );
    assert_eq!(
        saved.check(StatusCode::PARTIAL_CONTENT, &replacement),
        Err(Error::Changed)
    );
    let next = capture(&replacement)?;
    std::fs::write(&path, next.encode())?;
    let restored = Validator::decode(&std::fs::read_to_string(&path)?)?;
    assert_eq!(
        restored.check(StatusCode::PARTIAL_CONTENT, &replacement)?,
        Decision::Matched
    );
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)?
        .set_len(12)?;
    assert_eq!(
        Validator::decode(&std::fs::read_to_string(&path)?),
        Err(Error::InvalidRecord)
    );
    Ok(())
}
