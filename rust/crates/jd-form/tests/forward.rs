use jd_form::forward::{Error, headers};
use jd_form::headers::Headers;
use jd_form::redirect::Method;
use url::Url;

fn url(text: &str) -> Result<Url, url::ParseError> {
    Url::parse(text)
}

fn base() -> Headers {
    let mut map = Headers::default();
    for (key, value) in [
        ("Accept", "text/html"),
        ("User-Agent", "agent"),
        ("Authorization", "Basic c3ludGhldGljOnN5bnRoZXRpYw=="),
        ("Proxy-Authorization", "Basic c3ludGhldGlj"),
        ("Cookie", "session=synthetic"),
        ("X-Custom", "synthetic"),
        ("Host", "a.invalid"),
        ("Content-Length", "4"),
        ("Transfer-Encoding", "chunked"),
        ("Connection", "keep-alive, X-Hop"),
        ("Keep-Alive", "timeout=5"),
        ("X-Hop", "1"),
        ("Upgrade", "h2c"),
        ("TE", "trailers"),
        ("Content-Type", "application/x-www-form-urlencoded"),
        ("Content-Encoding", "gzip"),
        ("Referer", "https://a.invalid/form"),
    ] {
        map.put(key, value);
    }
    map
}

fn names(map: &Headers) -> Vec<String> {
    map.iter()
        .map(|(key, _)| key.to_ascii_lowercase())
        .collect()
}

#[test]
fn same_origin_keeps_credentials_without_hop_or_framing() {
    let out = headers(
        &url("https://a.invalid/x").unwrap(),
        &url("https://A.INVALID:443/y").unwrap(),
        &base(),
        Method::Post,
        Method::Post,
    )
    .unwrap();
    assert_eq!(
        names(&out),
        [
            "accept",
            "user-agent",
            "authorization",
            "x-custom",
            "content-type",
            "content-encoding",
            "referer"
        ]
    );
}

#[test]
fn method_change_drops_entity_headers() {
    let out = headers(
        &url("https://a.invalid/x").unwrap(),
        &url("https://a.invalid/y").unwrap(),
        &base(),
        Method::Post,
        Method::Get,
    )
    .unwrap();
    assert!(!out.contains("content-type"));
    assert!(!out.contains("content-encoding"));
    assert!(out.contains("authorization"));
}

#[test]
fn cross_origin_uses_allowlist() {
    for (source, target) in [
        ("https://a.invalid/x", "https://b.invalid/y"),
        ("https://a.invalid/x", "https://a.invalid:8443/y"),
        ("http://a.invalid:81/x", "http://a.invalid/y"),
        ("https://a.invalid/x", "https://sub.a.invalid/y"),
    ] {
        let out = headers(
            &url(source).unwrap(),
            &url(target).unwrap(),
            &base(),
            Method::Post,
            Method::Post,
        )
        .unwrap();
        assert_eq!(
            names(&out),
            ["accept", "user-agent", "content-type", "content-encoding"],
            "{target}"
        );
    }
}

#[test]
fn scheme_upgrade_is_cross_origin() {
    let out = headers(
        &url("http://a.invalid/x").unwrap(),
        &url("https://a.invalid/y").unwrap(),
        &base(),
        Method::Get,
        Method::Get,
    )
    .unwrap();
    assert!(!out.contains("authorization"));
    assert!(out.contains("accept"));
}

#[test]
fn downgrade_rejected() {
    assert_eq!(
        headers(
            &url("https://a.invalid/x").unwrap(),
            &url("http://a.invalid/y").unwrap(),
            &base(),
            Method::Get,
            Method::Get
        ),
        Err(Error::Downgrade)
    );
}

#[test]
fn invalid_urls_rejected() {
    for target in [
        "ftp://a.invalid/y",
        "https://user:pass@a.invalid/y",
        "data:text/plain,x",
    ] {
        assert_eq!(
            headers(
                &url("https://a.invalid/x").unwrap(),
                &url(target).unwrap(),
                &Headers::default(),
                Method::Get,
                Method::Get
            ),
            Err(Error::InvalidUrl),
            "{target}"
        );
    }
    assert_eq!(
        headers(
            &url("file:///tmp/x").unwrap(),
            &url("https://a.invalid/y").unwrap(),
            &Headers::default(),
            Method::Get,
            Method::Get
        ),
        Err(Error::InvalidUrl)
    );
}

#[test]
fn invalid_header_names_and_values_rejected() {
    for (key, value, error) in [
        ("Bad Name", "x", Error::InvalidHeaderName),
        ("", "x", Error::InvalidHeaderName),
        ("X:y", "x", Error::InvalidHeaderName),
        ("X-Ok", "a\r\nb", Error::InvalidHeaderValue),
    ] {
        let mut map = Headers::default();
        map.put(key, value);
        assert_eq!(
            headers(
                &url("https://a.invalid/x").unwrap(),
                &url("https://a.invalid/y").unwrap(),
                &map,
                Method::Get,
                Method::Get
            ),
            Err(error),
            "{key:?}"
        );
    }
}

#[test]
fn cookie_never_forwarded_and_head_change_strips_body() {
    let out = headers(
        &url("https://a.invalid/x").unwrap(),
        &url("https://a.invalid/x").unwrap(),
        &base(),
        Method::Post,
        Method::Head,
    )
    .unwrap();
    assert!(!out.contains("cookie"));
    assert!(!out.contains("content-length"));
    assert!(!out.contains("content-type"));
}
