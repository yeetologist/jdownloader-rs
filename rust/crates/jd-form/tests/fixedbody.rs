use jd_form::fixedbody::{Error, read};
use serde_json::Value;
use std::io::Read;

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

struct Fragmented {
    data: Vec<u8>,
    position: usize,
    fragment: usize,
}

impl Read for Fragmented {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let rest = self.data.get(self.position..).unwrap_or_default();
        let n = rest.len().min(buf.len()).min(self.fragment);
        buf[..n].copy_from_slice(&rest[..n]);
        self.position += n;
        Ok(n)
    }
}

fn source(size: usize, fragment: usize) -> Fragmented {
    let data = (0..size)
        .map(|i| ((i * 37 + 11) % 256).to_le_bytes()[0])
        .collect();
    Fragmented {
        data,
        position: 0,
        fragment,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, b| {
        let digits = b"0123456789abcdef";
        text.push(char::from(digits[usize::from(b >> 4)]));
        text.push(char::from(digits[usize::from(b & 15)]));
        text
    })
}

fn replay(text: &str) -> Outcome<usize> {
    let mut count = 0;
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let size = usize::try_from(row[0].as_u64().ok_or("size")?)?;
        let fragment = usize::try_from(row[1].as_u64().ok_or("fragment")?)?;
        let length = row[2].as_u64().ok_or("length")?;
        let limit = usize::try_from(row[3].as_u64().ok_or("limit")?)?;
        let java_body = row[4].as_str().ok_or("body")?;
        let valid = row[5].as_bool().ok_or("valid")?;
        let java_left = usize::try_from(row[6].as_u64().ok_or("left")?)?;
        assert!(row[7].is_null(), "{line}");
        let mut reader = source(size, fragment);
        match read(&mut reader, length, limit) {
            Ok(body) => {
                assert!(valid, "{line}");
                assert_eq!(hex(&body), java_body, "{line}");
                assert_eq!(size - reader.position, java_left, "{line}");
            }
            Err(Error::Truncated { expected, received }) => {
                assert!(!valid, "{line}");
                assert_eq!(expected, length, "{line}");
                assert_eq!(java_body.len() as u64, received * 2, "{line}");
                assert_eq!(size - reader.position, java_left, "{line}");
            }
            Err(Error::TooLarge { .. }) => {
                assert!(length > limit as u64, "{line}");
                assert_eq!(reader.position, 0, "{line}");
                assert_eq!(
                    java_body.len() as u64,
                    2 * length.min(size as u64),
                    "{line}"
                );
            }
            Err(other) => return Err(other.into()),
        }
        count += 1;
    }
    Ok(count)
}

#[test]
fn saved_fixture() -> Outcome<()> {
    let text = include_str!("../../../fixtures/fixedbody.jsonl");
    assert_eq!(replay(text)?, 640);
    Ok(())
}

#[test]
fn optional_cases() -> Outcome<()> {
    if let Ok(path) = std::env::var("JD_FIXEDBODY_CASES") {
        let text = std::fs::read_to_string(path)?;
        assert!(replay(&text)? > 0);
    }
    Ok(())
}

#[test]
fn huge_length_is_rejected_without_reading() {
    let mut reader = source(4, 1);
    let result = read(&mut reader, u64::MAX, 1 << 20);
    assert!(matches!(result, Err(Error::TooLarge { .. })));
    assert_eq!(reader.position, 0);
}

#[test]
fn exact_length_does_not_overread() -> Outcome<()> {
    let mut reader = source(10, 3);
    assert_eq!(read(&mut reader, 4, 4)?.len(), 4);
    assert_eq!(reader.position, 4);
    Ok(())
}

#[test]
fn io_errors_are_reported() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("synthetic"))
        }
    }
    let result = read(&mut Broken, 1, 1);
    assert!(matches!(result, Err(Error::Io(_))));
}
