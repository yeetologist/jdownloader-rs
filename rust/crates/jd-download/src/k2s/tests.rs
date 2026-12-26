use super::*;
use http::{Response as HttpResponse, header};
use std::{collections::VecDeque, io::Cursor, path::PathBuf, sync::Mutex};

type MockPost = (StatusCode, Vec<(&'static str, &'static str)>, String);

struct MockApi {
    posts: Mutex<VecDeque<MockPost>>,
    downloads: Mutex<VecDeque<(StatusCode, &'static str, Vec<u8>)>>,
    pauses: Mutex<Vec<Duration>>,
}

impl MockApi {
    fn new() -> Self {
        Self {
            posts: Mutex::new(VecDeque::new()),
            downloads: Mutex::new(VecDeque::new()),
            pauses: Mutex::new(Vec::new()),
        }
    }

    fn push_post(&self, status: StatusCode, body: &str) {
        self.posts
            .lock()
            .unwrap()
            .push_back((status, Vec::new(), body.to_owned()));
    }

    fn push_post_with_headers(
        &self,
        status: StatusCode,
        headers: Vec<(&'static str, &'static str)>,
        body: &str,
    ) {
        self.posts
            .lock()
            .unwrap()
            .push_back((status, headers, body.to_owned()));
    }

    fn push_download(&self, status: StatusCode, ct: &'static str, body: &[u8]) {
        self.downloads
            .lock()
            .unwrap()
            .push_back((status, ct, body.to_vec()));
    }
}

impl Api for MockApi {
    fn post_json(&self, _url: &Url, _body: String) -> io::Result<Response> {
        let (status, headers, body) = self
            .posts
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected post"))?;
        let mut builder = HttpResponse::builder().status(status);
        for (k, v) in headers {
            builder = builder.header(k, v);
        }
        let resp = builder
            .body(Box::new(Cursor::new(body.into_bytes())) as Box<dyn Read + Send>)
            .unwrap();
        Ok(resp)
    }

    fn download(&self, _url: &Url, _headers: &HeaderMap) -> io::Result<Response> {
        let (status, ct, body) = self
            .downloads
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected download"))?;
        let resp = HttpResponse::builder()
            .status(status)
            .header(header::CONTENT_TYPE, ct)
            .body(Box::new(Cursor::new(body)) as Box<dyn Read + Send>)
            .unwrap();
        Ok(resp)
    }

    fn pause(&self, wait: Duration, cancel: &CancelToken) -> bool {
        self.pauses.lock().unwrap().push(wait);
        !cancel.is_cancelled()
    }
}

fn u(raw: &str) -> Url {
    Url::parse(raw).unwrap()
}

#[test]
fn url_parsing_aliases_and_id_normalization() {
    assert!(is_file(&u("https://k2s.cc/file/aaa1111111111")));
    assert!(is_file(&u(
        "https://keep2share.cc/f/AAA1111111111/demo.bin"
    )));
    assert!(is_file(&u(
        "https://www.k2share.cc/preview/info/Spec-Id_123456?site=ref.test"
    )));
    assert!(is_folder(&u("https://keep2.cc/folder/FOLD111111111")));
    assert!(is_folder(&u("https://keep2s.cc/folder/info/fold111111111")));

    assert_eq!(
        link_id(&u("https://keep2share.cc/f/AAA1111111111/demo.bin")).as_deref(),
        Some("k2s.cc://aaa1111111111")
    );
    assert_eq!(
        link_id(&u("https://k2s.cc/file/aaa1111111111")).as_deref(),
        Some("k2s.cc://aaa1111111111")
    );
    assert_eq!(
        link_id(&u("https://k2s.cc/file/Spec-Id_123456")).as_deref(),
        Some("k2s.cc://Spec-Id_123456")
    );
    assert_eq!(
        link_id(&u("https://keep2.cc/folder/FOLD111111111")).as_deref(),
        Some("k2s.cc://folder/fold111111111")
    );
    assert_eq!(
        canonical(&u(
            "https://keep2.cc/f/AAA1111111111/demo.bin?site=ref.test"
        ))
        .unwrap()
        .as_str(),
        "https://k2s.cc/file/aaa1111111111"
    );

    assert!(!is_supported(&u("http://k2s.cc/file/aaa1111111111")));
    assert!(!is_supported(&u("https://k2s.cc/file/short12")));
    assert!(!is_supported(&u(
        "https://k2s.cc.evil.test/file/aaa1111111111"
    )));
    assert!(!is_supported(&u("https://a.b.k2s.cc/file/aaa1111111111")));
    assert!(!is_supported(&u("https://user@k2s.cc/file/aaa1111111111")));
    assert!(!is_supported(&u("https://k2s.cc:8443/file/aaa1111111111")));
    assert!(!is_supported(&u("https://fileboom.me/file/aaa1111111111")));
    assert!(!is_supported(&u("https://tezfiles.com/file/aaa1111111111")));
}

#[test]
fn reusable_config_supports_distinct_api_domain_without_enabling_it() {
    const SYNTH_DOMAINS: [&str; 2] = ["example-k2s.test", "ek2s.test"];
    const SYNTH: Config = Config {
        host: "example-k2s.test",
        api_domain: "ek2s.test",
        domains: &SYNTH_DOMAINS,
        dead_domains: &[],
        enforces_https: true,
        loopback_var: "JD_SYNTH_K2S_PORT",
    };
    assert_eq!(
        link_id_with(&SYNTH, &u("https://ek2s.test/f/AAA1111111111")).as_deref(),
        Some("example-k2s.test://aaa1111111111")
    );
    assert_eq!(
        SYNTH.api_url("/getfilesinfo").unwrap().as_str(),
        "https://ek2s.test/api/v2/getfilesinfo"
    );
}

#[test]
fn matches_recorded_java_k2s_cases() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/javafirst-api.txt");
    let raw = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = raw
        .lines()
        .filter_map(|l| l.strip_prefix("K2sCases "))
        .collect();
    assert_ne!(lines, [] as [&str; 0]);
    assert!(lines.iter().any(|l| l.contains("policy k2s.api=k2s.cc") && l.contains("chunks=1 sim=1 https=true")));
    assert_eq!(fix_content_id("AAA1111111111"), "aaa1111111111");
    assert_eq!(fix_content_id("Spec-Id_123456"), "Spec-Id_123456");

