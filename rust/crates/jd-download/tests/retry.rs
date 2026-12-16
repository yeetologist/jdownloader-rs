use http::{HeaderMap, HeaderValue, StatusCode, header::RETRY_AFTER};
use jd_download::retry::{Disposition, Failure, Local, RetryAfter, Transport};
use std::{
    io::ErrorKind,
    time::{Duration, UNIX_EPOCH},
};

#[test]
fn only_transient_download_statuses_are_retried() {
    for code in 100..=999 {
        let Ok(status) = StatusCode::from_u16(code) else {
            continue;
        };
        let failure = Failure::http(status, &HeaderMap::new(), UNIX_EPOCH);
        let expected = if [408, 425, 429, 500, 502, 503, 504].contains(&code) {
            Disposition::Retryable
        } else {
            Disposition::Terminal
        };
        assert_eq!(failure.disposition(), expected, "{status}");
    }
}

#[test]
fn read_disconnects_are_not_local_corruption() {
    for kind in [
        ErrorKind::UnexpectedEof,
        ErrorKind::ConnectionReset,
        ErrorKind::BrokenPipe,
        ErrorKind::ConnectionRefused,
        ErrorKind::NetworkUnreachable,
    ] {
        assert_eq!(
            Failure::Transport(Transport::Io(kind)).disposition(),
            Disposition::Retryable
        );
        assert_eq!(
            Failure::Local(Local::Io(kind)).disposition(),
            Disposition::Terminal
        );
    }
    for kind in [
        ErrorKind::TimedOut,
        ErrorKind::WouldBlock,
        ErrorKind::Interrupted,
    ] {
        for failure in [
            Failure::Transport(Transport::Io(kind)),
            Failure::Local(Local::Io(kind)),
        ] {
            assert_eq!(failure.disposition(), Disposition::Retryable);
        }
    }
    assert_eq!(
        Failure::Transport(Transport::TemporaryDns).disposition(),
        Disposition::Retryable
    );
    for failure in [
        Failure::Transport(Transport::Tls),
        Failure::Transport(Transport::Protocol),
        Failure::Transport(Transport::Io(ErrorKind::Other)),
        Failure::Local(Local::Integrity),
        Failure::Local(Local::Checkpoint),
        Failure::Local(Local::Io(ErrorKind::PermissionDenied)),
        Failure::Local(Local::Io(ErrorKind::StorageFull)),
    ] {
        assert_eq!(failure.disposition(), Disposition::Terminal);
    }
}

fn hint(raw: &[u8]) -> Result<RetryAfter, http::header::InvalidHeaderValue> {
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_bytes(raw)?);
    Ok(RetryAfter::parse(
        &headers,
        UNIX_EPOCH + Duration::from_millis(1250),
    ))
}

#[test]
fn server_time_is_relative_to_receipt_and_preserves_subseconds()
-> Result<(), http::header::InvalidHeaderValue> {
    for raw in [
        "Thu, 01 Jan 1970 00:00:04 GMT",
        "Thursday, 01-Jan-70 00:00:04 GMT",
        "Thu Jan  1 00:00:04 1970",
    ] {
        assert_eq!(
            hint(raw.as_bytes())?,
            RetryAfter::Delay(Duration::from_millis(2750))
        );
    }
    assert_eq!(
        hint(b"Thu, 01 Jan 1970 00:00:01 GMT")?,
        RetryAfter::Delay(Duration::ZERO)
    );
    assert_eq!(
        hint(b" \t000017 \t")?,
        RetryAfter::Delay(Duration::from_secs(17))
    );
    assert_eq!(
        hint(b"18446744073709551615")?,
        RetryAfter::Delay(Duration::from_secs(u64::MAX))
    );
    assert_eq!(hint(b"18446744073709551616")?, RetryAfter::Overflow);
    assert_eq!(hint(&[b'9'; 4096])?, RetryAfter::Overflow);
    Ok(())
}

#[test]
fn absent_and_invalid_server_hints_remain_distinct() -> Result<(), http::header::InvalidHeaderValue>
{
    for raw in [
        b"".as_slice(),
        b" ",
        b"+3",
        b"-1",
        b"0.2",
        b"1, 2",
        b"1\t2",
        b"\xff",
        b"Fri, 01 Jan 1970 00:00:04 GMT",
    ] {
        assert_eq!(hint(raw)?, RetryAfter::Invalid);
    }
    let mut headers = HeaderMap::new();
    assert_eq!(RetryAfter::parse(&headers, UNIX_EPOCH), RetryAfter::Absent);
    headers.append(RETRY_AFTER, HeaderValue::from_static("3"));
    headers.append(RETRY_AFTER, HeaderValue::from_static("7"));
    assert_eq!(RetryAfter::parse(&headers, UNIX_EPOCH), RetryAfter::Invalid);
    Ok(())
}
