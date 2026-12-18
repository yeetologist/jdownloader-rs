use jd_unixsplit::{Error, suffix};

fn parse(s: &str) -> i32 {
    jd_unixsplit::parse(s.encode_utf16())
}

#[test]
fn two_letter_archive_rolls_over() {
    for index in 0..676 {
        let units = suffix(index, 2);
        let text = units.map(|s| String::from_utf16_lossy(&s));
        assert_eq!(text.as_deref().map(parse), Ok(index));
    }
    assert_eq!(parse("az"), 25);
    assert_eq!(parse("ba"), 26);
    assert_eq!(parse("zz"), 675);
}

#[test]
fn maximum_is_inclusive_even_past_z() {
    assert_eq!(suffix(676, 2), Ok(vec![123, 97]));
    assert_eq!(suffix(677, 2), Err(Error::TooLarge { maximum: 676 }));
    assert_eq!(suffix(1, 0), Ok(vec![]));
    assert_eq!(suffix(1, -1), Err(Error::TooLarge { maximum: 0 }));
    assert_eq!(suffix(0, -1), Err(Error::NegativeWidth));
    assert_eq!(suffix(0, i32::MAX), Err(Error::ArrayLimit));
}

#[test]
fn negative_indices_use_signed_division_and_java_char_narrowing() {
    assert_eq!(suffix(-27, 2), Ok(vec![96, 96]));
    assert_eq!(suffix(-10_337, 1), Ok(vec![0xd800]));
    assert_eq!(parse("😀"), 1_493_495);
}

#[test]
fn each_digit_saturates_before_the_next_is_added() {
    assert_eq!(parse("zaaaaaa`"), i32::MAX - 1);
    assert_eq!(parse("Aaaaaaab"), i32::MIN + 1);
    assert_eq!(parse("gytisyx"), i32::MAX);
    assert_eq!(parse(""), 0);
}
