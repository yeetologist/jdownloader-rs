use jd_download::writecancel::{CancelWriter, Cancelled, Failure, MAX_WRITE, Stage, State, copy};
use jd_form::cancel::CancelToken;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};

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

struct Source<'a> {
    data: &'a [u8],
    calls: usize,
    cancel: Option<CancelToken>,
    error: Option<ErrorKind>,
}

impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls += 1;
        if let Some(token) = self.cancel.take() {
            token.cancel();
        }
        if let Some(kind) = self.error.take() {
            return Err(kind.into());
        }
        self.data.read(buf)
    }
}

#[test]
fn read_cancellation_stops_before_retry_write_or_final_flush() {
    for (data, error, stage) in [
        (&b"data"[..], Some(ErrorKind::Interrupted), Stage::Read),
        (b"data", None, Stage::Write),
        (b"", None, Stage::Flush),
    ] {
        let token = CancelToken::default();
        let mut source = Source {
            data,
            calls: 0,
            error,
            cancel: Some(token.clone()),
        };
        let mut sink = Sink::default();
        let err = copy(&mut source, &mut sink, 4, token).unwrap_err();
        assert!(matches!(err.kind, Failure::Cancelled(s) if s == stage));
        assert_eq!(
            err.read,
            if error.is_some() {
                0
            } else {
                data.len() as u64
            }
        );
        assert_eq!(err.written, 0);
        assert_eq!(source.calls, 1);
        assert_eq!(sink.requests.len(), 0);
        assert_eq!(sink.flushes, 0);
    }
}

#[test]
fn cancellation_after_full_chunk_prevents_read_ahead() {
    let bytes = vec![1; 3 * MAX_WRITE];
    let mut source = bytes.as_slice();
    let token = CancelToken::default();
    let mut sink = Sink {
        cancel_write: Some(token.clone()),
        ..Sink::default()
    };
    let err = copy(&mut source, &mut sink, u64::MAX, token).unwrap_err();
    assert!(matches!(err.kind, Failure::Cancelled(Stage::Read)));
    assert_eq!(err.read, err.written);
    assert_eq!(err.written, MAX_WRITE as u64);
    assert_eq!(source.len(), 2 * MAX_WRITE);
    assert_eq!(sink.flushes, 0);
}

#[test]
fn generated_partial_write_cancellation_counts_are_recoverable()
-> Result<(), Box<dyn std::error::Error>> {
    let bytes: Vec<u8> = (0..=255).cycle().take(2 * MAX_WRITE + 1).collect();
    for fragment in (1..MAX_WRITE).step_by(113).chain([MAX_WRITE - 1]) {
        let mut source = io::Cursor::new(&bytes);
        let token = CancelToken::default();
        let mut sink = Sink {
            fragment: Some(fragment),
            cancel_write: Some(token.clone()),
            ..Sink::default()
        };
        let err = copy(&mut source, &mut sink, u64::MAX, token).unwrap_err();
        assert!(matches!(err.kind, Failure::Cancelled(Stage::Write)));
        assert_eq!(err.read, source.position());
        assert_eq!(err.read, MAX_WRITE as u64);
        assert_eq!(err.written, fragment as u64);
        assert_eq!(sink.bytes, bytes[..fragment]);
        assert_eq!(sink.flushes, 0);
        source.seek(SeekFrom::Start(err.written))?;
        let remaining = bytes.len() as u64 - err.written;
        assert_eq!(
            copy(&mut source, &mut sink, remaining, CancelToken::default())?,
            remaining
        );
        assert_eq!(sink.bytes, bytes);
        assert_eq!(sink.flushes, 1);
    }
    Ok(())
}

#[test]
fn generated_limit_probes_never_reach_sink() -> Result<(), Box<dyn std::error::Error>> {
    for size in [0, 1, MAX_WRITE - 1, MAX_WRITE, MAX_WRITE + 1, 2 * MAX_WRITE] {
        let bytes = vec![5; size];
        for limit in [0, size.saturating_sub(1), size, size + 1] {
            let mut source = Source {
                data: &bytes,
                calls: 0,
                cancel: None,
                error: Some(ErrorKind::Interrupted),
            };
            let mut sink = Sink {
                fragment: Some(71),
                ..Sink::default()
            };
            let result = copy(&mut source, &mut sink, limit as u64, CancelToken::default());
            if limit < size {
                let err = result.unwrap_err();
                assert!(matches!(err.kind, Failure::Limit));
                assert_eq!((err.read, err.written), (limit as u64 + 1, limit as u64));
                assert_eq!(source.data.len(), size - limit - 1);
                assert_eq!(sink.flushes, 0);
            } else {
                assert_eq!(result?, size as u64);
                assert_eq!(sink.flushes, 1);
            }
            assert_eq!(sink.bytes, bytes[..size.min(limit)]);
        }
    }
    Ok(())
}

