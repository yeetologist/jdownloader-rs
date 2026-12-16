use http::{
    Response,
    header::{ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, RANGE},
};
use jd_download::probe::{self, Body, Probe};
use std::io::{self, Read};

type Test = Result<(), Box<dyn std::error::Error>>;

fn body(bytes: &'static [u8]) -> Body {
    Box::new(bytes)
}

#[test]
fn negotiates_known_length_and_validator() -> Test {
    let result = probe::probe(|headers| {
        assert_eq!(headers[RANGE], "bytes=0-0");
        assert_eq!(headers[ACCEPT_ENCODING], "identity");
        Response::builder()
            .status(206)
            .header(CONTENT_RANGE, "bytes 0-0/7")
            .header(ETAG, "\"tag\"")
            .body(body(b"a"))
            .map_err(io::Error::other)
    })?;
    let Probe::Ranges { total, validator } = result else {
        return Err("expected ranges".into());
    };
    assert_eq!(total, 7);
    assert_eq!(validator.if_range()?, "\"tag\"");
    Ok(())
}

#[test]
fn reuses_ignored_range_without_reading_body() -> Test {
    let mut requests = 0;
    let result = probe::probe(|_| {
        requests += 1;
        Ok(Response::new(body(b"original")))
    })?;
    let Probe::Full(mut full) = result else {
        return Err("expected full response".into());
    };
    assert_eq!(requests, 1);
    assert_eq!(io::read_to_string(full.body_mut())?, "original");
    Ok(())
}

#[test]
fn falls_back_once_without_usable_range_metadata() -> Test {
    for (status, range, tag) in [
        (206, "bytes 0-0/7", None),
        (206, "bytes 0-0/7", Some("W/\"tag\"")),
        (206, "bytes 0-0/*", Some("\"tag\"")),
        (416, "bytes */0", None),
    ] {
        let mut requests = 0;
        let result = probe::probe(|headers| {
            requests += 1;
            assert_eq!(headers[ACCEPT_ENCODING], "identity");
            if requests == 1 {
                let mut builder = Response::builder()
                    .status(status)
                    .header(CONTENT_RANGE, range);
                if let Some(value) = tag {
                    builder = builder.header(ETAG, value);
                }
                builder
                    .body(body(if status == 416 { b"error" } else { b"a" }))
                    .map_err(io::Error::other)
            } else {
                assert!(!headers.contains_key(RANGE));
                Ok(Response::new(body(b"")))
            }
        })?;
        assert!(matches!(result, Probe::Full(_)));
        assert_eq!(requests, 2);
    }
    Ok(())
}

#[test]
fn rejects_bad_status_framing_encoding_and_body_without_retry() {
    for (status, range, length, encoding, bytes) in [
        (206, "bytes 0-0/3", "1", "gzip", &b"x"[..]),
        (206, "bytes 1-1/3", "1", "identity", b"x"),
        (206, "bytes 0-1/3", "2", "identity", b"xx"),
        (206, "bytes 0-0/3", "2", "identity", b"x"),
        (206, "bytes 0-0/3", "1", "identity", b""),
        (206, "bytes 0-0/3", "1", "identity", b"xx"),
        (416, "bytes */1", "0", "identity", b""),
        (200, "bytes 0-0/3", "1", "identity", b"x"),
        (500, "invalid", "0", "identity", b""),
    ] {
        let mut attempts = 0;
        assert!(
            probe::probe(|_| {
                attempts += 1;
                Response::builder()
                    .status(status)
                    .header(CONTENT_RANGE, range)
                    .header(CONTENT_LENGTH, length)
                    .header(CONTENT_ENCODING, encoding)
                    .body(body(bytes))
                    .map_err(io::Error::other)
            })
            .is_err()
        );
        assert_eq!(attempts, 1);
    }
}

#[test]
fn bounds_probe_even_for_unending_response() {
    let result = probe::probe(|_| {
        Response::builder()
            .status(206)
            .header(CONTENT_RANGE, "bytes 0-0/3")
            .body(Box::new(io::repeat(0).take(1_000_000_000)) as Body)
            .map_err(io::Error::other)
    });
    assert!(matches!(result, Err(probe::Error::Range(_))));
}
