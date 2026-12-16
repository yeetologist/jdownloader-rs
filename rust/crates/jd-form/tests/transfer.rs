use jd_form::transfer::{Error, ErrorKind, copy};
use std::io::{self, Read, Write};

#[test]
fn recorded_fixed_bodies() -> Result<(), Box<dyn std::error::Error>> {
    use std::fmt::Write as _;
    type Row = (usize, usize, u64, u64, String, bool, usize, ());
    let mut count = 0;
    for line in include_str!("../../../fixtures/fixedbody.jsonl").lines() {
        let (size, fragment, length, limit, hex, valid, left, ()): Row =
            serde_json::from_str(line)?;
        if !valid || length > limit {
            continue;
        }
        let data: Vec<_> = (0..size).map(|i| (i * 37 + 11).to_le_bytes()[0]).collect();
        let mut input = data.as_slice();
        let mut reader = Fragmented {
            input: (&mut input).take(length),
            fragment,
            interrupt: true,
        };
        let mut output = Vec::new();
        assert_eq!(copy(&mut reader, &mut output, limit)?, length);
        assert_eq!(input.len(), left);
        let mut actual = String::new();
        for byte in output {
            write!(actual, "{byte:02x}")?;
        }
        assert_eq!(actual, hex);
        count += 1;
    }
    assert_eq!(count, 224);
    Ok(())
}

struct Fragmented<R> {
    input: R,
    fragment: usize,
    interrupt: bool,
}

impl<R: Read> Read for Fragmented<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.interrupt = !self.interrupt;
        if !self.interrupt {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = self.fragment.min(buf.len());
        self.input.read(&mut buf[..n])
    }
}

#[derive(Default)]
struct PartialWriter {
    output: Vec<u8>,
    interrupt: bool,
    fail: bool,
    flushed: bool,
}

impl Write for PartialWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.interrupt = !self.interrupt;
        if self.interrupt {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.fail && !self.output.is_empty() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.output.write(&buf[..buf.len().min(3)])
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushed = true;
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[test]
fn retries_partial_writes_without_flushing() -> Result<(), Error> {
    let input = b"0123456789".repeat(4000);
    let mut writer = PartialWriter::default();
    assert_eq!(copy(&mut input.as_slice(), &mut writer, u64::MAX)?, 40000);
    assert_eq!(writer.output, input);
    assert!(!writer.flushed);
    Ok(())
}

#[test]
fn limit_consumes_only_one_extra_byte() {
    for limit in [0, 4] {
        let mut reader = &b"abcdef"[..];
        let mut output = Vec::new();
        let result = copy(&mut reader, &mut output, limit);
        assert!(
            matches!(result, Err(Error {kind: ErrorKind::Limit, read, written}) if read == limit + 1 && written == limit)
        );
        assert_eq!(output, &b"abcdef"[..output.len()]);
        assert_eq!(output.len() as u64, limit);
        assert_eq!(reader, &b"abcdef"[output.len() + 1..]);
    }
}

struct Broken;

impl Read for Broken {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[test]
fn read_error_including_probe() {
    for limit in [3, 4] {
        let mut reader = b"abc".chain(Broken);
        let result = copy(&mut reader, &mut io::sink(), limit);
        assert!(
            matches!(result, Err(Error {kind: ErrorKind::Read(e), read: 3, written: 3}) if e.kind() == io::ErrorKind::InvalidData)
        );
    }
}

#[test]
fn write_failures_report_read_ahead_and_partial_progress() {
    let mut writer = PartialWriter {
        fail: true,
        ..PartialWriter::default()
    };
    let result = copy(&mut &b"abcdef"[..], &mut writer, 6);
    assert!(
        matches!(result, Err(Error {kind: ErrorKind::Write(e), read: 6, written: 3}) if e.kind() == io::ErrorKind::BrokenPipe)
    );
    assert_eq!(writer.output, b"abc");
    let mut sink = &mut [0; 2][..];
    let result = copy(&mut &b"abcdef"[..], &mut sink, 6);
    assert!(
        matches!(result, Err(Error {kind: ErrorKind::Write(e), read: 6, written: 2}) if e.kind() == io::ErrorKind::WriteZero)
    );
}
