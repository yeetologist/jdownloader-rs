use jd_form::collision::{Error, validate};

#[test]
fn accepts_safe_delimiters_without_collisions() {
    assert_eq!(validate("--a", &[]), Ok(()));
    assert_eq!(validate("--Ab9'+_-.", &[b"plain", b""]), Ok(()));
    let longest = format!("--{}", "z".repeat(70));
    assert_eq!(validate(&longest, &[b"--zzz"]), Ok(()));
}

#[test]
fn rejects_missing_prefix_and_bad_lengths() {
    assert_eq!(validate("", &[]), Err(Error::MissingDashes));
    assert_eq!(validate("-x", &[]), Err(Error::MissingDashes));
    assert_eq!(validate("abc", &[]), Err(Error::MissingDashes));
    assert_eq!(validate("--", &[]), Err(Error::Empty));
    let long = format!("--{}", "z".repeat(71));
    assert_eq!(validate(&long, &[]), Err(Error::TooLong(71)));
}

#[test]
fn rejects_malformed_tokens() {
    for (boundary, index, byte) in [
        ("--a b", 1, b' '),
        ("--a\r\n", 1, b'\r'),
        ("--a\"", 1, b'"'),
        ("--=x", 0, b'='),
        ("--a/b", 1, b'/'),
        ("--a:b", 1, b':'),
        ("--a?", 1, b'?'),
        ("--(a)", 0, b'('),
        ("--a,b", 1, b','),
        ("--a;b", 1, b';'),
        ("--a\tb", 1, b'\t'),
        ("--a\0", 1, 0),
    ] {
        assert_eq!(
            validate(boundary, &[]),
            Err(Error::InvalidByte { index, byte })
        );
    }
    assert_eq!(
        validate("--aé", &[]),
        Err(Error::InvalidByte {
            index: 1,
            byte: 0xc3
        })
    );
    let long_unicode = format!("--{}", "é".repeat(40));
    assert_eq!(validate(&long_unicode, &[]), Err(Error::TooLong(80)));
}

#[test]
fn rejects_collisions_anywhere() {
    let parts: [&[u8]; 3] = [b"ok", b"x\r\n--abc--\r\n", b"abc"];
    assert_eq!(
        validate("--abc", &parts),
        Err(Error::Collision { part: 1, offset: 5 })
    );
    assert_eq!(
        validate("--abc", &[b"zabcz"]),
        Err(Error::Collision { part: 0, offset: 1 })
    );
    assert_eq!(
        validate("--abc", &[b"", b"abc"]),
        Err(Error::Collision { part: 1, offset: 0 })
    );
    assert_eq!(
        validate("--abc", &[b"\xff\x00abc\xfe"]),
        Err(Error::Collision { part: 0, offset: 2 })
    );
    assert_eq!(
        validate("--abc", &["é--abc".as_bytes()]),
        Err(Error::Collision { part: 0, offset: 4 })
    );
}

#[test]
fn allows_prefixes_case_variants_and_split_parts() {
    assert_eq!(
        validate("--abc", &[b"--ab", b"c", b"ABC", b"a-b-c"]),
        Ok(())
    );
    assert_eq!(
        validate("--abc", &[b"\xff\xfeab\r\n--", "é".as_bytes()]),
        Ok(())
    );
    assert_eq!(validate("--abc", &[b"\r\n--\r\n"]), Ok(()));
}

#[test]
fn errors_display() {
    assert_eq!(
        Error::Collision { part: 2, offset: 3 }.to_string(),
        "boundary appears in part 2 at byte 3"
    );
    assert_eq!(
        Error::TooLong(71).to_string(),
        "boundary token has 71 bytes, maximum 70"
    );
}
