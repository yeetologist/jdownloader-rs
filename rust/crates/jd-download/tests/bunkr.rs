#[cfg(test)]
mod cases {
    use http::{StatusCode, header};
    use jd_download::{
        bunkr::{self, Failure, File},
        grab::Error,
        probe::Response,
    };
    use reqwest::Url;
    use std::io::{self, Read};

    const PAGE: &str = "<a id=download-btn data-id=45>Download</a>";
    const META: &str =
        r#"{"mediafiles":"https://c7.cdn.cr","path":"/storage/x/clip.mp4","original":"Clip.mp4"}"#;

    fn base() -> Url {
        Url::parse("https://dl.bunkr.cr/file/45").unwrap()
    }

    fn reply(status: u16, kind: Option<&str>, body: &str) -> Response {
        let mut response = Response::new(Box::new(io::Cursor::new(body.as_bytes().to_vec())));
        *response.status_mut() = StatusCode::from_u16(status).unwrap();
        if let Some(kind) = kind {
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, kind.parse().unwrap());
        }
        response
    }

    fn file() -> File {
        File::resolve_with(PAGE, &base(), |id| {
            assert_eq!(id, 45);
            Ok(reply(200, Some("application/json"), META))
        })
        .unwrap()
    }

    #[test]
    fn resolves_and_signs_with_injected_responses() {
        let file = file();
        assert_eq!(file.name(), "Clip.mp4");
        let url = file
            .sign_with(|| Ok(reply(200, None, r#"{"token":"t1","ex":"1700000000"}"#)))
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://c7.cdn.cr/storage/x/clip.mp4?n=Clip.mp4&token=t1&ex=1700000000"
        );
        assert_eq!(bunkr::expiry(&url), Some(1_700_000_000));
        assert!(file.media().query().is_none());
    }

    #[test]
    fn rejects_metadata_and_sign_error_pages() {
        for (status, kind, body) in [
            (
                200,
                Some("text/html"),
                "<html>Server under maintenance</html>",
            ),
            (503, Some("application/json"), META),
            (200, Some("application/json"), r#"{"error":"rate limited"}"#),
            (200, Some("application/json"), r#"{"success":false}"#),
            (200, Some("application/json"), "[]"),
            (200, None, "not json"),
        ] {
            let result = File::resolve_with(PAGE, &base(), |_| Ok(reply(status, kind, body)));
            assert_eq!(result.err(), Some(Error::Service), "{status} {body}");
            let signed = file().sign_with(|| Ok(reply(status, kind, body)));
            assert_eq!(signed.err(), Some(Error::Service), "{status} {body}");
        }
        for body in [
            r#"{"token":"a b","ex":1}"#,
            r#"{"token":"a","ex":"12x"}"#,
            r#"{"token":"a","ex":0}"#,
            r#"{"token":"a","ex":-1}"#,
            r#"{"token":7,"ex":1}"#,
        ] {
            assert!(
                file().sign_with(|| Ok(reply(200, None, body))).is_err(),
                "{body}"
            );
        }
        let transport = File::resolve_with(PAGE, &base(), |_| Err(io::ErrorKind::TimedOut.into()));
        assert_eq!(transport.err(), Some(Error::Service));
    }

    #[test]
    fn rejects_maintenance_media_metadata() {
        let meta = META.replace("clip.mp4", "maint.mp4");
        let result = File::resolve_with(PAGE, &base(), |_| Ok(reply(200, None, &meta)));
        assert_eq!(result.err(), Some(Error::NoMedia));
    }

    #[test]
    fn classifies_cdn_error_pages() {
        for (kind, body, failure) in [
            ("text/html; charset=utf-8", "<p>oops</p>", Failure::Html),
            (
                "TEXT/HTML",
                "<h1> Server under maintenance </h1>",
                Failure::Maintenance,
            ),
            (
                "text/html",
                "<div class=\"down_disabled\">overloaded</div>",
                Failure::Disabled,
            ),
            ("application/json", r#"{"error":"expired"}"#, Failure::Json),
            ("application/problem+json", "{}", Failure::Json),
            (
                "text/plain",
                "Media temporarily not available due to ongoing server maintenance.",
                Failure::Maintenance,
            ),
            ("application/xml", "<Error/>", Failure::Text),
        ] {
            let result = bunkr::check(reply(200, Some(kind), body));
            assert_eq!(result.err(), Some(failure), "{kind}");
        }
        for kind in [Some("video/mp4"), Some("application/octet-stream"), None] {
            let mut ok = bunkr::check(reply(206, kind, "data")).unwrap();
            let mut body = String::new();
            ok.body_mut().read_to_string(&mut body).unwrap();
            assert_eq!(body, "data");
        }
        let error = bunkr::check(reply(404, Some("text/html"), "gone")).unwrap();
        assert_eq!(error.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn expiry_and_maintenance_rules() {
        let url = |s: &str| Url::parse(s).unwrap();
        let signed = url("https://c1.cdn.cr/storage/a.mp4?token=t&ex=1000");
        assert!(!bunkr::stale(&signed, 600));
        assert!(bunkr::stale(&signed, 700));
        assert!(bunkr::stale(&signed, 2000));
        assert!(!bunkr::stale(
            &url("https://c1.cdn.cr/storage/a.mp4"),
            u64::MAX
        ));
        assert_eq!(bunkr::expiry(&url("https://c1.cdn.cr/a?ex=1&ex=2")), None);
        assert_eq!(bunkr::expiry(&url("https://c1.cdn.cr/a?ex=x")), None);
        for path in [
            "/maintenance-vid.mp4",
            "/v/maintenance-kek-bunkr.webm",
            "/x/MAINT.mp4",
        ] {
            assert!(bunkr::maintenance(&url(&format!(
                "https://c1.cdn.cr{path}"
            ))));
        }
        assert!(!bunkr::maintenance(&url("https://c1.cdn.cr/storage/a.mp4")));
    }

    #[test]
    fn recovers_names_and_detects_renewal_mismatch() {
        let url = |s: &str| Url::parse(s).unwrap();
        let signed = url("https://c7.cdn.cr/storage/x/a.mp4?n=Real%20Name.mp4&token=t&ex=9");
        assert_eq!(bunkr::name(&signed).as_deref(), Some("Real Name.mp4"));
        let bare = url("https://c7.cdn.cr/storage/x/b%20c.mp4");
        assert_eq!(bunkr::name(&bare).as_deref(), Some("b c.mp4"));
        let bad = url("https://c7.cdn.cr/storage/x/a.mp4?n=../x&n=y");
        assert_eq!(bunkr::name(&bad).as_deref(), Some("a.mp4"));
        assert_eq!(
            bunkr::name(&url("https://c7.cdn.cr/storage/x/page.html")),
            None
        );
        let moved = url("https://c9.cdn.cr/storage/x/a.mp4?n=Real%20Name.mp4&token=u&ex=10");
        assert!(bunkr::same_file(&signed, &moved));
        let other = url("https://c9.cdn.cr/storage/y/z.mp4?n=Other.mp4&token=u&ex=10");
        assert!(!bunkr::same_file(&signed, &other));
    }

    #[test]
    fn json_errors_classify_maintenance() {
        for (body, failure) in [
            (r#"{"error":"server maintenance"}"#, Failure::Maintenance),
            (r#"{"error":"nope"}"#, Failure::Json),
        ] {
            let error = bunkr::check(reply(200, Some("application/json"), body)).err();
            assert_eq!(error, Some(failure));
        }
    }
}
