use jd_form::deflatereader::DeflateReader;
use std::io::{self, BufReader, ErrorKind, Read};

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}

#[test]
fn fragmented_java_cases() -> Result<(), Box<dyn std::error::Error>> {
    for line in include_str!("../../../fixtures/deflate.jsonl").lines() {
        let (input, result, expected): (String, String, String) = serde_json::from_str(line)?;
        let input = bytes(&input)?;
        let expected = bytes(&expected)?;
        let mut reader = DeflateReader::new(BufReader::with_capacity(1, &input[..]), usize::MAX);
        let mut output = Vec::new();
        let status = reader.read_to_end(&mut output);
        match result.as_str() {
            "ok" => {
                status?;
                assert_eq!(output, expected);
            }
            "eof" => assert_eq!(
                status.err().map(|e| e.kind()),
                Some(ErrorKind::UnexpectedEof)
            ),
            _ => assert_eq!(status.err().map(|e| e.kind()), Some(ErrorKind::InvalidData)),
        }
    }
    Ok(())
}

#[test]
fn exact_limit_checks_stream_end() -> Result<(), Box<dyn std::error::Error>> {
    for encoded in ["4b4c4a0600", "789c4b4c4a0600024d0127"] {
        let input = bytes(encoded)?;
        for limit in 0..=3 {
            let mut reader = DeflateReader::new(&input[..], limit);
            let mut output = vec![0; limit];
            reader.read_exact(&mut output)?;
            assert_eq!(output, &b"abc"[..limit]);
            assert_eq!(reader.read(&mut [])?, 0);
            for _ in 0..2 {
                let result = reader.read(&mut [0]);
                if limit == 3 {
                    assert_eq!(result?, 0);
                } else {
                    assert_eq!(result.err().map(|e| e.kind()), Some(ErrorKind::InvalidData));
                }
            }
        }
        let mut truncated = DeflateReader::new(&input[..input.len() - 1], 3);
        assert_eq!(
            truncated
                .read_to_end(&mut Vec::new())
                .err()
                .map(|e| e.kind()),
            Some(ErrorKind::UnexpectedEof)
        );
    }
    assert_eq!(DeflateReader::new(&[3, 0][..], 0).read(&mut [0])?, 0);
    Ok(())
}

#[test]
fn streams_without_consuming_suffix() -> io::Result<()> {
    let mut input = &b"\x01\x03\x00\xfc\xffabcnext"[..];
    let mut partial = input;
    let mut byte = [0];
    DeflateReader::new(&mut partial, 3).read_exact(&mut byte)?;
    assert_eq!(partial, b"bcnext");
    assert_eq!(byte, [b'a']);
    let mut rest = Vec::new();
    DeflateReader::new(&mut input, 3).read_to_end(&mut rest)?;
    assert_eq!(rest, b"abc");
    assert_eq!(input, b"next");
    Ok(())
}
