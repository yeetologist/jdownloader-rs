use jd_form::headers::Headers;
use jd_form::wireheaders::{Error, validate};

fn headers(pairs: &[(&str, &str)]) -> Headers {
    let mut headers = Headers::default();
    for (key, value) in pairs {
        headers.put(key, value);
    }
    headers
}

#[test]
fn empty_headers_produce_empty_map() {
    let map = validate(&Headers::default(), 0).unwrap();
    assert!(map.is_empty());
    let map = validate(&Headers::default(), 42).unwrap();
    assert!(map.is_empty());
}

#[test]
fn valid_headers_are_preserved_in_order() {
    let input = headers(&[
        ("User-Agent", "synthetic-agent/1.0"),
        ("Accept", "text/html,*/*;q=0.8"),
        ("Referer", "http://example.invalid/form"),
        ("X-Empty", ""),
        ("X-Tab", "a\tb"),
    ]);
    let map = validate(&input, 0).unwrap();
    assert_eq!(map.len(), 5);
    assert_eq!(map["user-agent"], "synthetic-agent/1.0");
    assert_eq!(map["accept"], "text/html,*/*;q=0.8");
    assert_eq!(map["referer"], "http://example.invalid/form");
    assert_eq!(map["x-empty"], "");
    assert_eq!(map["x-tab"], "a\tb");
    let names: Vec<&str> = map.keys().map(http::HeaderName::as_str).collect();
    assert_eq!(
        names,
        ["user-agent", "accept", "referer", "x-empty", "x-tab"]
    );
}

#[test]
fn invalid_names_are_rejected() {
    for name in [
        "",
        "Bad Name",
        "Bad:Name",
        "Bad\r\nName",
        "Bad\0Name",
        "Bäd",
        "(paren)",
        "quote\"d",
        "slash/name",
        "a\tb",
    ] {
        let input = headers(&[(name, "value")]);
        assert_eq!(
            validate(&input, 0),
            Err(Error::InvalidName(name.to_owned())),
            "{name:?}"
        );
    }
}

#[test]
fn token_names_are_accepted() {
    for name in ["X-Custom_1", "a!#$%&'*+-.^_`|~z", "ACCEPT", "x"] {
        let input = headers(&[(name, "v")]);
        let map = validate(&input, 0).unwrap();
        assert_eq!(map.len(), 1, "{name:?}");
    }
}

#[test]
fn control_characters_in_values_are_rejected() {
    for value in [
        "a\r\nInjected: yes",
        "a\rb",
        "a\nb",
        "a\0b",
        "\r\n",
        "a\x7fb",
        "a\x01b",
        "ünïcode",
    ] {
        let input = headers(&[("X-Value", value)]);
        assert_eq!(
            validate(&input, 0),
            Err(Error::InvalidValue("X-Value".to_owned())),
            "{value:?}"
        );
    }
}

#[test]
fn error_does_not_echo_header_value() {
    let input = headers(&[("Authorization", "synthetic\r\nsecret")]);
    let error = validate(&input, 0).unwrap_err();
    let shown = format!("{error} {error:?}");
    assert!(!shown.contains("secret"));
    assert!(shown.contains("Authorization"));
}

#[test]
fn transfer_encoding_is_rejected_in_any_case() {
    for name in [
        "Transfer-Encoding",
        "transfer-encoding",
        "TRANSFER-ENCODING",
    ] {
        for value in ["chunked", "gzip, chunked", "identity", ""] {
            let input = headers(&[(name, value)]);
            assert_eq!(
                validate(&input, 0),
                Err(Error::TransferEncoding),
                "{name:?} {value:?}"
            );
        }
    }
}

#[test]
fn transfer_encoding_rejected_alongside_content_length() {
    let input = headers(&[("Content-Length", "3"), ("Transfer-Encoding", "chunked")]);
    assert_eq!(validate(&input, 3), Err(Error::TransferEncoding));
}

#[test]
fn matching_content_length_is_accepted() {
    for (value, len) in [
        ("0", 0),
        ("3", 3),
        ("1024", 1024),
        ("18446744073709551615", usize::MAX),
    ] {
        if value.parse::<usize>().is_err() {
            continue;
        }
        let input = headers(&[("content-length", value)]);
        let map = validate(&input, len).unwrap();
        assert_eq!(map["content-length"], value);
    }
}

#[test]
fn mismatched_content_length_is_rejected() {
    let input = headers(&[("Content-Length", "5")]);
    assert_eq!(
        validate(&input, 4),
        Err(Error::ContentLengthMismatch {
            declared: 5,
            actual: 4
        })
    );
    let input = headers(&[("Content-Length", "0")]);
    assert_eq!(
        validate(&input, 1),
        Err(Error::ContentLengthMismatch {
            declared: 0,
            actual: 1
        })
    );
}

#[test]
fn non_canonical_content_length_is_rejected() {
    for value in [
        "",
        " 3",
        "3 ",
        "\t3",
        "+3",
        "-3",
        "03",
        "00",
        "3,3",
        "3, 3",
        "0x3",
        "3.0",
        "1e1",
        "３",
        "99999999999999999999999999",
    ] {
        let input = headers(&[("Content-Length", value)]);
        let result = validate(&input, 3);
        assert!(
            matches!(
                result,
                Err(Error::InvalidContentLength | Error::InvalidValue(_))
            ),
            "{value:?} {result:?}"
        );
    }
}

#[test]
fn canonical_content_length_shapes_report_invalid_content_length() {
    for value in ["03", "3,3", " 3", "+3", "99999999999999999999999999", ""] {
        let input = headers(&[("Content-Length", value)]);
        assert_eq!(
            validate(&input, 3),
            Err(Error::InvalidContentLength),
            "{value:?}"
        );
    }
}

#[test]
fn content_length_with_crlf_is_value_error() {
    let input = headers(&[("Content-Length", "3\r\nX: y")]);
    assert_eq!(
        validate(&input, 3),
        Err(Error::InvalidValue("Content-Length".to_owned()))
    );
}

#[test]
fn absent_content_length_allows_any_body() {
    let input = headers(&[("Accept", "*/*")]);
    assert!(validate(&input, 0).is_ok());
    assert!(validate(&input, 123_456).is_ok());
}

#[test]
fn first_error_is_reported_in_insertion_order() {
    let input = headers(&[("Good", "ok"), ("Bad Name", "ok"), ("X-Value", "a\nb")]);
    assert_eq!(
        validate(&input, 0),
        Err(Error::InvalidName("Bad Name".to_owned()))
    );
}

#[test]
fn errors_display_without_panicking() {
    let errors = [
        Error::InvalidName("x y".to_owned()),
        Error::InvalidValue("X".to_owned()),
        Error::TransferEncoding,
        Error::InvalidContentLength,
        Error::ContentLengthMismatch {
            declared: 1,
            actual: 2,
        },
        Error::Duplicate("x".to_owned()),
    ];
    for error in errors {
        assert_ne!(error.to_string(), "");
        let _: &dyn std::error::Error = &error;
    }
}

#[test]
fn input_is_not_modified() {
    let input = headers(&[("Accept", "*/*"), ("Content-Length", "2")]);
    let copy = input.clone();
    validate(&input, 2).unwrap();
    assert_eq!(input, copy);
}
