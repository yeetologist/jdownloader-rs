use jd_form::gzip::{Error, decode};

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .filter_map(|index| u8::from_str_radix(&hex[index..index + 2], 16).ok())
        .collect()
}

fn java_error(error: Error) -> &'static str {
    match error {
        Error::Eof => "EOFException:null",
        Error::UnexpectedEnd => "EOFException:Unexpected end of ZLIB input stream",
        Error::NotGzip => "ZipException:Not in GZIP format",
        Error::UnsupportedMethod => "ZipException:Unsupported compression method",
        Error::CorruptHeader => "ZipException:Corrupt GZIP header",
        Error::CorruptTrailer => "ZipException:Corrupt GZIP trailer",
        Error::Corrupt => "ZipException:invalid",
        Error::Limit => "limit",
    }
}

fn check(line: &str) -> Result<(), serde_json::Error> {
    let (input, kind, expected): (String, String, String) = serde_json::from_str(line)?;
    assert_eq!(bytes(&input).len() * 2, input.len(), "{line}");
    match decode(&bytes(&input), usize::MAX) {
        Ok(output) => {
            assert_eq!(kind, "ok", "{line}");
            assert_eq!(output, bytes(&expected), "{line}");
        }
        Err(error) => {
            assert_eq!(kind, "error", "{line}");
            assert!(expected.starts_with(java_error(error)), "{error:?} {line}");
            if error != Error::Corrupt {
                assert_eq!(expected, java_error(error), "{line}");
            }
        }
    }
    Ok(())
}

#[test]
fn replay_java_gzip() {
    let fixed = include_str!("../../../fixtures/gzip.jsonl");
    assert_eq!(fixed.lines().count(), 430);
    let fresh = std::env::var_os("JD_GZIP_CASES")
        .map(std::fs::read_to_string)
        .transpose()
        .unwrap();
    if let Some(cases) = &fresh {
        assert_eq!(cases.lines().count(), 256);
    }
    for line in fixed
        .lines()
        .chain(fresh.as_deref().unwrap_or_default().lines())
    {
        check(line).unwrap();
    }
}

#[test]
fn output_limit() {
    let line = include_str!("../../../fixtures/gzip.jsonl")
        .lines()
        .nth(5)
        .unwrap();
    let (input, _, expected): (String, String, String) = serde_json::from_str(line).unwrap();
    let length = expected.len() / 2;
    assert_eq!(decode(&bytes(&input), length).unwrap().len(), length);
    assert_eq!(decode(&bytes(&input), length - 1), Err(Error::Limit));
    assert_eq!(decode(&bytes(&input), 0), Err(Error::Limit));
}

#[test]
fn malformed_input() {
    assert_eq!(decode(&[], 16), Err(Error::Eof));
    assert_eq!(decode(b"plain", 16), Err(Error::NotGzip));
    let mut corrupt = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff, 0xff];
    corrupt.extend_from_slice(&[0; 8]);
    assert_eq!(decode(&corrupt, 16), Err(Error::Corrupt));
    assert!(std::error::Error::source(&Error::Limit).is_none());
}
