use super::{
    Error, File, canonical, content_url, is_container, is_file, link_id, net::Api, page, parse,
    url_filename,
};
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, StatusCode};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{
    collections::VecDeque,
    io::{self, Cursor},
    sync::Mutex,
    time::Duration,
};

type Reply = (StatusCode, Vec<(&'static str, &'static str)>, Vec<u8>);

struct MockApi {
    replies: Mutex<VecDeque<Reply>>,
    seen: Mutex<Vec<(String, Option<String>)>>,
    waits: Mutex<Vec<Duration>>,
}

impl MockApi {
    fn new(replies: Vec<Reply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            seen: Mutex::new(Vec::new()),
            waits: Mutex::new(Vec::new()),
        }
    }

    fn html(status: StatusCode, body: &str) -> Reply {
        (
            status,
            vec![("content-type", "text/html; charset=utf-8")],
            body.as_bytes().to_vec(),
        )
    }

    fn json(body: &str) -> Reply {
        (
            StatusCode::OK,
            vec![("content-type", "application/json")],
            body.as_bytes().to_vec(),
        )
    }
}

impl Api for MockApi {
    fn get(
        &self,
        url: &Url,
        _headers: &HeaderMap,
        _cookie: Option<HeaderValue>,
        referer: Option<&str>,
    ) -> io::Result<Response> {
        let referer = referer.map(str::to_owned);
        self.seen
            .lock()
            .unwrap()
            .push((url.as_str().to_owned(), referer));
        let (status, hdrs, body) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("mock reply exhausted");
        let mut builder = http::Response::builder().status(status);
        for (k, v) in hdrs {
            builder = builder.header(k, v);
        }
        Ok(builder
            .body(Box::new(Cursor::new(body)) as Box<dyn io::Read + Send>)
            .unwrap())
    }

