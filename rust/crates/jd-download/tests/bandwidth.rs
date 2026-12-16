use jd_download::bandwidth::{Error, Limit, Limiter, Wait, wait_hint};
use jd_download::checkpoint::JobId;
use jd_form::cancel::CancelToken;
use std::io::{self, ErrorKind, Read, Write};
use std::time::Duration as D;

const A: JobId = JobId(1);
const B: JobId = JobId(2);
const C: JobId = JobId(3);

fn take(limiter: &mut Limiter, job: JobId, want: usize) -> Result<usize, Error> {
    let permit = limiter.request(job, want)?;
    let n = permit.bytes();
    permit.commit(n)?;
    Ok(n)
}

fn delay(ns: u64) -> Result<usize, Error> {
    Err(Error::WouldBlock(Wait::After(D::from_nanos(ns))))
}

#[test]
fn fractional_credit_survives_polls_but_not_full_buckets() -> Result<(), Error> {
    let mut l = Limiter::new(Limit::new(7, 5)?, D::ZERO);
    l.register(A, Limit::new(3, 2)?, CancelToken::default())?;
    assert_eq!(take(&mut l, A, 9)?, 2);
    assert_eq!(take(&mut l, A, 1), delay(333_333_334));
    for t in 1..=333 {
        l.advance(D::from_millis(t))?;
        assert_eq!(take(&mut l, A, 1), delay(333_333_334 - t * 1_000_000));
    }
    l.advance(D::from_nanos(333_333_334))?;
    assert_eq!(take(&mut l, A, 5)?, 1);
    assert_eq!(take(&mut l, A, 1), delay(333_333_333));
    l.advance(D::from_millis(1999))?;
    assert_eq!(take(&mut l, A, 9)?, 2);
    assert_eq!(take(&mut l, A, 1), delay(333_333_334));
    Ok(())
}

#[test]
fn invalid_inputs_clock_and_lifecycle_are_explicit() -> Result<(), Error> {
    assert_eq!(Limit::new(0, 8), Err(Error::ZeroRate));
    assert_eq!(Limit::new(1, 0), Err(Error::ZeroBurst));
    let cap = Limit::new(1, 2)?;
    let mut l = Limiter::new(cap, D::from_secs(2));
    assert_eq!(take(&mut l, A, 1), Err(Error::Unknown(A)));
    l.register(A, cap, CancelToken::default())?;
    assert_eq!(take(&mut l, A, 1)?, 1);
    assert_eq!(
        l.register(A, cap, CancelToken::default()),
        Err(Error::Duplicate(A))
    );
    assert_eq!(l.advance(D::ZERO), Err(Error::ClockRegression));
    l.advance(D::from_secs(2))?;
    assert_eq!(take(&mut l, A, 0), Err(Error::EmptyRequest));
    assert_eq!(take(&mut l, A, 2)?, 1);
    l.cancel(A)?;
    l.cancel(A)?;
    assert_eq!(take(&mut l, A, 1), Err(Error::Cancelled(A)));
    l.remove(A)?;
    assert_eq!(l.remove(A), Err(Error::Unknown(A)));
    l.register(A, cap, CancelToken::default())?;
    assert_eq!(take(&mut l, A, 2), delay(1_000_000_000));
    Ok(())
}

#[test]
fn reservations_refund_both_levels_and_overreports_fail_closed() -> Result<(), Error> {
    let cap = Limit::new(10, 10)?;
    let mut l = Limiter::new(cap, D::ZERO);
    l.register(A, cap, CancelToken::default())?;
    l.register(B, cap, CancelToken::default())?;
    drop(l.request(A, 9)?);
    let p = l.request(A, usize::MAX)?;
    assert_eq!(p.bytes(), 10);
    p.commit(2)?;
    let p = l.request(A, 10)?;
    assert_eq!(p.bytes(), 8);
    p.commit(0)?;
    assert_eq!(
        l.request(B, 3)?.commit(4),
        Err(Error::Overrun {
            granted: 3,
            reported: 4
        })
    );
    assert_eq!(take(&mut l, A, 9)?, 5);
    assert_eq!(take(&mut l, B, 1), delay(100_000_000));
    Ok(())
}

#[test]
fn oldest_eligible_waiter_wins_until_cancelled_or_withdrawn() -> Result<(), Error> {
    let cap = Limit::new(10, 2)?;
    let mut l = Limiter::new(cap, D::ZERO);
    let token = CancelToken::default();
    l.register(A, Limit::new(1, 1)?, CancelToken::default())?;
    l.register(B, cap, token.clone())?;
    l.register(C, cap, CancelToken::default())?;
    take(&mut l, A, 1)?;
    take(&mut l, C, 1)?;
    assert_eq!(take(&mut l, A, 1), delay(1_000_000_000));
    for _ in 0..3 {
        assert_eq!(take(&mut l, B, 1), delay(100_000_000));
    }
    l.advance(D::from_millis(100))?;
    assert_eq!(take(&mut l, C, 2), Err(Error::WouldBlock(Wait::Turn(B))));
    token.cancel();
    assert_eq!(take(&mut l, C, 2)?, 1);
    assert_eq!(take(&mut l, B, 1), Err(Error::Cancelled(B)));
    l.advance(D::from_secs(1))?;
    assert_eq!(take(&mut l, C, 1), Err(Error::WouldBlock(Wait::Turn(A))));
    l.withdraw(A)?;
    assert_eq!(take(&mut l, C, 1)?, 1);
    assert_eq!(take(&mut l, A, 1)?, 1);
    Ok(())
}

