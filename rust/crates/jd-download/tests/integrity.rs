use jd_download::integrity::{Digest, Error, HashWriter, ParseDigestError};
use jd_form::transfer;
use std::io::{self, Read, Write};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

const EMPTY: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const MILLION_A: &str = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";

#[test]
fn canonical_hex_only() -> Result {
    for text in [EMPTY, ABC, MILLION_A, &"00".repeat(32), &"ff".repeat(32)] {
        let parsed: Digest = text.parse()?;
        assert_eq!(parsed.to_string(), text);
        assert_eq!(Digest::from(*parsed.as_bytes()), parsed);
    }
    for len in [0, 1, 32, 63, 65, 128] {
        assert_eq!(
            "0".repeat(len).parse::<Digest>(),
            Err(ParseDigestError::Length(len))
        );
    }
    for i in 0..64 {
        for bad in ["A", "g", "+", " ", "\n", "\0", "é"] {
            if i + bad.len() > 64 {
                continue;
            }
            let mut text = String::from(ABC);
            text.replace_range(i..i + bad.len(), bad);
            assert_eq!(text.parse::<Digest>(), Err(ParseDigestError::InvalidHex(i)));
        }
    }
    Ok(())
}

#[test]
fn known_vectors_through_transfer() -> Result {
    HashWriter::new(io::sink()).finish(0, EMPTY.parse()?)?;
    let mut writer = HashWriter::new(Vec::new());
    writer.write_all(b"a")?;
    writer.write_all(b"bc")?;
    assert_eq!(writer.finish(3, ABC.parse()?)?, b"abc");
    let mut writer = HashWriter::new(io::sink());
    transfer::copy(
        &mut io::repeat(b'a').take(1_000_000),
        &mut writer,
        1_000_000,
    )?;
    assert_eq!(writer.bytes_hashed(), 1_000_000);
    writer.finish(1_000_000, MILLION_A.parse()?)?;
    Ok(())
}

#[test]
fn length_errors_precede_digest_errors() -> Result {
    for expected in [2, 3, 4] {
        let mut writer = HashWriter::new(io::sink());
        writer.write_all(b"abc")?;
        let result = writer.finish(expected, EMPTY.parse()?);
        match expected {
            2 => assert!(matches!(
                result,
                Err(Error::Excess {
                    expected: 2,
                    observed: 3
                })
            )),
            3 => assert!(
                matches!(result, Err(Error::Mismatch { expected, actual }) if expected.to_string()==EMPTY && actual.to_string()==ABC)
            ),
            _ => assert!(matches!(
                result,
                Err(Error::Truncated {
                    expected: 4,
                    actual: 3
                })
            )),
        }
    }
    Ok(())
}

#[derive(Default)]
struct Scripted {
    output: Vec<u8>,
    calls: usize,
    flushes: usize,
    fail_flush: bool,
}

impl Write for Scripted {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.calls += 1;
        match self.calls {
            1 => Err(io::ErrorKind::Interrupted.into()),
            3 => Err(io::ErrorKind::BrokenPipe.into()),
            4 => Ok(0),
            _ => self.output.write(&buf[..buf.len().min(1)]),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes += 1;
        if self.flushes == 1 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.fail_flush {
            return Err(io::ErrorKind::StorageFull.into());
        }
        Ok(())
    }
}

#[test]
fn retry_only_unaccepted_suffix() -> Result {
    let mut writer = HashWriter::new(Scripted::default());
    let failure = transfer::copy(&mut &b"abc"[..], &mut writer, 3)
        .err()
        .ok_or("missing failure")?;
    assert_eq!((failure.read, failure.written), (3, 1));
    assert_eq!(writer.bytes_hashed(), 1);
    assert!(matches!(writer.write_all(b"bc"),Err(e) if e.kind()==io::ErrorKind::WriteZero));
    assert_eq!(writer.bytes_hashed(), 1);
    writer.write_all(b"bc")?;
    let sink = writer.finish(3, ABC.parse()?)?;
    assert_eq!(sink.output, b"abc");
    assert_eq!(sink.flushes, 2);
    Ok(())
}

#[test]
fn flush_failure_prevents_success() -> Result {
    let mut sink = Scripted {
        fail_flush: true,
        ..Scripted::default()
    };
    let result = HashWriter::new(&mut sink).finish(0, EMPTY.parse()?);
    assert!(matches!(result, Err(Error::Flush(e)) if e.kind()==io::ErrorKind::StorageFull));
    assert_eq!(sink.flushes, 2);
    Ok(())
}

struct Overreport;

impl Write for Overreport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len() + 1)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn broken_writer_cannot_finish_even_at_previous_size() -> Result {
    let mut writer = HashWriter::new(Overreport);
    assert!(matches!(writer.write(b"abc"),Err(e) if e.kind()==io::ErrorKind::InvalidData));
    assert_eq!(writer.bytes_hashed(), 0);
    assert!(writer.write(b"x").is_err());
    assert!(matches!(
        writer.finish(0, EMPTY.parse()?),
        Err(Error::InvalidWrite)
    ));
    Ok(())
}