    fn pause(&self, wait: Duration, cancel: &CancelToken) -> Result<(), Error> {
        self.waits.lock().unwrap().push(wait);
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

const FID_HEX: &str = "0123456789abcdef0123456789abcdef";
const FID_NUM: &str = "987654321";

#[test]
fn parses_public_file_forms_aliases_and_strips_tracking() {
    let variants = [
        format!("https://rapidgator.net/file/{FID_HEX}"),
        format!("http://rapidgator.net/file/{FID_HEX}/"),
        format!("https://www.rapidgator.net/file/{FID_HEX}/Sample_File.zip.html"),
        format!(
            "https://rapidgator.asia/file/{FID_HEX}/Other%20Name.bin.html?referer=https://evil.test/steal&utm_source=abc#frag"
        ),
        format!("https://rg.to/file/{FID_HEX}?ref=42&r=tracker"),
        format!(
            "https://www.rg.to/file/{FID_HEX}/archive.7z.html?referer=http://127.0.0.1:9999/secret"
        ),
    ];
    for raw in &variants {
        let url = Url::parse(raw).unwrap();
        assert!(is_file(&url), "{raw}");
        assert!(!is_container(&url), "{raw}");
        assert_eq!(
            link_id(&url).as_deref(),
            Some("rapidgator.net://0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            content_url(&url).unwrap().as_str(),
            format!("https://rapidgator.net/file/{FID_HEX}")
        );
        let canon = canonical(&url).unwrap();
        assert_eq!(canon.scheme(), "https");
        assert_eq!(canon.host_str(), Some("rapidgator.net"));
        assert!(canon.query().is_none(), "{raw}");
        assert!(canon.fragment().is_none(), "{raw}");
    }

    let with_name = Url::parse(&format!(
        "https://rapidgator.asia/file/{FID_HEX}/My%20Demo%20Archive.zip.html?referer=https://evil.test/"
    ))
    .unwrap();
    assert_eq!(
        url_filename(&with_name).as_deref(),
        Some("My Demo Archive.zip")
    );

    let numeric = Url::parse(&format!("https://rg.to/file/{FID_NUM}/clip.mp4.html")).unwrap();
    assert!(is_file(&numeric));
    assert_eq!(
        link_id(&numeric).as_deref(),
        Some("rapidgator.net://987654321")
    );
    assert_eq!(url_filename(&numeric).as_deref(), Some("clip.mp4"));
}

#[test]
fn rejects_invalid_lookalike_and_unsupported_routes() {
    let bad = [
        "https://rapidgator.net/folder/12345/demo.html",
        "https://rapidgator.net/article/premium",
        "https://rapidgator.net/file/",
        "https://rapidgator.net/file/shortid",
        "https://rapidgator.net/file/0123456789abcdef0123456789abcdef/not_html",
        "https://rapidgator.net/file/0123456789abcdef0123456789abcdef/a/b.html",
        "https://rapidgator.net.evil.test/file/0123456789abcdef0123456789abcdef",
        "https://user@rapidgator.net/file/0123456789abcdef0123456789abcdef",
        "https://rapidgator.net:8443/file/0123456789abcdef0123456789abcdef",
        "ftp://rapidgator.net/file/0123456789abcdef0123456789abcdef",
    ];
    for raw in bad {
        let url = Url::parse(raw).unwrap();
        assert!(!is_file(&url), "{raw}");
        assert!(parse(&url).is_none(), "{raw}");
        assert!(link_id(&url).is_none(), "{raw}");
    }
}

#[test]
fn parses_java_kibi_file_sizes_and_html_metadata() {
    assert_eq!(page::parse_file_size("1024 B"), Some(1024));
    assert_eq!(page::parse_file_size("2.5 KB"), Some(2560));
    assert_eq!(page::parse_file_size("10.50 MB"), Some(11_010_048));
    assert_eq!(page::parse_file_size("1.5 GB"), Some(1_610_612_736));
    assert_eq!(page::parse_file_size("2 TB"), Some(2 * 1024_u64.pow(4)));

    let html = r#"
        <html><head><title>Download file Fallback_Name.bin</title></head>
        <body>
        <form action="/auth/login"><input type="password" name="LoginForm[password]"></form>
        <p><strong>Downloading :</strong> <a href="">Synth &amp; Demo.zip</a></p>
        <p>File size: <strong>12.5 MB</strong></p>
        <div>MD5: 0123456789ABCDEF0123456789ABCDEF</div>
        </body></html>
    "#;
    let meta = page::extract_meta(html);
    assert_eq!(meta.name.as_deref(), Some("Synth & Demo.zip"));
    assert_eq!(meta.size, Some(13_107_200));
    assert_eq!(
        meta.md5.as_deref(),
        Some("0123456789abcdef0123456789abcdef")
    );
    let url = Url::parse(&format!("https://rapidgator.net/file/{FID_HEX}")).unwrap();
    assert_eq!(
        page::classify_error(200, &url, &HeaderMap::new(), html, FID_HEX, true),
        None
    );
}

#[test]
fn classifies_removed_password_account_premium_limit_and_range_errors() {
    let url = Url::parse(&format!("https://rapidgator.net/file/{FID_HEX}")).unwrap();
    let other_url = Url::parse("https://rapidgator.net/").unwrap();
    let login_url = Url::parse("https://rapidgator.net/site/PleaseLogin").unwrap();
    let empty = HeaderMap::new();

    assert_eq!(
        page::classify_error(404, &url, &empty, "", FID_HEX, true),
        Some(Error::Missing)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "<h1>404 File not found</h1>",
            FID_HEX,
            true
        ),
        Some(Error::Missing)
    );
    assert_eq!(
        page::classify_error(200, &other_url, &empty, "<html>home</html>", FID_HEX, true),
        Some(Error::Missing)
    );
    assert_eq!(
        page::classify_error(200, &login_url, &empty, "<html>login</html>", FID_HEX, true),
        Some(Error::AccountRequired)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            r#"<div>The files of this publisher "Creator" can be downloaded only by subscribers.</div>"#,
            FID_HEX,
            true
        ),
        Some(Error::AccountRequired)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            r#"<a href="/wallet/BuyFile/id/1">Buy for 9.99 USD</a>"#,
            FID_HEX,
            true
        ),
        Some(Error::AccountRequired)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "<div>This file can be downloaded by premium only</div>",
            FID_HEX,
            true
        ),
        Some(Error::PremiumOnly)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "'You can download files up to 500 MB in free mode<",
            FID_HEX,
            true
        ),
        Some(Error::PremiumOnly)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "<form id=\"DownloadPasswordForm\"><input name=\"file_password\"></form>",
            FID_HEX,
            true
        ),
        Some(Error::Password)
    );
}

#[test]
fn classifies_rate_limit_storage_and_json_range_errors() {
    let url = Url::parse(&format!("https://rapidgator.net/file/{FID_HEX}")).unwrap();
    let empty = HeaderMap::new();
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "<div>Delay between downloads must be not less than 45 min<",
            FID_HEX,
            true
        ),
        Some(Error::RateLimited(2700))
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "<div>You can`t download more than 1 file at a time in free mode.</div>",
            FID_HEX,
            true
        ),
        Some(Error::RateLimited(300))
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            "<div>You have reached your hourly downloads limit.</div>",
            FID_HEX,
            true
        ),
        Some(Error::RateLimited(3600))
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            r#"<div id="exceeded_storage">Your storage space is full.</div>"#,
            FID_HEX,
            true
        ),
        Some(Error::Unavailable(3600))
    );
    assert_eq!(
        page::classify_error(
            500,
            &url,
            &empty,
            r#"{"error":"Unexpected range request","success":false}"#,
            FID_HEX,
            false
        ),
        Some(Error::RangeRejected)
    );
    assert_eq!(
        page::classify_error(
            200,
            &url,
            &empty,
            r#"{"error":"Denied by IP","success":false}"#,
            FID_HEX,
            false
        ),
        Some(Error::RateLimited(7200))
    );
}