#[test]
fn fixed_poll_order_does_not_starve_contenders() -> Result<(), Error> {
    let cap = Limit::new(1, 1)?;
    let mut l = Limiter::new(cap, D::ZERO);
    for id in 0..11 {
        l.register(JobId(id), cap, CancelToken::default())?;
    }
    for second in 0..1100 {
        l.advance(D::from_secs(second))?;
        let mut served = Vec::new();
        for id in 0..11 {
            match take(&mut l, JobId(id), 2) {
                Ok(n) => served.push((id, n)),
                Err(Error::WouldBlock(_)) => (),
                Err(e) => return Err(e),
            }
        }
        assert_eq!(served, [(second % 11, 1)]);
    }
    Ok(())
}

#[test]
fn extreme_rates_stalls_and_requests_are_bounded() -> Result<(), Error> {
    let cap = Limit::new(u64::MAX, u64::MAX)?;
    let mut l = Limiter::new(cap, D::ZERO);
    l.register(A, cap, CancelToken::default())?;
    assert_eq!(take(&mut l, A, usize::MAX)?, 8192);
    l.advance(D::MAX)?;
    assert_eq!(take(&mut l, A, usize::MAX)?, 8192);
    Ok(())
}

#[test]
fn generated_schedules_match_millisecond_credit_ledger() -> Result<(), Error> {
    let mut seed = 16_122_043_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        u64::from(seed)
    };
    for _ in 0..64 {
        let rates = [next() % 4096 + 1, next() % 4096 + 1];
        let caps = [next() % 127 + 1, next() % 127 + 1];
        let mut credit = caps.map(|n| n * 1000);
        let mut l = Limiter::new(Limit::new(rates[0], caps[0])?, D::ZERO);
        l.register(A, Limit::new(rates[1], caps[1])?, CancelToken::default())?;
        let mut now = D::ZERO;
        for i in 0..512 {
            let elapsed = match i % 43 {
                0 => 60_000,
                1..=7 => 0,
                _ => next() % 7,
            };
            now += D::from_millis(elapsed);
            l.advance(now)?;
            for j in 0..2 {
                credit[j] = (credit[j] + rates[j] * elapsed).min(caps[j] * 1000);
            }
            let requested = next() % 256 + 1;
            let allowed = requested.min(credit[0].min(credit[1]) / 1000);
            if allowed == 0 {
                let waits = [0, 1]
                    .map(|j| (1000_u64.saturating_sub(credit[j]) * 1_000_000).div_ceil(rates[j]));
                assert_eq!(take(&mut l, A, 1), delay(waits[0].max(waits[1])));
            } else {
                let permit = l.request(A, usize::try_from(requested).unwrap_or_default())?;
                assert_eq!(permit.bytes() as u64, allowed);
                let used = next() % (allowed + 1);
                permit.commit(usize::try_from(used).unwrap_or_default())?;
                for balance in &mut credit {
                    *balance -= used * 1000;
                }
            }
        }
    }
    Ok(())
}

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn reads_are_bounded_and_eof_returns_credit() -> TestResult {
    let cap = Limit::new(4, 4)?;
    let mut l = Limiter::new(cap, D::ZERO);
    l.register(A, cap, CancelToken::default())?;
    let mut buf = [0; 10];
    let mut source = &b"abcdef"[..];
    let mut reader = l.wrap(A, &mut source);
    assert_eq!(reader.read(&mut [])?, 0);
    assert_eq!(reader.read(&mut buf)?, 4);
    assert_eq!(&buf[..4], b"abcd");
    let err = reader.read(&mut buf).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::WouldBlock);
    assert_eq!(wait_hint(&err), Some(Wait::After(D::from_millis(250))));
    assert_eq!(source, b"ef");
    l.advance(D::from_secs(1))?;
    let mut reader = l.wrap(A, &mut source);
    assert_eq!(reader.read(&mut buf)?, 2);
    assert_eq!(&buf[..2], b"ef");
    assert_eq!(reader.read(&mut buf)?, 0);
    assert_eq!(take(&mut l, A, 4)?, 2);
    Ok(())
}

