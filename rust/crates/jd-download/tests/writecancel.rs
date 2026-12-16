use jd_download::writecancel::{CancelWriter, Cancelled, MAX_WRITE, Stage, State};
use jd_form::cancel::CancelToken;
use std::io::{self, ErrorKind, Write};

#[derive(Default)]
struct Sink {
    bytes: Vec<u8>,
    requests: Vec<usize>,
    flushes: usize,
    fragment: Option<usize>,
    write_error: Option<ErrorKind>,
    flush_error: Option<ErrorKind>,
    cancel_write: Option<CancelToken>,
    cancel_flush: Option<CancelToken>,
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.requests.push(bytes.len());
        if let Some(token) = self.cancel_write.take() {
            token.cancel();
        }
        if let Some(error) = self.write_error.take() {
            return Err(error.into());
        }
        let n = self
            .fragment
            .map_or(bytes.len(), |max| max.min(bytes.len()));
        self.bytes.write(&bytes[..n])
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        if let Some(token) = self.cancel_flush.take() {
            token.cancel();
        }
        self.flush_error.take().map_or(Ok(()), |e| Err(e.into()))
    }
}

fn assert_cancelled(error: &io::Error, stage: Stage) {
    assert_ne!(error.kind(), ErrorKind::Interrupted);
    assert_eq!(
        error.get_ref().and_then(|e| e.downcast_ref()),
        Some(&Cancelled(stage))
    );
}

#[test]
fn bounds_individual_attempts_and_tracks_flush_state() -> io::Result<()> {
    for size in [
        0,
        1,
        MAX_WRITE - 1,
        MAX_WRITE,
        MAX_WRITE + 1,
        MAX_WRITE * 5 + 3,
    ] {
        let bytes = vec![0xab; size];
        let mut writer = CancelWriter::new(Sink::default(), CancelToken::default());
        assert_eq!(writer.state(), State::Ready);
        writer.write_all(&bytes)?;
        assert_eq!(
            writer.state(),
            if size == 0 {
                State::Ready
            } else {
                State::Dirty
            }
        );
        assert_eq!(writer.written(), size as u64);
        writer.flush()?;
        assert_eq!(writer.state(), State::Flushed);
        assert_eq!(writer.write(&[])?, 0);
        assert_eq!(writer.state(), State::Flushed);
        writer.write_all(b"!")?;
        assert_eq!(writer.state(), State::Dirty);
        let sink = writer.into_inner();
        assert_eq!(sink.flushes, 1);
        assert_eq!(sink.requests.len(), size.div_ceil(MAX_WRITE) + 1);
        assert!(sink.requests.iter().all(|n| *n <= MAX_WRITE));
        assert_eq!(&sink.bytes[..size], bytes);
        assert_eq!(sink.bytes[size], b'!');
    }
    Ok(())
}

#[test]
fn retries_interrupts_and_recovers_from_transient_errors() -> io::Result<()> {
    let sink = Sink {
        fragment: Some(2),
        write_error: Some(ErrorKind::Interrupted),
        flush_error: Some(ErrorKind::Interrupted),
        ..Sink::default()
    };
    let mut writer = CancelWriter::new(sink, CancelToken::default());
    writer.write_all(b"abcde")?;
    writer.flush()?;
    assert_eq!(writer.written(), 5);
    let mut sink = writer.into_inner();
    assert_eq!(sink.requests, [5, 5, 3, 1]);
    assert_eq!(sink.flushes, 2);
    sink.write_error = Some(ErrorKind::WouldBlock);
    sink.flush_error = Some(ErrorKind::TimedOut);
    let mut writer = CancelWriter::new(sink, CancelToken::default());
    assert_eq!(
        writer.write(b"fg").unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    assert_eq!(writer.state(), State::Failed(ErrorKind::WouldBlock));
    assert_eq!(writer.written(), 0);
    writer.write_all(b"fg")?;
    assert_eq!(writer.state(), State::Dirty);
    assert_eq!(writer.flush().unwrap_err().kind(), ErrorKind::TimedOut);
    assert_eq!(writer.state(), State::Failed(ErrorKind::TimedOut));
    writer.flush()?;
    assert_eq!(writer.state(), State::Flushed);
    assert_eq!(writer.written(), 2);
    assert_eq!(writer.into_inner().bytes, b"abcdefg");
    Ok(())
}

#[test]
fn cancelled_before_entry_never_touches_sink() {
    let token = CancelToken::default();
    let mut writer = CancelWriter::new(Sink::default(), token.clone());
    token.cancel();
    assert_eq!(writer.state(), State::Cancelled);
    assert_cancelled(&writer.write(b"").unwrap_err(), Stage::Write);
    assert_cancelled(&writer.write_all(b"abc").unwrap_err(), Stage::Write);
    assert_cancelled(&writer.flush().unwrap_err(), Stage::Flush);
    let sink = writer.into_inner();
    assert_eq!(sink.requests, [] as [usize; 0]);
    assert_eq!(sink.flushes, 0);
}

#[test]
fn cancellation_inside_write_preserves_accepted_prefix_and_stops_retries() {
    for interrupt in [false, true] {
        let token = CancelToken::default();
        let sink = Sink {
            fragment: Some(2),
            cancel_write: Some(token.clone()),
            write_error: interrupt.then_some(ErrorKind::Interrupted),
            ..Sink::default()
        };
        let mut writer = CancelWriter::new(sink, token);
        assert_cancelled(&writer.write_all(b"abcd").unwrap_err(), Stage::Write);
        assert_cancelled(&writer.flush().unwrap_err(), Stage::Flush);
        assert_eq!(writer.state(), State::Cancelled);
        let accepted = if interrupt { 0 } else { 2 };
        assert_eq!(writer.written(), accepted as u64);
        let sink = writer.into_inner();
        assert_eq!(sink.requests, [4]);
        assert_eq!(sink.bytes, &b"ab"[..accepted]);
        assert_eq!(sink.flushes, 0);
    }
}

#[test]
fn cancellation_during_flush_prevents_completion_even_on_success() {
    for interrupt in [false, true] {
        let token = CancelToken::default();
        let sink = Sink {
            cancel_flush: Some(token.clone()),
            flush_error: interrupt.then_some(ErrorKind::Interrupted),
            ..Sink::default()
        };
        let mut writer = CancelWriter::new(sink, token);
        assert_cancelled(&writer.flush().unwrap_err(), Stage::Flush);
        assert_eq!(writer.state(), State::Cancelled);
        assert_eq!(writer.into_inner().flushes, 1);
    }
}