#[test]
fn free_timer_surfaces_captcha_and_never_forwards_query_referer() {
    let page_html = r#"
        <html><body>
        <strong>Downloading :</strong> <a href="">demo.bin</a>
        File size: <strong>1 MB</strong>
        <script>
        var startTimerUrl = '/download/AjaxStartTimer';
        var fid = 4242;
        var secs = 5;
        </script>
        </body></html>
    "#;
    let captcha_html = r#"
        <html><body>
        <form id="captchaform"><div class="cf-turnstile" data-sitekey="synth"></div></form>
        </body></html>
    "#;
    let api = MockApi::new(vec![
        MockApi::html(StatusCode::OK, page_html),
        MockApi::json(r#"{"state":"started","sid":"sess99"}"#),
        MockApi::json(r#"{"state":"done"}"#),
        MockApi::html(StatusCode::OK, captcha_html),
    ]);
    let input = Url::parse(&format!(
        "https://rg.to/file/{FID_HEX}/demo.bin.html?referer=https://evil.example/leak"
    ))
    .unwrap();
    let err = File::open(&api, &input, &CancelToken::default()).unwrap_err();
    assert_eq!(err, Error::Captcha);
    let seen = api.seen.lock().unwrap();
    assert_eq!(seen.len(), 4);
    assert_eq!(seen[0].0, format!("https://rapidgator.net/file/{FID_HEX}"));
    assert_eq!(seen[0].1, None);
    for (req_url, req_ref) in seen.iter() {
        assert!(!req_url.contains("evil.example"), "{req_url}");
        assert!(
            req_ref
                .as_deref()
                .is_none_or(|r| !r.contains("evil.example")),
            "{req_ref:?}"
        );
    }
    assert_eq!(
        api.waits.lock().unwrap().as_slice(),
        &[Duration::from_secs(6)]
    );
}

#[test]
fn free_timer_without_captcha_resolves_and_rejects_html_error_on_media() {
    let page_html = r#"
        <html><body>
        <strong>Downloading :</strong> <a href="">payload.bin</a>
        File size: <strong>2 KB</strong>
        <div>MD5: d41d8cd98f00b204e9800998ecf8427e</div>
        <script>
        var startTimerUrl = '/download/AjaxStartTimer';
        var fid = 77;
        var secs = 0;
        </script>
        </body></html>
    "#;
    let ready_html = r"
        <html><body><script>
        var url = 'http://pr12.rapidgator.net//?r=download/index&session_id=abc123XYZ';
        </script></body></html>
    ";
    let api = MockApi::new(vec![
        MockApi::html(StatusCode::OK, page_html),
        MockApi::json(r#"{"state":"started","sid":"s1"}"#),
        MockApi::json(r#"{"state":"done"}"#),
        MockApi::html(StatusCode::OK, ready_html),
        MockApi::html(
            StatusCode::OK,
            "<div>You have reached your daily downloads limit</div>",
        ),
    ]);
    let input = Url::parse(&format!("https://rapidgator.net/file/{FID_HEX}")).unwrap();
    let file = File::open(&api, &input, &CancelToken::default()).unwrap();
    assert_eq!(file.name(), Some("payload.bin"));
    assert_eq!(file.size(), Some(2048));
    assert!(!file.size_exact());
    assert_eq!(file.md5(), Some("d41d8cd98f00b204e9800998ecf8427e"));
    assert_eq!(file.max_chunks(8), 1);

    let err = file.get_with(&api, &HeaderMap::new()).err().unwrap();
    let typed = err.get_ref().and_then(|e| e.downcast_ref::<Error>());
    assert_eq!(typed, Some(&Error::RateLimited(3600)));
}

#[test]
fn hotlink_response_reports_exact_size_and_downloads_bytes() {
    let payload = b"synthetic rapidgator hotlink bytes".to_vec();
    let api = MockApi::new(vec![
        (
            StatusCode::OK,
            vec![
                ("content-type", "application/octet-stream"),
                ("content-disposition", "attachment; filename=\"exact.bin\""),
                ("content-length", "34"),
            ],
            payload.clone(),
        ),
        (
            StatusCode::OK,
            vec![
                ("content-type", "application/octet-stream"),
                ("content-length", "34"),
            ],
            payload.clone(),
        ),
    ]);
    let input = Url::parse(&format!("https://rapidgator.net/file/{FID_HEX}")).unwrap();
    let file = File::open(&api, &input, &CancelToken::default()).unwrap();
    assert_eq!(file.name(), Some("exact.bin"));
    assert_eq!(file.size(), Some(34));
    assert!(file.size_exact());

    let mut resp = file.get_with(&api, &HeaderMap::new()).unwrap();
    let mut got = Vec::new();
    io::Read::read_to_end(resp.body_mut(), &mut got).unwrap();
    assert_eq!(got, payload);
}
