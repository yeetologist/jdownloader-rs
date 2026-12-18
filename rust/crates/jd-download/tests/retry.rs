use http::{HeaderMap, HeaderValue, StatusCode, header::RETRY_AFTER};
use jd_download::retry::{
    Disposition, Error, Failure, Local, Policy, Retry, RetryAfter, State, Stop, Transport,
};
use jd_form::cancel::CancelToken;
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

const RESET: Failure = Failure::Transport(Transport::Io(ErrorKind::ConnectionReset));
const ZERO: Duration = Duration::ZERO;
const S: Duration = Duration::from_secs(1);

fn fixed() -> Policy {
    Policy {
        max_attempts: 4,
        max_elapsed: S * 60,
        initial_delay: S,
        max_delay: S * 3,
        jitter: false,
    }
}

fn engine(policy: Policy, deadline: Option<Duration>) -> Retry {
    Retry::with_policy(policy, 42, CancelToken::default(), ZERO, deadline)
}

#[test]
fn disconnect_throttle_and_overload_then_success() -> Result<(), Error> {
    let mut retry = engine(fixed(), None);
    assert_eq!(retry.fail(ZERO, RESET), Err(Error::NotRunning));
    assert_eq!(retry.begin(ZERO)?, 1);
    assert_eq!(retry.begin(ZERO), Err(Error::AlreadyRunning));
    assert_eq!(retry.fail(S, RESET)?, S);
    assert_eq!(retry.state(), State::WaitingUntil(S * 2));
    assert_eq!(retry.begin(S), Err(Error::TooEarly(S)));
    assert_eq!(retry.begin(S * 2)?, 2);
    let mut headers = HeaderMap::new();
    headers.insert(RETRY_AFTER, HeaderValue::from_static("7"));
    let throttled = Failure::http(StatusCode::TOO_MANY_REQUESTS, &headers, UNIX_EPOCH);
    assert_eq!(retry.fail(S * 3, throttled)?, S * 7);
    assert_eq!(retry.begin(S * 10)?, 3);
    headers.insert(
        RETRY_AFTER,
        HeaderValue::from_static("Thu, 01 Jan 1970 00:00:11 GMT"),
    );
    let overloaded = Failure::http(
        StatusCode::SERVICE_UNAVAILABLE,
        &headers,
        UNIX_EPOCH + S * 10,
    );
    assert_eq!(retry.fail(S * 10, overloaded)?, S * 3);
    assert_eq!(retry.begin(S * 14)?, 4);
    retry.succeed(S * 15)?;
    assert_eq!(retry.state(), State::Succeeded);
    assert_eq!(retry.begin(S * 16), Err(Error::Succeeded));
    assert_eq!(retry.attempts(), 4);
    Ok(())
}

#[test]
fn exhausted_or_terminal_failures_stay_stopped_until_reset() -> Result<(), Error> {
    let mut retry = engine(
        Policy {
            max_attempts: 1,
            ..fixed()
        },
        None,
    );
    retry.begin(ZERO)?;
    assert_eq!(retry.fail(ZERO, RESET), Err(Error::Stopped(Stop::Attempts)));
    assert_eq!(retry.begin(S), Err(Error::Stopped(Stop::Attempts)));
    retry.reset(S, None, CancelToken::default());
    assert_eq!(retry.attempts(), 0);
    retry.begin(S)?;
    let bad = Failure::Http {
        status: StatusCode::FORBIDDEN,
        retry_after: RetryAfter::Delay(S),
    };
    assert_eq!(retry.fail(S, bad), Err(Error::Stopped(Stop::Terminal(bad))));
    assert_eq!(retry.state(), State::Stopped(Stop::Terminal(bad)));
    assert_eq!(
        engine(
            Policy {
                max_attempts: 0,
                ..fixed()
            },
            None
        )
        .begin(ZERO),
        Err(Error::Stopped(Stop::Attempts))
    );
    Ok(())
}

#[test]
fn elapsed_and_absolute_limits_include_work_wait_and_oversleep() -> Result<(), Error> {
    for (deadline, reason) in [(None, Stop::Elapsed), (Some(S * 10), Stop::Deadline)] {
        let end = deadline.unwrap_or(S * 60);
        let mut retry = engine(fixed(), deadline);
        retry.begin(ZERO)?;
        assert_eq!(
            retry.fail(end.saturating_sub(S), RESET),
            Err(Error::Stopped(reason))
        );
        retry.reset(ZERO, deadline, CancelToken::default());
        retry.begin(ZERO)?;
        retry.fail(ZERO, RESET)?;
        assert_eq!(retry.begin(end), Err(Error::Stopped(reason)));
        retry.reset(ZERO, deadline, CancelToken::default());
        retry.begin(ZERO)?;
        assert_eq!(retry.succeed(end), Err(Error::Stopped(reason)));
    }
    let mut retry = engine(fixed(), Some(ZERO));
    assert_eq!(retry.begin(ZERO), Err(Error::Stopped(Stop::Deadline)));
    retry.reset(S * 100, None, CancelToken::default());
    retry.begin(S * 101)?;
    assert_eq!(retry.fail(S * 100, RESET), Err(Error::ClockRegression));
    assert_eq!(retry.fail(S * 102, RESET)?, S);
    Ok(())
}

