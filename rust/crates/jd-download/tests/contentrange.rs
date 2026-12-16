use http::HeaderValue;
use jd_download::contentrange::{ContentRange, ParseError};

#[test]
fn distinguishes_unknown_size_from_empty_and_unsatisfied() -> Result<(), ParseError> {
    let ContentRange::Satisfied(segment) = "\tByTes 007-009/* \t".parse()? else {
        return Err(ParseError::Syntax);
    };
    assert_eq!(segment.offset(), 7);
    assert_eq!(segment.end_inclusive(), 9);
    assert_eq!(segment.length(), 3);
    assert_eq!(segment.total(), None);
    for total in [0, 1, 9, u64::MAX] {
        assert_eq!(
            format!("bytes */{total}").parse(),
            Ok(ContentRange::Unsatisfied { total })
        );
    }
    Ok(())
}

#[test]
fn full_field_grammar_not_a_substring_search() {
    for input in [
        "",
        "bytes",
        "items 0-1/2",
        "byte 0-1/2",
        "bytes\t0-1/2",
        "bytes  0-1/2",
        "bytes */*",
        "bytes /*",
        "bytes */",
        "bytes * /3",
        "bytes 1-/3",
        "bytes -1/3",
        "bytes 0 -1/3",
        "bytes 0- 1/3",
        "bytes 0-1 /3",
        "bytes 0-1/ 3",
        "bytes +0-1/3",
        "bytes 0-+1/3",
        "bytes 0-1/+3",
        "bytes */-1",
        "bytes 0-1/٣",
        "bytes 0-1/{3}",
        "bytes 0-1/3, bytes 1-2/3",
        "bytes 0-1/3\r\n",
        "bytes 0-1/3/4",
        "bytes 0-1/3x",
        " bytes 0-1/3\u{a0}",
        "junk bytes 0-1/3",
        "bytes 0-1/",
        "bytes 0-1",
    ] {
        assert_eq!(
            input.parse::<ContentRange>(),
            Err(ParseError::Syntax),
            "{input:?}"
        );
    }
    let opaque = HeaderValue::from_bytes(b"bytes 0-1/2\xff");
    assert_eq!(
        opaque.as_ref().ok().map(ContentRange::try_from),
        Some(Err(ParseError::Syntax))
    );
}

#[test]
fn rejects_inconsistent_and_unaddressable_ranges() {
    for (input, error) in [
        ("bytes 2-1/*", ParseError::Reversed),
        ("bytes 0-0/0", ParseError::OutsideTotal),
        ("bytes 2-4/4", ParseError::OutsideTotal),
        ("bytes */18446744073709551616", ParseError::Overflow),
        ("bytes 0-1/18446744073709551616", ParseError::Overflow),
        ("bytes 18446744073709551616-1/*", ParseError::Overflow),
        ("bytes 0-18446744073709551616/*", ParseError::Overflow),
        ("bytes 0-18446744073709551615/*", ParseError::Overflow),
        (
            "bytes 18446744073709551615-18446744073709551615/*",
            ParseError::Overflow,
        ),
    ] {
        assert_eq!(input.parse::<ContentRange>(), Err(error), "{input}");
    }
}

#[test]
fn generated_intervals_preserve_exclusive_offsets() -> Result<(), ParseError> {
    for total in [31, 1 << 32, 1 << 63, u64::MAX] {
        for distance in 1..=30 {
            let start = total - distance;
            for end in start..total {
                for first in [0, start] {
                    let value = format!("bytes {first}-{end}/{total}");
                    let ContentRange::Satisfied(segment) = value.parse()? else {
                        return Err(ParseError::Syntax);
                    };
                    assert_eq!(segment.offset(), first);
                    assert_eq!(segment.end_inclusive(), end);
                    assert_eq!(segment.next_offset(), end + 1);
                    assert_eq!(segment.length(), end + 1 - first);
                    assert_eq!(segment.total(), Some(total));
                }
            }
        }
    }
    Ok(())
}
