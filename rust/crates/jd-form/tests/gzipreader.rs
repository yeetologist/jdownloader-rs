use flate2::{Compression, write::GzEncoder};
use jd_form::gzipreader::GzipReader;
use std::io::{BufReader, ErrorKind, Read, Write};

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}

fn member(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(data)?;
    encoder.finish()
}

#[test]
fn fragmented_java_members_at_exact_limit() {
    let cases = include_str!("../../../fixtures/gzip.jsonl");
    for (index, line) in cases.lines().enumerate() {
        if !matches!(index, 5..=8 | 14..=77) {
            continue;
        }
        let (input, kind, expected): (String, String, String) = serde_json::from_str(line).unwrap();
        if kind == "ok" {
            let input = bytes(&input).unwrap();
            let expected = bytes(&expected).unwrap();
            let source = BufReader::with_capacity(1, input.as_slice());
            let mut reader = GzipReader::new(source, expected.len());
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            assert_eq!(output, expected, "case {index}");
        }
    }
}

#[test]
fn limit_spans_members_and_stays_exceeded() -> std::io::Result<()> {
    let input = [member(b"abc")?, member(b"")?, member(b"d")?].concat();
    for limit in [0, 2, 3] {
        let mut reader = GzipReader::new(input.as_slice(), limit);
        let mut output = Vec::new();
        assert_eq!(reader.read(&mut []).unwrap(), 0);
        let error = reader.read_to_end(&mut output).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(output, &b"abc"[..limit]);
        assert_eq!(reader.read(&mut [0]).unwrap_err().kind(), error.kind());
    }
    Ok(())
}

#[test]
fn truncated_streams_and_bad_checksums_fail_even_at_limit() {
    let mut input = member(b"abc").unwrap();
    for end in 0..input.len() {
        let mut reader = GzipReader::new(&input[..end], 3);
        assert!(reader.read_to_end(&mut Vec::new()).is_err(), "cut {end}");
    }
    let crc = input.len() - 8;
    input[crc] ^= 1;
    let mut reader = GzipReader::new(input.as_slice(), 3);
    let mut output = Vec::new();
    assert!(reader.read_to_end(&mut output).is_err());
    assert_eq!(output, b"abc");
}

#[test]
fn large_body_streams_before_input_eof() {
    let block = [42; 8192];
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    for _ in 0..512 {
        encoder.write_all(&block).unwrap();
    }
    let input = encoder.finish().unwrap();
    let mut source = input.as_slice();
    let mut output = [0; 8192];
    {
        let mut reader = GzipReader::new(&mut source, usize::MAX);
        reader.read_exact(&mut output).unwrap();
        assert_eq!(output, block);
    }
    assert_ne!(source, b"");
    let mut reader = GzipReader::new(input.as_slice(), block.len() * 512);
    for _ in 0..512 {
        reader.read_exact(&mut output).unwrap();
        assert_eq!(output, block);
    }
    assert_eq!(reader.read(&mut output).unwrap(), 0);
}