#[derive(Default)]
struct Sink {
    sizes: Vec<usize>,
    flushes: usize,
    accepted: usize,
    failure: Option<ErrorKind>,
}

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.sizes.push(buf.len());
        match self.failure {
            Some(kind) => Err(kind.into()),
            None => Ok(self.accepted),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        Err(ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn single_attempts_preserve_inner_errors_and_refund_partial_writes() -> TestResult {
    let cap = Limit::new(1, 9000)?;
    let mut l = Limiter::new(cap, D::ZERO);
    l.register(A, cap, CancelToken::default())?;
    let mut sink = Sink::default();
    let buf = vec![1; 10000];
    for kind in [
        ErrorKind::WouldBlock,
        ErrorKind::Interrupted,
        ErrorKind::BrokenPipe,
    ] {
        sink.failure = Some(kind);
        let err = l.wrap(A, &mut sink).write(&buf).unwrap_err();
        assert_eq!(err.kind(), kind);
        assert_eq!(wait_hint(&err), None);
    }
    sink.failure = None;
    assert_eq!(l.wrap(A, &mut sink).write(&buf)?, 0);
    sink.accepted = 5000;
    assert_eq!(l.wrap(A, &mut sink).write(&buf)?, 5000);
    sink.accepted = 4000;
    let mut writer = l.wrap(A, &mut sink);
    assert_eq!(writer.write(&buf)?, 4000);
    assert_eq!(writer.write(&[])?, 0);
    assert_eq!(
        writer.write(&buf).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(writer.flush().unwrap_err().kind(), ErrorKind::BrokenPipe);
    assert_eq!(sink.sizes, [8192, 8192, 8192, 8192, 8192, 4000]);
    assert_eq!(sink.flushes, 1);
    Ok(())
}

#[test]
fn stalled_sink_yields_its_turn_and_cancelled_io_never_dispatches() -> TestResult {
    let cap = Limit::new(2, 2)?;
    let token = CancelToken::default();
    let mut l = Limiter::new(cap, D::ZERO);
    l.register(A, cap, token.clone())?;
    l.register(B, cap, CancelToken::default())?;
    take(&mut l, B, 2)?;
    let mut sink = Sink {
        failure: Some(ErrorKind::WouldBlock),
        ..Sink::default()
    };
    let mut out = Vec::new();
    let buf = b"xy";
    assert_eq!(
        l.wrap(A, &mut sink).write(buf).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    l.advance(D::from_secs(1))?;
    let err = l.wrap(B, &mut out).write(buf).unwrap_err();
    assert_eq!(wait_hint(&err), Some(Wait::Turn(A)));
    let stalled = l.wrap(A, &mut sink).write(buf).unwrap_err();
    assert_eq!(wait_hint(&stalled), None);
    assert_eq!(l.wrap(B, &mut out).write(buf)?, 2);
    assert_eq!(out, buf);
    token.cancel();
    let mut writer = l.wrap(A, &mut sink);
    for e in [writer.write(buf).unwrap_err(), writer.flush().unwrap_err()] {
        assert_eq!(e.downcast::<Error>()?, Error::Cancelled(A));
    }
    assert_eq!(sink.sizes, [2]);
    assert_eq!(sink.flushes, 0);
    Ok(())
}

#[test]
fn impossible_counts_are_typed_invalid_data() -> TestResult {
    let cap = Limit::new(2, 2)?;
    let mut l = Limiter::new(cap, D::ZERO);
    l.register(A, cap, CancelToken::default())?;
    let mut sink = Sink {
        accepted: 3,
        ..Sink::default()
    };
    let err = l.wrap(A, &mut sink).write(b"abcdef").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        err.downcast::<Error>()?,
        Error::Overrun {
            granted: 2,
            reported: 3
        }
    );
    assert_eq!(take(&mut l, A, 1), delay(500_000_000));
    Ok(())
}

#[test]
fn generated_competing_writes_obey_both_envelopes_over_every_interval() -> TestResult {
    let rates = [121, 17, 63, 104];
    let bursts = [19, 7, 17, 31];
    let limits = |i: usize| Limit::new(rates[i], bursts[i]);
    let mut l = Limiter::new(limits(0)?, D::ZERO);
    let mut outputs = [Vec::new(), Vec::new(), Vec::new()];
    for (i, id) in [A, B, C].into_iter().enumerate() {
        l.register(id, limits(i + 1)?, CancelToken::default())?;
    }
    let mut history = Vec::new();
    let mut sent = [0_u64; 4];
    let mut millis = 0;
    for tick in 0..600 {
        millis += if tick % 157 == 0 {
            2000
        } else {
            tick * 31 % 19
        };
        l.advance(D::from_millis(millis))?;
        history.push((millis, sent));
        for turn in 0..3 {
            let i = (usize::try_from(tick)? + turn) % 3;
            let buf = [u8::try_from(i)?; 64];
            let len = (i * 7 + usize::try_from(tick)?) % buf.len() + 1;
            match l.wrap([A, B, C][i], &mut outputs[i]).write(&buf[..len]) {
                Ok(n) => {
                    sent[0] += n as u64;
                    sent[i + 1] += n as u64;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => assert!(wait_hint(&e).is_some()),
                Err(e) => return Err(e.into()),
            }
        }
        for (then, before) in &history {
            for i in 0..4 {
                let budget = bursts[i] + (millis - then) * rates[i] / 1000;
                assert!(sent[i] - before[i] <= budget);
            }
        }
    }
    for (i, output) in outputs.iter().enumerate() {
        assert!(output.len() > 50);
        assert_eq!(output.len() as u64, sent[i + 1]);
        assert!(output.iter().all(|&b| usize::from(b) == i));
    }
    Ok(())
}