#[test]
fn late_flush_failure_is_not_completion() {
    for (cancel, error) in [
        (false, Some(ErrorKind::BrokenPipe)),
        (true, None),
        (true, Some(ErrorKind::Interrupted)),
    ] {
        let token = CancelToken::default();
        let mut sink = Sink {
            cancel_flush: cancel.then(|| token.clone()),
            flush_error: error,
            ..Sink::default()
        };
        let err = copy(&mut b"abc".as_slice(), &mut sink, 3, token).unwrap_err();
        assert_eq!((err.read, err.written), (3, 3));
        if cancel {
            assert!(matches!(err.kind, Failure::Cancelled(Stage::Flush)));
        } else {
            assert!(
                matches!(err.kind, Failure::Io(Stage::Flush, ref e) if e.kind() == ErrorKind::BrokenPipe)
            );
            assert!(std::error::Error::source(&err).is_some());
        }
        assert_eq!(sink.flushes, 1);
    }
}

#[test]
fn real_io_errors_are_not_masked_by_concurrent_cancellation() {
    let token = CancelToken::default();
    let tail = Source {
        data: b"",
        calls: 0,
        cancel: Some(token.clone()),
        error: Some(ErrorKind::UnexpectedEof),
    };
    let mut sink = Sink::default();
    let err = copy(&mut b"abc".chain(tail), &mut sink, 3, token).unwrap_err();
    assert!(
        matches!(err.kind, Failure::Io(Stage::Read, e) if e.kind() == ErrorKind::UnexpectedEof)
    );
    assert_eq!((err.read, err.written), (3, 3));
    assert_eq!(sink.flushes, 0);
    let token = CancelToken::default();
    sink.write_error = Some(ErrorKind::StorageFull);
    sink.cancel_write = Some(token.clone());
    let err = copy(&mut b"def".as_slice(), &mut sink, 3, token).unwrap_err();
    assert!(matches!(err.kind, Failure::Io(Stage::Write, e) if e.kind() == ErrorKind::StorageFull));
    assert_eq!((err.read, err.written), (3, 0));
    assert_eq!(sink.flushes, 0);
}

#[test]
fn rejects_no_progress_and_impossible_counts() {
    struct Invalid;
    impl Write for Invalid {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            Ok(buf.len() + 1)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut sink = Sink {
        fragment: Some(0),
        ..Sink::default()
    };
    let err = copy(&mut b"abc".as_slice(), &mut sink, 3, CancelToken::default()).unwrap_err();
    assert!(matches!(err.kind, Failure::Io(Stage::Write, e) if e.kind() == ErrorKind::WriteZero));
    assert_eq!(sink.requests, [3]);
    assert_eq!(sink.flushes, 0);
    let err = copy(
        &mut b"abc".as_slice(),
        &mut Invalid,
        3,
        CancelToken::default(),
    )
    .unwrap_err();
    assert!(matches!(err.kind, Failure::Io(Stage::Write, e) if e.kind() == ErrorKind::InvalidData));
    assert_eq!((err.read, err.written), (3, 0));
}

#[test]
fn success_flushes_buffered_file_before_return() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("partial");
    let mut output = io::BufWriter::new(std::fs::File::create(&path)?);
    let token = CancelToken::default();
    let mut input = b"payload".as_slice();
    token.cancel();
    let err = copy(&mut input, &mut output, 7, token).unwrap_err();
    assert!(matches!(err.kind, Failure::Cancelled(Stage::Read)));
    assert_eq!((err.read, err.written), (0, 0));
    assert_eq!(copy(&mut input, &mut output, 7, CancelToken::default())?, 7);
    assert_eq!(std::fs::read(path)?, b"payload");
    Ok(())
}

#[test]
fn interruption_after_partial_output_stops_at_the_exact_prefix() {
    struct InterruptedAfterPrefix {
        token: CancelToken,
        calls: usize,
        output: Vec<u8>,
    }

    impl Write for InterruptedAfterPrefix {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.calls += 1;
            match self.calls {
                1 => self.output.write(&buf[..buf.len().min(3)]),
                2 => {
                    self.token.cancel();
                    Err(ErrorKind::Interrupted.into())
                }
                _ => Err(ErrorKind::BrokenPipe.into()),
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            self.calls += 1;
            Ok(())
        }
    }

    let token = CancelToken::default();
    let mut sink = InterruptedAfterPrefix {
        token: token.clone(),
        calls: 0,
        output: Vec::new(),
    };
    let err = copy(&mut b"abcdef".as_slice(), &mut sink, 6, token).unwrap_err();
    assert!(matches!(err.kind, Failure::Cancelled(Stage::Write)));
    assert_eq!((err.read, err.written), (6, 3));
    assert_eq!(sink.calls, 2);
    assert_eq!(sink.output, b"abc");
}
