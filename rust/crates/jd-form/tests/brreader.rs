use jd_form::brreader::BrReader;
use std::io::{BufReader, ErrorKind, Read};

const HELLO: &[u8] = b"\x21\x10\x00\x04hello\x03";

fn bytes(hex: &str) -> Result<Vec<u8>, std::num::ParseIntError> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect()
}

#[test]
fn fragmented_java_streams_without_padding_retry() -> Result<(), Box<dyn std::error::Error>> {
    let mut supported = 0;
    for line in include_str!("../../../fixtures/brotlidecode.jsonl").lines() {
        let (status, input, expected): (String, String, String) = serde_json::from_str(line)?;
        if status != "ok" {
            continue;
        }
        let encoded = bytes(&input)?;
        let expected = bytes(&expected)?;
        let source = BufReader::with_capacity(1, encoded.as_slice());
        let mut reader = BrReader::new(source, expected.len());
        let mut actual = Vec::new();
        let result = reader.read_to_end(&mut actual);
        if input == "6b0500070860000868656c6c6f2e696e76616c69645640070818000800ff0d0a03" {
            assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
        } else {
            result?;
            assert_eq!(actual, expected, "{line}");
            supported += 1;
        }
    }
    assert_eq!(supported, 196);
    Ok(())
}

#[test]
fn probes_only_after_delivering_the_limit() -> std::io::Result<()> {
    for limit in 0..=5 {
        let mut reader = BrReader::new(HELLO, limit);
        let mut output = vec![0; limit];
        reader.read_exact(&mut output)?;
        assert_eq!(output, &b"hello"[..limit]);
        assert_eq!(reader.read(&mut [])?, 0);
        for _ in 0..2 {
            let next = reader.read(&mut [0]);
            if limit == 5 {
                assert_eq!(next?, 0);
            } else {
                assert_eq!(next.unwrap_err().kind(), ErrorKind::InvalidData);
            }
        }
    }
    Ok(())
}

#[test]
fn rejects_truncation_malformed_input_and_trailing_data() {
    for end in 0..HELLO.len() {
        let mut reader = BrReader::new(&HELLO[..end], 5);
        let error = reader.read_to_end(&mut Vec::new()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
    }
    for input in [b"\xff".as_slice(), b"\x06\x00"] {
        for capacity in [1, 8] {
            let mut reader = BrReader::new(BufReader::with_capacity(capacity, input), 0);
            let error = reader.read_to_end(&mut Vec::new()).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::InvalidData);
        }
    }
}

#[test]
fn delivers_output_before_consuming_the_frame() -> std::io::Result<()> {
    let mut encoded = vec![0x21, 0xfc, 0xff, 0x07];
    encoded.resize(4 + 65_536, b'x');
    encoded.push(3);
    let mut source = encoded.as_slice();
    let mut first = [0];
    BrReader::new(&mut source, 65_536).read_exact(&mut first)?;
    assert_eq!(first, [b'x']);
    assert_ne!(source, b"");
    let mut output = Vec::new();
    BrReader::new(encoded.as_slice(), 65_536).read_to_end(&mut output)?;
    assert_eq!(output, vec![b'x'; 65_536]);
    Ok(())
}
