use jd_form::headers::Headers;
use jd_form::redirect::Method;
use jd_form::replaybody::{Error, plan};
use url::Url;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn previous() -> Headers {
    let mut headers = Headers::default();
    headers.put("Content-Type", "application/x-www-form-urlencoded");
    headers.put("Content-Length", "99");
    headers.put("Transfer-Encoding", "chunked");
    headers.put("Accept", "*/*");
    headers
}

fn run(
    status: u16,
    target: &str,
    method: Method,
    body: Option<&[u8]>,
) -> Result<Result<jd_form::replaybody::Plan, Error>, url::ParseError> {
    let source = Url::parse("https://a.invalid/form")?;
    let target = Url::parse(target)?;
    Ok(plan(status, &source, &target, &previous(), method, body))
}

const A: &str = "https://a.invalid/form";
const B: &str = "https://b.invalid/form";

#[test]
fn found_and_see_other_discard_post_body() -> Outcome {
    for status in [302, 303] {
        let out = run(status, "https://a.invalid/next", Method::Post, Some(b"k=v"))??;
        assert_eq!(out.method, Method::Get);
        assert_eq!(out.body, None);
        assert!(!out.headers.contains("Content-Type"));
        assert!(!out.headers.contains("Content-Length"));
        assert!(!out.headers.contains("Transfer-Encoding"));
        assert_eq!(out.headers.get("Accept"), Some("*/*"));
    }
    Ok(())
}

#[test]
fn see_other_cross_origin_discards_body() -> Outcome {
    let out = run(303, B, Method::Post, Some(b"k=v"))??;
    assert_eq!(out.method, Method::Get);
    assert_eq!(out.body, None);
    Ok(())
}

#[test]
fn temporary_and_permanent_keep_same_origin_body() -> Outcome {
    for status in [307, 308] {
        let out = run(
            status,
            "https://a.invalid:443/other",
            Method::Post,
            Some(b"k=v"),
        )??;
        assert_eq!(out.method, Method::Post);
        assert_eq!(out.body.as_deref(), Some(&b"k=v"[..]));
        assert_eq!(out.headers.get("Content-Length"), Some("3"));
        assert!(!out.headers.contains("Transfer-Encoding"));
        assert_eq!(
            out.headers.get("Content-Type"),
            Some("application/x-www-form-urlencoded")
        );
    }
    Ok(())
}

#[test]
fn empty_body_has_zero_length() -> Outcome {
    let out = run(307, A, Method::Post, Some(b""))??;
    assert_eq!(out.body.as_deref(), Some(&b""[..]));
    assert_eq!(out.headers.get("Content-Length"), Some("0"));
    Ok(())
}

#[test]
fn rejects_cross_origin_body_forwarding() -> Outcome {
    for status in [307, 308] {
        for target in [B, "https://a.invalid:8443/form"] {
            let result = run(status, target, Method::Post, Some(b"k=v"))?;
            assert_eq!(result, Err(Error::CrossOriginBody));
        }
    }
    Ok(())
}

#[test]
fn cross_origin_post_without_body_allowed() -> Outcome {
    let out = run(308, B, Method::Post, None)??;
    assert_eq!(out.method, Method::Post);
    assert_eq!(out.body, None);
    assert!(!out.headers.contains("Content-Length"));
    Ok(())
}

#[test]
fn rejects_https_downgrade() -> Outcome {
    for status in [302, 303, 307, 308] {
        let result = run(status, "http://a.invalid/form", Method::Post, Some(b"k=v"))?;
        assert_eq!(
            result,
            Err(Error::Forward(jd_form::forward::Error::Downgrade))
        );
    }
    Ok(())
}

#[test]
fn rejects_invalid_transitions() -> Outcome {
    for status in [200, 201, 304, 305, 400, 999] {
        let result = run(status, A, Method::Post, Some(b"k=v"))?;
        assert_eq!(result, Err(Error::InvalidTransition));
    }
    for method in [Method::Get, Method::Head] {
        for status in [302, 303, 307, 308] {
            let result = run(status, A, method, Some(b"k=v"))?;
            assert_eq!(result, Err(Error::InvalidTransition));
        }
    }
    Ok(())
}

#[test]
fn get_without_body_follows() -> Outcome {
    for status in [302, 303, 307, 308] {
        let out = run(status, B, Method::Get, None)??;
        assert_eq!(out.method, Method::Get);
        assert_eq!(out.body, None);
    }
    Ok(())
}

#[test]
fn error_displays() {
    let error: Box<dyn std::error::Error> = Box::new(Error::CrossOriginBody);
    assert_eq!(error.to_string(), "cross-origin request body forwarding");
}
