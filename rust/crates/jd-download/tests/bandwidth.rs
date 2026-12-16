use jd_download::bandwidth::{Error, Limit, Limiter, Wait};
use jd_download::checkpoint::JobId;
use jd_form::cancel::CancelToken;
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