    let h = HeaderMap::new();
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":1}"#
        ),
        Err(Error::RateLimited(900))
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":2}"#
        ),
        Err(Error::RateLimited(3600))
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":3}"#
        ),
        Err(Error::Premium)
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":7}"#
        ),
        Err(Error::Premium)
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":8}"#
        ),
        Err(Error::Private)
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":20}"#
        ),
        Err(Error::Missing)
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":31}"#
        ),
        Err(Error::Captcha)
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":42,"errors":[{"code":5,"timeRemaining":"120.000000"}]}"#
        ),
        Err(Error::RateLimited(120))
    );
    assert_eq!(
        parse_api_json(
            StatusCode::NOT_ACCEPTABLE,
            &h,
            r#"{"status":"error","code":406,"errorCode":42,"errors":[{"code":7}]}"#
        ),
        Err(Error::Premium)
    );
    assert_eq!(
        parse_api_json(StatusCode::TOO_MANY_REQUESTS, &h, "rate limited"),
        Err(Error::RateLimited(180))
    );
}

#[test]
fn check_and_resolve_with_wait_and_renewal() {
    let api = MockApi::new();
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"files":[{"id":"eee5555555555","requested_id":"Spec-Id_123456","name":"demo.bin","is_available":true,"is_folder":false,"size":5,"md5":"0123456789abcdef0123456789abcdef","access":"public"}]}"#,
    );
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"free_download_key":"k1","time_wait":15}"#,
    );
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"url":"https://dl1.k2s.cc/tmp/one"}"#,
    );
    api.push_download(StatusCode::UNAUTHORIZED, "text/plain", b"expired");
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"url":"https://dl1.k2s.cc/tmp/two"}"#,
    );
    api.push_download(StatusCode::OK, "application/octet-stream", b"hello");

    let cancel = CancelToken::default();
    let file = File::resolve_with(
        &KEEP2SHARE,
        &api,
        &u("https://k2s.cc/file/Spec-Id_123456"),
        &cancel,
    )
    .unwrap();
    assert_eq!(file.name(), "demo.bin");
    assert_eq!(file.size(), Some(5));
    assert_eq!(file.md5(), Some("0123456789abcdef0123456789abcdef"));
    assert_eq!(file.max_chunks(4), 1);
    assert_eq!(*api.pauses.lock().unwrap(), vec![Duration::from_secs(15)]);

    let mut resp = file.get_with(&api, &HeaderMap::new(), &cancel).unwrap();
    let mut bytes = Vec::new();
    resp.body_mut().read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"hello");
}

