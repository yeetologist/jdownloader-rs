use http::{
    HeaderMap, HeaderValue, StatusCode,
    header::{DATE, ETAG, LAST_MODIFIED},
};
use jd_download::validators::{EntityTag, Validator, ValidatorError as Error, parse_date};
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