#[test]
fn cancellation_is_sticky_before_during_and_between_attempts() -> Result<(), Error> {
    let token = CancelToken::default();
    let mut retry = Retry::new(7, token.clone());
    token.cancel();
    let cancelled = Error::Stopped(Stop::Cancelled);
    assert_eq!(retry.begin(ZERO), Err(cancelled));
    let fresh = CancelToken::default();
    retry.reset(ZERO, None, fresh.clone());
    retry.begin(ZERO)?;
    fresh.cancel();
    assert_eq!(retry.fail(S, RESET), Err(cancelled));
    let next = CancelToken::default();
    retry.reset(S, None, next.clone());
    retry.begin(S)?;
    retry.fail(S, RESET)?;
    next.cancel();
    assert_eq!(retry.check(S), Err(cancelled));
    assert_eq!(retry.begin(S * 20), Err(cancelled));
    Ok(())
}

#[test]
fn generated_seeded_schedules_replay_without_polling_bias() -> Result<(), Error> {
    let policy = Policy {
        max_attempts: 121,
        max_elapsed: Duration::MAX,
        initial_delay: Duration::from_nanos(1),
        max_delay: S * 31,
        jitter: true,
    };
    let mut distinct = std::collections::BTreeSet::new();
    for seed in 0..64 {
        let mut retry = Retry::with_policy(policy, seed, CancelToken::default(), ZERO, None);
        let mut schedule = Vec::new();
        for pass in 0..2 {
            let mut now = ZERO;
            let mut bound = policy.initial_delay;
            for n in 1..=120 {
                assert_eq!(retry.begin(now)?, n);
                let delay = retry.fail(now, RESET)?;
                assert!(delay > ZERO && delay <= bound && delay * 2 >= bound);
                if pass == 0 {
                    schedule.push(delay);
                    assert_eq!(retry.begin(now), Err(Error::TooEarly(delay)));
                } else {
                    assert_eq!(schedule[n as usize - 1], delay);
                }
                bound = (bound * 2).min(policy.max_delay);
                now += delay;
            }
            retry.reset(ZERO, None, CancelToken::default());
        }
        distinct.insert(schedule);
    }
    assert_eq!(distinct.len(), 64);
    Ok(())
}

#[test]
fn extreme_durations_never_wrap_into_early_attempts() -> Result<(), Error> {
    let policy = Policy {
        max_elapsed: Duration::MAX,
        max_delay: Duration::MAX,
        initial_delay: Duration::MAX / 2 + S,
        ..fixed()
    };
    let mut retry = engine(policy, None);
    retry.begin(ZERO)?;
    let first = retry.fail(ZERO, RESET)?;
    retry.begin(first)?;
    assert_eq!(retry.fail(first, RESET), Err(Error::Stopped(Stop::Elapsed)));
    retry.reset(Duration::MAX, None, CancelToken::default());
    retry.begin(Duration::MAX)?;
    assert_eq!(
        retry.fail(Duration::MAX, RESET),
        Err(Error::Stopped(Stop::TimeOverflow))
    );
    let mut jitter = engine(
        Policy {
            initial_delay: Duration::MAX,
            jitter: true,
            ..policy
        },
        None,
    );
    jitter.begin(ZERO)?;
    assert!(jitter.fail(ZERO, RESET)? >= Duration::MAX / 2);
    let mut retry = engine(fixed(), None);
    retry.begin(ZERO)?;
    let failure = Failure::Http {
        status: StatusCode::SERVICE_UNAVAILABLE,
        retry_after: RetryAfter::Overflow,
    };
    assert_eq!(
        retry.fail(ZERO, failure),
        Err(Error::Stopped(Stop::TimeOverflow))
    );
    Ok(())
}

#[test]
fn earlier_limit_wins_even_when_both_are_missed() -> Result<(), Error> {
    let mut retry = engine(fixed(), Some(S * 90));
    retry.begin(ZERO)?;
    assert_eq!(retry.check(S * 100), Err(Error::Stopped(Stop::Elapsed)));
    retry.reset(S * 80, Some(S * 90), CancelToken::default());
    retry.begin(S * 80)?;
    let busy = Failure::Http {
        status: StatusCode::TOO_MANY_REQUESTS,
        retry_after: RetryAfter::Delay(Duration::from_secs(u64::MAX)),
    };
    assert_eq!(
        retry.fail(S * 81, busy),
        Err(Error::Stopped(Stop::Deadline))
    );
    Ok(())
}

#[test]
fn zero_backoff_still_consumes_attempts_and_respects_server_minimum() -> Result<(), Error> {
    let mut retry = engine(
        Policy {
            max_delay: ZERO,
            max_attempts: 3,
            ..fixed()
        },
        None,
    );
    retry.begin(ZERO)?;
    assert_eq!(
        retry.fail(
            ZERO,
            Failure::Http {
                status: StatusCode::BAD_GATEWAY,
                retry_after: RetryAfter::Invalid
            }
        )?,
        ZERO
    );
    retry.begin(ZERO)?;
    assert_eq!(
        retry.fail(
            ZERO,
            Failure::Http {
                status: StatusCode::SERVICE_UNAVAILABLE,
                retry_after: RetryAfter::Delay(S)
            }
        )?,
        S
    );
    retry.begin(S)?;
    assert_eq!(retry.fail(S, RESET), Err(Error::Stopped(Stop::Attempts)));
    Ok(())
}

#[test]
fn default_offline_schedule_is_reproducible() -> Result<(), Error> {
    let mut retry = Retry::new(42, CancelToken::default());
    let mut now = ZERO;
    for nanos in [442_749_916, 960_274_421, 1_757_194_251, 3_891_934_391] {
        retry.begin(now)?;
        let delay = retry.fail(now, RESET)?;
        assert_eq!(delay, Duration::from_nanos(nanos));
        now += delay;
    }
    assert_eq!(retry.begin(now)?, 5);
    assert_eq!(retry.fail(now, RESET), Err(Error::Stopped(Stop::Attempts)));
    Ok(())
}