#[test]
fn long_wait_becomes_rate_limit_and_html_never_saved() {
    let api = MockApi::new();
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"files":[{"id":"aaa1111111111","name":"a.bin","is_available":true,"is_folder":false,"size":10,"access":"public"}]}"#,
    );
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"free_download_key":"k1","time_wait":300}"#,
    );
    let err = File::resolve_with(
        &KEEP2SHARE,
        &api,
        &u("https://k2s.cc/file/aaa1111111111"),
        &CancelToken::default(),
    )
    .err()
    .unwrap();
    assert_eq!(err, Error::RateLimited(300));
    assert!(api.pauses.lock().unwrap().is_empty());

    let api2 = MockApi::new();
    api2.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"files":[{"id":"aaa1111111111","name":"a.bin","is_available":true,"is_folder":false,"size":10,"access":"public"}]}"#,
    );
    api2.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"url":"https://dl1.k2s.cc/tmp/a"}"#,
    );
    api2.push_download(StatusCode::OK, "text/html", b"<html>error</html>");
    api2.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"url":"https://dl1.k2s.cc/tmp/b"}"#,
    );
    api2.push_download(
        StatusCode::GATEWAY_TIMEOUT,
        "text/html",
        b"Your current tariff doesn't allow to download more files",
    );
    let file = File::resolve_with(
        &KEEP2SHARE,
        &api2,
        &u("https://k2s.cc/file/aaa1111111111"),
        &CancelToken::default(),
    )
    .unwrap();
    let io_err = file
        .get_with(&api2, &HeaderMap::new(), &CancelToken::default())
        .err()
        .unwrap();
    assert_eq!(
        io_err.get_ref().and_then(|e| e.downcast_ref::<Error>()),
        Some(&Error::RateLimited(900))
    );
}

#[test]
fn folder_crawl_preserves_nested_paths_and_partial_failures() {
    let api = MockApi::new();
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"name":"Root","is_available":true,"is_folder":true,"files":[
            {"id":"aaa1111111111","name":"one.bin","is_available":true,"is_folder":false,"size":100,"access":"public"},
            {"id":"sub1111111111","name":"GoodSub","is_available":true,"is_folder":true},
            {"id":"bad1111111111","name":"LockedSub","is_available":true,"is_folder":true}
        ]}"#,
    );
    api.push_post(
        StatusCode::OK,
        r#"{"status":"success","code":200,"name":"GoodSub","is_available":true,"is_folder":true,"files":[
            {"id":"bbb2222222222","name":"two.bin","is_available":true,"is_folder":false,"size":200,"access":"premium"}
        ]}"#,
    );
    api.push_post(
        StatusCode::FORBIDDEN,
        r#"{"status":"error","code":403,"errorCode":10,"message":"Unauthorized"}"#,
    );
    let crawl = collect_with(
        &KEEP2SHARE,
        &api,
        &u("https://k2s.cc/folder/root111111111"),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(crawl.entries.len(), 2);
    assert_eq!(crawl.entries[0].folder, vec!["Root"]);
    assert_eq!(crawl.entries[1].folder, vec!["Root", "GoodSub"]);
    assert_eq!(crawl.entries[1].access, Access::Premium);
    assert_eq!(crawl.failures.len(), 1);
    assert_eq!(crawl.failures[0].error, Error::Private);

    let api_429 = MockApi::new();
    api_429.push_post_with_headers(
        StatusCode::TOO_MANY_REQUESTS,
        vec![("retry-after", "77")],
        "slow",
    );
    assert_eq!(
        check_with(
            &KEEP2SHARE,
            &api_429,
            &u("https://k2s.cc/file/aaa1111111111"),
            &CancelToken::default()
        ),
        Err(Error::RateLimited(77))
    );
}

#[test]
fn sibling_api_and_folder_identity() {
    for (alias, host, api_host) in [
        ("fboom.me", "fileboom.me", "fboom.me"),
        ("publish2.me", "tezfiles.com", "tezfiles.com"),
    ] {
        let url = u(&format!("https://{alias}/file/eee5555555555"));
        let config = site(&url).unwrap();
        assert_eq!(site_host(&url), Some(host));
        assert!(is_extra_file(&url));
        assert_eq!(canonical(&url).unwrap().host_str(), Some(host));
        assert_eq!(link_id(&url), Some(format!("{host}://eee5555555555")));
        assert_eq!(
            config.api_url("/geturl").unwrap().host_str(),
            Some(api_host)
        );
        assert_eq!(config.dead_domains, &[] as &[&str]);
        let api = MockApi::new();
        let cancel = CancelToken::default();
        api.push_post(StatusCode::OK,r#"{"status":"success","code":200,"files":[{"id":"eee5555555555","name":"demo.bin","is_available":true,"is_folder":false,"size":5,"access":"public"}]}"#);
        api.push_post(
            StatusCode::OK,
            &format!(r#"{{"status":"success","code":200,"url":"https://dl.{api_host}/one"}}"#),
        );
        let file = File::resolve_with(config, &api, &url, &cancel).unwrap();
        assert_eq!(file.name(), "demo.bin");
        assert_eq!(file.max_chunks(5), 1);
        let folder = u(&format!("https://{alias}/folder/root111111111"));
        assert!(is_extra_folder(&folder));
        api.push_post(StatusCode::OK,r#"{"status":"success","code":200,"name":"Root","is_available":true,"is_folder":true,"files":[{"id":"aaa1111111111","name":"one.bin","is_available":true,"is_folder":false,"size":100,"access":"public"}]}"#);
        let crawl = collect_with(config, &api, &folder, &cancel).unwrap();
        assert_eq!(crawl.entries[0].stored.host_str(), Some(host));
    }
}
