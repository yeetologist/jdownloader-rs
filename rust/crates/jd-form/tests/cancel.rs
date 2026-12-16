use jd_form::{
    cancel::{CancelToken, Cancellable},
    limits::Limits,
    redirect::Method,
    streaming::replay,
};
use std::io::{self, BufRead, ErrorKind, Read};

struct Short<'a> {
    bytes: &'a [u8],
    interrupt: bool,
    cancel: Option<CancelToken>,
}

impl Read for Short<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.fill_buf()?.read(buf)?;
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for Short<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.interrupt {
            self.interrupt = false;
            if let Some(token) = self.cancel.take() {
                token.cancel();
            }
            return Err(ErrorKind::Interrupted.into());
        }
        Ok(&self.bytes[..self.bytes.len().min(2)])
    }

    fn consume(&mut self, amt: usize) {
        self.bytes = &self.bytes[amt..];
        self.interrupt = true;
    }
}

#[test]
fn retries_interruptions_and_preserves_unconsumed_bytes() -> io::Result<()> {
    let inner = Short {
        bytes: b"abcdef",
        interrupt: true,
        cancel: None,
    };
    let mut reader = Cancellable::new(inner, CancelToken::default());
    let mut buf = [0; 4];
    assert_eq!(reader.read(&mut buf)?, 2);
    assert_eq!(&buf[..2], b"ab");
    assert_eq!(reader.fill_buf()?, b"cd");
    reader.consume(1);
    assert_eq!(reader.fill_buf()?[0], b'd');
    assert_eq!(reader.into_inner().bytes, b"def");
    Ok(())
}

#[test]
fn cancellation_stops_both_retry_loops() {
    for buffered in [false, true] {
        let token = CancelToken::default();
        let inner = Short {
            bytes: b"abc",
            interrupt: true,
            cancel: Some(token.clone()),
        };
        let mut reader = Cancellable::new(inner, token);
        let err = if buffered {
            reader.fill_buf().unwrap_err()
        } else {
            reader.read(&mut [0; 1]).unwrap_err()
        };
        assert_ne!(err.kind(), ErrorKind::Interrupted);
        assert_eq!(reader.into_inner().bytes, b"abc");
    }
}

#[test]
fn shared_cancellation_still_allows_consume() -> io::Result<()> {
    let token = CancelToken::default();
    assert!(!token.is_cancelled());
    let mut reader = Cancellable::new(&b"abc"[..], token.clone());
    assert_eq!(reader.fill_buf()?, b"abc");
    std::thread::scope(|scope| {
        scope.spawn(|| token.cancel());
    });
    assert!(token.is_cancelled());
    token.cancel();
    reader.consume(1);
    assert_ne!(
        reader.fill_buf().unwrap_err().kind(),
        ErrorKind::Interrupted
    );
    assert_ne!(
        reader.read(&mut [0; 1]).unwrap_err().kind(),
        ErrorKind::Interrupted
    );
    assert_eq!(reader.into_inner(), b"bc");
    Ok(())
}

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}

#[test]
fn uncancelled_java_streams() -> Result<(), Box<dyn std::error::Error>> {
    let limits = Limits {
        head: 1024,
        encoded: 4096,
        decoded: 4096,
        ratio: 100,
    };
    for line in include_str!("../../../fixtures/streaming.jsonl").lines() {
        let row: serde_json::Value = serde_json::from_str(line)?;
        let wire = bytes(row["wire"].as_str().unwrap())?;
        let inner = Short {
            bytes: &wire,
            interrupt: true,
            cancel: None,
        };
        let mut reader = Cancellable::new(inner, CancelToken::default());
        let response = replay(&mut reader, Method::Get, limits)?;
        assert_eq!(response.body, bytes(row["body"].as_str().unwrap())?);
    }
    Ok(())
}
