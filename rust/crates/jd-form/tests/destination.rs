use jd_form::destination::{Error, validate};

fn ok(input: &str) -> String {
    match validate(input) {
        Ok(url) => url.to_string(),
        Err(error) => format!("unexpected {error:?} for {input:?}"),
    }
}

fn err(input: &str) -> Option<Error> {
    validate(input).err()
}

#[test]
fn accepts_and_normalizes_http_urls() {
    assert_eq!(ok("http://example.invalid"), "http://example.invalid/");
    assert_eq!(
        ok("HTTPS://Example.INVALID:443/a/./b/../c?q=1#frag"),
        "https://example.invalid/a/c?q=1"
    );
    assert_eq!(ok("http://example.invalid:80/"), "http://example.invalid/");
    assert_eq!(
        ok("http://example.invalid:8080/x"),
        "http://example.invalid:8080/x"
    );
    assert_eq!(
        ok("http://example.invalid:65535/"),
        "http://example.invalid:65535/"
    );
    assert_eq!(ok("http://example.invalid/p#"), "http://example.invalid/p");
    assert_eq!(
        ok("http://example.invalid/%7e?a=b%20c"),
        "http://example.invalid/%7e?a=b%20c"
    );
    assert_eq!(ok("http://a.invalid./"), "http://a.invalid./");
}

#[test]
fn accepts_ip_literals() {
    assert_eq!(ok("http://[::1]:8080/x"), "http://[::1]:8080/x");
    assert_eq!(ok("https://[2001:DB8:0:0::1]/"), "https://[2001:db8::1]/");
    assert_eq!(
        ok("http://[::ffff:192.0.2.1]/"),
        "http://[::ffff:c000:201]/"
    );
    assert_eq!(ok("http://192.0.2.1/"), "http://192.0.2.1/");
    assert_eq!(ok("http://0xc0.0.2.1/"), "http://192.0.2.1/");
    assert_eq!(ok("http://127.0.0.1/"), "http://127.0.0.1/");
    assert_eq!(ok("http://localhost/"), "http://localhost/");
}

#[test]
fn rejects_invalid_ipv6() {
    for input in [
        "http://[::1/",
        "http://[::1]x/",
        "http://[:::1]/",
        "http://[fe80::1%25eth0]/",
        "http://::1/",
        "http://[]/",
        "http://[::1]:/",
        "http://[::1]:0/",
    ] {
        assert!(err(input).is_some(), "{input}");
    }
}

#[test]
fn normalizes_unicode() {
    assert_eq!(
        ok("http://bücher.invalid/"),
        "http://xn--bcher-kva.invalid/"
    );
    assert_eq!(
        ok("http://BÜCHER.invalid/"),
        "http://xn--bcher-kva.invalid/"
    );
    assert_eq!(
        ok("http://ｅｘａｍｐｌｅ.invalid/"),
        "http://example.invalid/"
    );
    assert_eq!(
        ok("http://example.invalid/ü?ä=ö"),
        "http://example.invalid/%C3%BC?%C3%A4=%C3%B6"
    );
    assert_eq!(ok("http://%65xample.invalid/"), "http://example.invalid/");
}

#[test]
fn rejects_schemes() {
    for input in [
        "ftp://example.invalid/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/plain,x",
        "httpx://example.invalid/",
        "ws://example.invalid/",
        "//example.invalid/",
        "/relative",
        "example.invalid",
        "",
        "http:example.invalid",
        "http:/example.invalid",
        " http://example.invalid/",
    ] {
        assert!(err(input).is_some(), "{input}");
    }
    assert_eq!(err("ftp://example.invalid/"), Some(Error::Scheme));
    assert_eq!(err("http:example.invalid"), Some(Error::Authority));
}

#[test]
fn rejects_credentials() {
    for input in [
        "http://user@example.invalid/",
        "http://user:pass@example.invalid/",
        "http://:pass@example.invalid/",
        "http://@example.invalid/",
        "http://:@example.invalid/",
        "http://a@b@example.invalid/",
        "http://%40@example.invalid/",
    ] {
        assert_eq!(err(input), Some(Error::Credentials), "{input}");
    }
    assert_eq!(
        ok("http://example.invalid/@x?y=@#@"),
        "http://example.invalid/@x?y=@"
    );
}

#[test]
fn rejects_empty_or_invalid_authority() {
    for input in [
        "http://",
        "http:///",
        "http:///example.invalid/",
        "http:////example.invalid/",
        "http://?x",
        "http://#x",
        "http://:80/",
        "http://exa mple.invalid/",
        "http://exa<mple.invalid/",
        "http://ex%00ample.invalid/",
        "http://ex%2fample.invalid/",
        "http://xn--/",
        "http://a..b%/",
    ] {
        assert!(err(input).is_some(), "{input}");
    }
}

#[test]
fn rejects_control_whitespace_and_backslash() {
    for input in [
        "http://example.invalid/\t",
        "http://exa\tmple.invalid/",
        "http://example.invalid/\n",
        "http://example.invalid/\r\nHost: x",
        "http://example.invalid/\0",
        "http://example.invalid/\u{7f}",
        "http://example.invalid/\u{85}",
        "http://example.invalid/a b",
        "http://example.invalid/\u{a0}",
        "http://example.invalid/\u{2028}",
        "http://example.invalid/\u{3000}",
        "http://example.invalid \t",
        "http://example.invalid\\@evil.invalid/",
        "http:\\\\example.invalid\\",
        "http://example.invalid/a\\b",
    ] {
        assert_eq!(err(input), Some(Error::Character), "{input:?}");
    }
}

#[test]
fn rejects_invalid_ports() {
    for input in [
        "http://example.invalid:0/",
        "http://example.invalid:00/",
        "http://example.invalid:/",
        "http://example.invalid:65536/",
        "http://example.invalid:99999999999999999999/",
        "http://example.invalid:-1/",
        "http://example.invalid:+80/",
        "http://example.invalid:8a/",
        "http://example.invalid:80:80/",
        "http://example.invalid:%38%30/",
    ] {
        assert_eq!(err(input), Some(Error::Port), "{input}");
    }
    assert_eq!(
        ok("http://example.invalid:0080/"),
        "http://example.invalid/"
    );
}
