use jd_download::integrity::{Digest, Error, HashWriter, ParseDigestError, verify};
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

#[test]
fn verification_requires_eof_and_limits_probe() -> Result {
    let mut extra = &b"abc!next"[..];
    assert!(matches!(
        verify(&mut extra, 3, ABC.parse()?),
        Err(Error::Excess {
            expected: 3,
            observed: 4
        })
    ));
    assert_eq!(extra, b"next");
    let mut infinite = io::repeat(0);
    assert!(matches!(
        verify(&mut infinite, 0, EMPTY.parse()?),
        Err(Error::Excess {
            expected: 0,
            observed: 1
        })
    ));
    assert!(matches!(
        verify(&mut &b"ab"[..], 3, ABC.parse()?),
        Err(Error::Truncated {
            expected: 3,
            actual: 2
        })
    ));
    assert!(matches!(
        verify(&mut &b"abd"[..], 3, ABC.parse()?),
        Err(Error::Mismatch { .. })
    ));
    verify(&mut io::empty(), 0, EMPTY.parse()?)?;
    verify(&mut &b"abc"[..], 3, ABC.parse()?)?;
    Ok(())
}

struct Fault;

impl Read for Fault {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
}

#[test]
fn read_failure_is_not_eof_even_on_final_probe() -> Result {
    let mut source = b"abc".chain(Fault);
    assert!(
        matches!(verify(&mut source,3,ABC.parse()?), Err(Error::Read {hashed:3,source}) if source.kind()==io::ErrorKind::PermissionDenied)
    );
    let mut output = Vec::new();
    let mut broken = b"ab".chain(Fault);
    assert!(matches!(
        HashWriter::with_prefix(&mut output, &mut broken, 3),
        Err(Error::Read { hashed: 2, .. })
    ));
    assert!(matches!(
        HashWriter::with_prefix(&mut output, &mut &b"ab"[..], 3),
        Err(Error::Truncated {
            expected: 3,
            actual: 2
        })
    ));
    assert_eq!(output, b"");
    HashWriter::with_prefix(io::sink(), &mut b"abc".chain(Fault), 3)?.finish(3, ABC.parse()?)?;
    Ok(())
}

#[test]
fn refuse_unrepresentable_bit_lengths_before_reading() -> Result {
    for length in [u64::MAX / 8 + 1, u64::MAX] {
        assert!(
            matches!(verify(&mut Fault,length,EMPTY.parse()?),Err(Error::TooLong(n)) if n==length)
        );
        assert!(
            matches!(HashWriter::with_prefix(io::sink(),&mut Fault,length),Err(Error::TooLong(n)) if n==length)
        );
        assert!(
            matches!(HashWriter::new(io::sink()).finish(length,EMPTY.parse()?),Err(Error::TooLong(n)) if n==length)
        );
    }
    assert!(matches!(
        verify(&mut io::empty(), u64::MAX / 8, EMPTY.parse()?),
        Err(Error::Truncated { actual: 0, .. })
    ));
    Ok(())
}

struct Fragmented<R> {
    reader: R,
    size: usize,
    interrupt: bool,
}

impl<R: Read> Read for Fragmented<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.interrupt = !self.interrupt;
        if self.interrupt {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let end = self.size.min(buf.len());
        self.reader.read(&mut buf[..end])
    }
}

#[test]
fn generated_resume_boundaries_do_not_duplicate_or_consume_suffix() -> Result {
    use sha2::{Digest as _, Sha256};
    for size in [
        0usize, 1, 55, 56, 63, 64, 65, 127, 128, 8191, 8192, 8193, 16385,
    ] {
        let data: Vec<_> = (0..size)
            .map(|i| (i * 31 + i / 256).to_le_bytes()[0])
            .collect();
        let digest = Digest::from(<[u8; 32]>::from(Sha256::digest(&data)));
        for offset in [0, 1, 55, 56, 63, 64, 65, 8191, 8192, 8193, size]
            .into_iter()
            .filter(|&n| n <= size)
        {
            let mut reader = Fragmented {
                reader: data.as_slice(),
                size: offset % 113 + 1,
                interrupt: false,
            };
            let mut writer = HashWriter::with_prefix(Vec::new(), &mut reader, offset as u64)?;
            assert_eq!(writer.bytes_hashed(), offset as u64);
            assert_eq!(reader.reader, &data[offset..]);
            transfer::copy(&mut reader, &mut writer, (size - offset) as u64)?;
            assert_eq!(writer.finish(size as u64, digest)?, &data[offset..]);
        }
    }
    Ok(())
}

#[test]
fn resume_staged_file_and_detect_later_corruption() -> Result {
    use std::io::{Seek, SeekFrom};
    let mut file = tempfile::tempfile()?;
    io::copy(&mut io::repeat(b'a').take(500_001), &mut file)?;
    file.rewind()?;
    let prefix = file.try_clone()?;
    let mut reader = Fragmented {
        reader: prefix,
        size: 137,
        interrupt: false,
    };
    let mut writer = HashWriter::with_prefix(file, &mut reader, 500_001)?;
    let mut tail = Fragmented {
        reader: io::repeat(b'a').take(499_999),
        size: 101,
        interrupt: false,
    };
    transfer::copy(&mut tail, &mut writer, 499_999)?;
    let digest = MILLION_A.parse()?;
    let mut file = writer.finish(1_000_000, digest)?;
    file.rewind()?;
    verify(&mut reader, 1_000_000, digest)?;
    file.seek(SeekFrom::Start(500_000))?;
    file.write_all(b"b")?;
    file.rewind()?;
    assert!(matches!(
        verify(&mut file, 1_000_000, digest),
        Err(Error::Mismatch { .. })
    ));
    Ok(())
}

impl Read for Overreport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        Ok(buf.len() + 1)
    }
}

#[test]
fn broken_reader_is_rejected_on_data_and_probe() -> Result {
    for length in [0, 1, 8192, 8193] {
        assert!(
            matches!(verify(&mut Overreport,length,EMPTY.parse()?), Err(Error::Read {hashed:0,source}) if source.kind()==io::ErrorKind::InvalidData)
        );
    }
    Ok(())
}

#[test]
fn completion_returns_the_digest_of_the_staged_bytes() -> Result {
    let mut writer = HashWriter::new(Vec::new());
    writer.write_all(b"abc")?;
    let (bytes, proof) = writer.complete(3, None)?;
    assert_eq!(bytes, b"abc");
    assert_eq!(proof, ABC.parse()?);
    assert!(HashWriter::new(io::sink()).complete(1, None).is_err());
    Ok(())
}
