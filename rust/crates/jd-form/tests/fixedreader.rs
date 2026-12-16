use jd_form::fixedreader::FixedReader;
use std::io::{self, ErrorKind, Read};

struct Fragmented<'a> {
    data: &'a [u8],
    fragment: u64,
}

impl Read for Fragmented<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.data.by_ref().take(self.fragment).read(buf)
    }
}

#[test]
fn recorded_bodies_and_suffixes() -> Result<(), Box<dyn std::error::Error>> {
    type Row = (usize, u64, u64, usize, String, bool, usize, ());
    let mut cases = 0;
    for line in include_str!("../../../fixtures/fixedbody.jsonl").lines() {
        let (size, fragment, length, _, body, valid, left, ()): Row = serde_json::from_str(line)?;
        if !valid {
            continue;
        }
        let data: Vec<_> = (0..size).map(|i| (i * 37 + 11).to_le_bytes()[0]).collect();
        let source = Fragmented {
            data: &data,
            fragment,
        };
        let mut reader = FixedReader::new(source, length);
        let mut buf = [0; 17];
        let (pairs, remainder) = body.as_bytes().as_chunks::<2>();
        assert_eq!(remainder, b"");
        let mut expected = pairs.iter();
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            for byte in &buf[..n] {
                let digits = expected.next().ok_or("extra byte")?;
                assert_eq!(*byte, u8::from_str_radix(std::str::from_utf8(digits)?, 16)?);
            }
            assert_eq!(reader.remaining(), expected.len() as u64);
        }
        assert_eq!(expected.len(), 0);
        assert_eq!(reader.read(&mut buf)?, 0);
        assert_eq!(reader.into_inner().data, &data[size - left..]);
        cases += 1;
    }
    assert_eq!(cases, 304);
    Ok(())
}

#[test]
fn premature_eof_preserves_remaining_length() -> io::Result<()> {
    let mut reader = FixedReader::new(&b"a"[..], u64::MAX);
    assert_eq!(reader.read(&mut [])?, 0);
    assert_eq!(reader.remaining(), u64::MAX);
    let mut buf = [0; 8];
    assert_eq!(reader.read(&mut buf)?, 1);
    assert_eq!(reader.read(&mut [])?, 0);
    assert_eq!(
        reader.read(&mut buf).err().map(|e| e.kind()),
        Some(ErrorKind::UnexpectedEof)
    );
    assert_eq!(reader.remaining(), u64::MAX - 1);
    Ok(())
}

#[test]
fn retries_interruptions_but_reports_other_errors() -> io::Result<()> {
    struct Source(u8);
    impl Read for Source {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.0 += 1;
            match self.0 {
                1 => Err(ErrorKind::Interrupted.into()),
                2 => (&b"a"[..]).read(buf),
                _ => Err(ErrorKind::WouldBlock.into()),
            }
        }
    }
    let mut reader = FixedReader::new(Source(0), 3);
    let mut buf = [0; 4];
    assert_eq!(reader.read(&mut buf)?, 1);
    assert_eq!(buf[0], b'a');
    assert_eq!(
        reader.read(&mut buf).err().map(|e| e.kind()),
        Some(ErrorKind::WouldBlock)
    );
    assert_eq!(reader.remaining(), 2);
    Ok(())
}
