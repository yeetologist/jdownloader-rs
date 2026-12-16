use jd_download::progress::{Error, Progress, State};
use std::time::Duration as D;

const fn s(seconds: u64) -> D {
    D::from_secs(seconds)
}

#[test]
fn resumed_bytes_do_not_affect_speed_or_active_time() -> Result<(), Error> {
    let mut p = Progress::new(800, Some(1000), s(40))?;
    let start = p.snapshot();
    assert_eq!(start.offset, 800);
    assert_eq!(start.written, 0);
    assert_eq!(start.bytes_per_second, None);
    assert_eq!(start.eta, None);
    p.record(60, s(42))?;
    p.pause(s(43))?;
    let paused = p.snapshot();
    assert_eq!(paused.state, State::Paused);
    assert_eq!(paused.bytes_per_second, Some(20));
    assert_eq!(paused.eta, None);
    assert_eq!(p.sample(s(999))?, paused);
    assert_eq!(p.resume(s(998)), Err(Error::ClockRegression));
    p.resume(s(1000))?;
    let running = p.sample(s(1001))?;
    assert_eq!(running.active, s(4));
    assert_eq!(running.position, 860);
    assert_eq!(running.remaining, Some(140));
    assert_eq!(running.bytes_per_second, Some(15));
    assert_eq!(running.eta, Some(D::new(9, 333_333_334)));
    p.record(140, s(1002))?;
    p.finish(s(1003))?;
    let end = p.snapshot();
    assert_eq!(end.state, State::Finished);
    assert_eq!(end.active, s(6));
    assert_eq!(end.written, 200);
    assert_eq!(end.eta, Some(D::ZERO));
    Ok(())
}

#[test]
fn rolling_window_expires_bursts_and_recovers_after_stalls() -> Result<(), Error> {
    let mut p = Progress::new(0, Some(300), D::ZERO)?;
    p.record(100, D::ZERO)?;
    assert_eq!(p.snapshot().bytes_per_second, None);
    p.record(50, s(1))?;
    assert_eq!(p.sample(s(5))?.bytes_per_second, Some(30));
    assert_eq!(p.sample(s(10))?.bytes_per_second, Some(5));
    let stalled = p.sample(s(11))?;
    assert_eq!(stalled.bytes_per_second, Some(0));
    assert_eq!(stalled.eta, None);
    p.record(99, s(100))?;
    assert_eq!(p.snapshot().bytes_per_second, Some(10));
    assert_eq!(p.snapshot().eta, Some(D::from_millis(5100)));
    Ok(())
}

#[test]
fn invalid_operations_are_atomic_and_terminal_states_are_final() -> Result<(), Error> {
    assert!(matches!(
        Progress::new(2, Some(1), s(0)),
        Err(Error::ExceedsTotal)
    ));
    for failed in [true, false] {
        let mut p = Progress::new(1, Some(3), s(2))?;
        let start = p.snapshot();
        assert_eq!(p.record(2, s(1)), Err(Error::ClockRegression));
        assert_eq!(p.record(3, s(40)), Err(Error::ExceedsTotal));
        assert_eq!(p.finish(s(40)), Err(Error::Incomplete));
        assert_eq!(p.resume(s(40)), Err(Error::InvalidState(State::Running)));
        assert_eq!(p.snapshot(), start);
        p.pause(s(3))?;
        let paused = Err(Error::InvalidState(State::Paused));
        assert_eq!(p.pause(s(4)), paused);
        assert_eq!(p.record(1, s(4)), paused);
        assert_eq!(p.finish(s(4)), paused);
        if failed {
            p.fail(s(5))?;
        } else {
            p.resume(s(4))?;
            p.record(2, s(5))?;
            p.finish(s(5))?;
        }
        let end = p.snapshot();
        assert_eq!(
            end.state,
            if failed {
                State::Failed
            } else {
                State::Finished
            }
        );
        let invalid = Err(Error::InvalidState(end.state));
        assert_eq!(p.fail(s(6)), invalid);
        assert_eq!(p.finish(s(6)), invalid);
        assert_eq!(p.resume(s(6)), invalid);
        assert_eq!(p.pause(s(6)), invalid);
        assert_eq!(p.record(0, s(6)), invalid);
        assert_eq!(p.sample(s(6)), Err(Error::InvalidState(end.state)));
        assert_eq!(p.snapshot(), end);
    }
    Ok(())
}

#[test]
fn extreme_lengths_and_times_preserve_exact_counts() -> Result<(), Error> {
    let mut p = Progress::new(0, None, s(0))?;
    p.record(u64::MAX, D::from_nanos(1))?;
    assert_eq!(
        p.snapshot().bytes_per_second,
        Some(u128::from(u64::MAX) * 1_000_000_000)
    );
    assert_eq!(p.record(1, s(1)), Err(Error::Overflow));
    assert_eq!(p.snapshot().remaining, None);
    p.finish(D::MAX)?;
    assert_eq!(p.snapshot().active, D::MAX);
    assert_eq!(p.snapshot().total, None);
    let mut slow = Progress::new(0, Some(u64::MAX), s(0))?;
    slow.record(1, s(2))?;
    assert_eq!(slow.snapshot().eta, None);
    slow.record(1, s(2))?;
    assert_eq!(slow.snapshot().eta, Some(s(u64::MAX - 2)));
    let mut empty = Progress::new(0, Some(0), D::MAX)?;
    empty.finish(D::MAX)?;
    assert_eq!(empty.snapshot().eta, Some(s(0)));
    Ok(())
}

#[test]
fn generated_dense_stream_matches_independent_window_scan() -> Result<(), Error> {
    let mut p = Progress::new(5, None, s(0))?;
    let mut trace = Vec::new();
    for i in 0..20_000_u64 {
        let ms = i * 7 / 3;
        let n = (i * 7919) % 4097;
        p.record(n, D::from_millis(ms))?;
        trace.push((ms, n));
        if i % 101 == 0 && ms > 0 {
            let lower = (ms / 100 * 100).saturating_sub(9900);
            let bytes: u64 = trace
                .iter()
                .filter(|(t, _)| *t >= lower)
                .map(|(_, v)| v)
                .sum();
            let snap = p.snapshot();
            assert_eq!(
                snap.bytes_per_second,
                Some(u128::from(bytes * 1000 / (ms - lower)))
            );
            assert_eq!(snap.eta, None);
            assert_eq!(snap.position, 5 + trace.iter().map(|(_, v)| v).sum::<u64>());
        }
    }
    Ok(())
}
