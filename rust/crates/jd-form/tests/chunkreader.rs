use jd_form::chunkreader::ChunkReader;
use std::io::{self, BufReader, ErrorKind, Read};

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[test]
fn strict_java_cases() -> Outcome {
    let cases = include_str!("../../../fixtures/chunked.jsonl");
    let mut checked = 0;
    for (i, row) in cases.lines().enumerate() {
        if !matches!(i / 5, 1 | 6..=12 | 18 | 19 | 43..=46) {
            continue;
        }
        let (wire, limit, expected, error, valid): (&str, usize, &str, Option<&str>, bool) =
            serde_json::from_str(row)?;
        assert!(error.is_none() && valid);
        let unhex = |s: &str| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&s[i..i + 2], 16))
                .collect::<Result<Vec<_>, _>>()
        };
        let input = unhex(wire)?;
        let expected = unhex(expected)?;
        let mut reader = ChunkReader::new(input.as_slice(), 64, limit);
        let mut body = Vec::new();
        let result = reader.read_to_end(&mut body);
        if expected.len() > limit {
            assert_eq!(result.err().map(|e| e.kind()), Some(ErrorKind::InvalidData));
            assert!(body.len() <= limit);
        } else {
            result?;
            assert_eq!(body, expected);
        }
        checked += 1;
    }
    assert_eq!(checked, 70);
    Ok(())
}

#[test]
fn fragmented_and_suffix_preserved() -> io::Result<()> {
    let wire = b"2 ; flag; v = \"a;\\\"b\"\r\n\x00\xff\r\n1\r\nx\r\n00;last\r\n";
    for suffix in [&b""[..], b"\r\nNEXT", b"Trailer: x\r\n\r\nNEXT"] {
        let input = [wire.as_slice(), suffix].concat();
        for capacity in 1..=input.len() {
            let mut reader =
                ChunkReader::new(BufReader::with_capacity(capacity, input.as_slice()), 32, 3);
            let mut byte = [0];
            for expected in [0, 255, b'x'] {
                assert_eq!(reader.read(&mut [])?, 0);
                reader.read_exact(&mut byte)?;
                assert_eq!(byte[0], expected);
            }
            assert_eq!(reader.read(&mut byte)?, 0);
            assert_eq!(reader.read(&mut byte)?, 0);
            let mut rest = Vec::new();
            reader.into_inner().read_to_end(&mut rest)?;
            assert_eq!(rest, suffix);
        }
    }
    Ok(())
}

#[test]
fn truncated_at_every_byte() {
    let wire = b"3;k=v\r\nabc\r\n0\r\n";
    for end in 0..wire.len() {
        let mut reader = ChunkReader::new(&wire[..end], 16, 3);
        assert_eq!(
            reader.read_to_end(&mut Vec::new()).err().map(|e| e.kind()),
            Some(ErrorKind::UnexpectedEof),
            "{end}"
        );
    }
}

#[test]
fn invalid_framing() {
    for wire in [
        "\r\n",
        "0\n",
        "0\rx",
        "1\r\nx\n0\r\n",
        "1\r\nx\rX0\r\n",
        "+0\r\n",
        "-0\r\n",
        " 0\r\n",
        "0 \r\n",
        "0x0\r\n",
        "0;\r\n",
        "0;a=\r\n",
        "0;a=\"x\r\n",
        "0;a=\x00\r\n",
        "10000000000000000\r\n",
    ] {
        let mut reader = ChunkReader::new(wire.as_bytes(), 32, usize::MAX);
        for _ in 0..2 {
            assert_eq!(
                reader.read_to_end(&mut Vec::new()).err().map(|e| e.kind()),
                Some(ErrorKind::InvalidData),
                "{wire:?}"
            );
        }
    }
}

#[test]
fn exact_limits_and_no_payload_prefetch() -> io::Result<()> {
    let mut reader = ChunkReader::new(&b"0;x\r\n\r\n"[..], 5, 0);
    assert_eq!(reader.read(&mut [0])?, 0);
    assert_eq!(reader.into_inner(), b"\r\n");
    let mut reader = ChunkReader::new(&b"0;x\r\n"[..], 4, 0);
    assert!(reader.read(&mut [0]).is_err());
    let mut reader = ChunkReader::new(&b"1\r\na\r\n2\r\nbc\r\n0\r\n"[..], 3, 2);
    let mut out = [0; 8];
    assert_eq!(reader.read(&mut out)?, 1);
    assert_eq!(out[0], b'a');
    assert!(reader.read(&mut out).is_err());
    assert_eq!(reader.into_inner(), b"bc\r\n0\r\n");
    Ok(())
}
