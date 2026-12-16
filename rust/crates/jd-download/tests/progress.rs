use jd_download::progress::{Error, Progress, State};
use jd_form::transfer;
use std::io::{self, Write};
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

#[derive(Default)]
struct FlakySink {
    calls: usize,
    data: Vec<u8>,
}

impl Write for FlakySink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        match self.calls {
            1 => Err(io::ErrorKind::Interrupted.into()),
            4 => Err(io::ErrorKind::StorageFull.into()),
            _ => {
                let n = buf.len().min(3);
                self.data.extend_from_slice(&buf[..n]);
                Ok(n)
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn transfer_counts_partial_writes_and_restarts_at_accepted_position()
-> Result<(), Box<dyn std::error::Error>> {
    let payload = b"abcdefghijk";
    let mut sink = FlakySink::default();
    let mut p = Progress::new(7, Some(18), s(10))?;
    let mut ticks = [11, 12, 13, 14].into_iter();
    {
        let mut writer = p.writer(&mut sink, || s(ticks.next().unwrap_or_default()));
        let error = transfer::copy(&mut payload.as_slice(), &mut writer, 30).unwrap_err();
        assert_eq!((error.read, error.written), (11, 6));
        assert!(
            matches!(error.kind, transfer::ErrorKind::Write(e) if e.kind()==io::ErrorKind::StorageFull)
        );
        assert_eq!(writer.snapshot().written, error.written);
        assert_eq!(writer.snapshot().active, s(4));
    }
    p.fail(s(15))?;
    assert_eq!(p.snapshot().eta, None);
    assert_eq!(sink.data, b"abcdef");
    let mut retry = Progress::new(p.snapshot().position, p.snapshot().total, s(20))?;
    {
        let mut writer = retry.writer(&mut sink, || s(21));
        assert_eq!(transfer::copy(&mut &payload[6..], &mut writer, 30)?, 5);
        assert_eq!(
            writer.flush().unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        assert_eq!(writer.snapshot().written, 5);
    }
    retry.fail(s(22))?;
    assert_eq!(retry.snapshot().state, State::Failed);
    assert_eq!(sink.data, payload);
    Ok(())
}

fn policy_error(e: &io::Error) -> Option<Error> {
    e.get_ref()?.downcast_ref::<Error>().copied()
}

#[test]
fn writer_rejects_time_and_state_errors_before_touching_sink()
-> Result<(), Box<dyn std::error::Error>> {
    let mut p = Progress::new(0, Some(3), s(5))?;
    let mut sink = Vec::new();
    for state in [State::Running, State::Paused, State::Finished] {
        let mut writer = p.writer(
            &mut sink,
            || if state == State::Running { s(4) } else { s(7) },
        );
        let err = writer.write(b"test").unwrap_err();
        let expected = if state == State::Running {
            Error::ClockRegression
        } else {
            Error::InvalidState(state)
        };
        assert_eq!(policy_error(&err), Some(expected));
        if state == State::Running {
            p.pause(s(5))?;
        }
        if state == State::Paused {
            p.resume(s(6))?;
            let mut writer = p.writer(&mut sink, || s(7));
            assert_eq!(writer.write(b"abcdef")?, 3);
            assert_eq!(writer.write(&[])?, 0);
            assert_eq!(
                policy_error(&writer.write(b"x").unwrap_err()),
                Some(Error::ExceedsTotal)
            );
            p.finish(s(7))?;
        }
    }
    assert_eq!(sink, b"abc");
    Ok(())
}

#[test]
fn generated_tail_capacities_never_wrap_or_overwrite() -> Result<(), Box<dyn std::error::Error>> {
    for room in [0, 1, 2, 63, 64, 65, 8191, 8192, 8193] {
        for total in [None, Some(u64::MAX)] {
            let mut p = Progress::new(u64::MAX - room, total, s(0))?;
            let mut target = Vec::new();
            let mut writer = p.writer(&mut target, || s(1));
            let payload = vec![1; usize::try_from(room)? + 1];
            let err = writer.write_all(&payload).unwrap_err();
            let expected = if total.is_some() {
                Error::ExceedsTotal
            } else {
                Error::Overflow
            };
            assert_eq!(policy_error(&err), Some(expected));
            assert_eq!(writer.snapshot().position, u64::MAX);
            assert_eq!(writer.snapshot().written, room);
            assert_eq!(target.len(), usize::try_from(room)?);
        }
    }
    Ok(())
}

struct FixedCount(usize);
impl Write for FixedCount {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Ok(self.0)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn stalled_and_invalid_writers_do_not_invent_bytes() -> Result<(), Error> {
    for (count, kind) in [
        (0, io::ErrorKind::WriteZero),
        (3, io::ErrorKind::InvalidData),
    ] {
        let mut p = Progress::new(0, Some(2), s(0))?;
        let mut writer = p.writer(FixedCount(count), || s(1));
        let err = writer.write_all(b"xyz").unwrap_err();
        assert_eq!(err.kind(), kind);
        assert_eq!(writer.snapshot().position, 0);
        assert_eq!(writer.snapshot().bytes_per_second, Some(0));
    }
    Ok(())
}

#[test]
fn transfer_limit_is_not_successful_completion() -> Result<(), Box<dyn std::error::Error>> {
    let mut p = Progress::new(0, None, s(0))?;
    let mut file = tempfile::tempfile()?;
    let mut writer = p.writer(&mut file, || s(1));
    let err = transfer::copy(&mut &b"abcdef"[..], &mut writer, 3).unwrap_err();
    assert!(matches!(err.kind, transfer::ErrorKind::Limit));
    assert_eq!(writer.snapshot().written, 3);
    assert_eq!(writer.snapshot().state, State::Running);
    assert_eq!(file.metadata()?.len(), 3);
    p.fail(s(2))?;
    Ok(())
}

#[test]
fn successful_transfer_needs_explicit_finish_after_flush() -> Result<(), Box<dyn std::error::Error>>
{
    let payload = vec![42; 8193];
    let mut p = Progress::new(100, Some(8293), s(0))?;
    let mut times = [s(1), s(2), s(4)].into_iter();
    let mut writer = p.writer(Vec::new(), || times.next().unwrap_or_default());
    assert_eq!(
        transfer::copy(&mut payload.as_slice(), &mut writer, 8193)?,
        8193
    );
    assert_eq!(writer.snapshot().state, State::Running);
    writer.flush()?;
    assert_eq!(writer.snapshot().active, s(4));
    assert_eq!(writer.into_inner(), payload);
    p.finish(s(5))?;
    assert_eq!(p.snapshot().bytes_per_second, Some(1638));
    Ok(())
}
