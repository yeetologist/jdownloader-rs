use super::*;
use http::{Response as HttpResponse, header};
use std::{collections::VecDeque, io::Cursor, path::PathBuf, sync::Mutex};

struct MockApi {
    gets: Mutex<VecDeque<(StatusCode, String)>>,
    posts: Mutex<VecDeque<(StatusCode, String)>>,
    downloads: Mutex<VecDeque<(StatusCode, &'static str, Vec<u8>)>>,
    pauses: Mutex<Vec<Duration>>,
}

impl MockApi {
    fn new() -> Self {
        Self {
            gets: Mutex::new(VecDeque::new()),
            posts: Mutex::new(VecDeque::new()),
            downloads: Mutex::new(VecDeque::new()),
            pauses: Mutex::new(Vec::new()),
        }
    }

    fn push_get(&self, status: StatusCode, body: &str) {
        self.gets
            .lock()
            .unwrap()
            .push_back((status, body.to_owned()));
    }

    fn push_post(&self, status: StatusCode, body: &str) {
        self.posts
            .lock()
            .unwrap()
            .push_back((status, body.to_owned()));
    }

    fn push_download(&self, status: StatusCode, ct: &'static str, body: &[u8]) {
        self.downloads
            .lock()
            .unwrap()
            .push_back((status, ct, body.to_vec()));
    }
}

impl Api for MockApi {
    fn get_xhr(&self, _url: &Url) -> io::Result<Response> {
        let (status, body) = self
            .gets
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected get"))?;
        Ok(HttpResponse::builder()
            .status(status)
            .body(Box::new(Cursor::new(body.into_bytes())) as Box<dyn Read + Send>)
            .unwrap())
    }

    fn post_json(&self, _url: &Url, _body: String, _referer: Option<&str>) -> io::Result<Response> {
        let (status, body) = self
            .posts
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected post"))?;
        Ok(HttpResponse::builder()
            .status(status)
            .body(Box::new(Cursor::new(body.into_bytes())) as Box<dyn Read + Send>)
            .unwrap())
    }

    fn download(&self, _url: &Url, _headers: &HeaderMap) -> io::Result<Response> {
        let (status, ct, body) = self
            .downloads
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected download"))?;
        Ok(HttpResponse::builder()
            .status(status)
            .header(header::CONTENT_TYPE, ct)
            .header(header::CONTENT_LENGTH, body.len())
            .body(Box::new(Cursor::new(body)) as Box<dyn Read + Send>)
            .unwrap())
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
fn url_parsing_aliases_case_sensitivity_and_hitfile_comparison() {
    assert!(is_file(&u("https://turbobit.net/AbCdEf123456.html")));
    assert!(is_file(&u(
        "https://www.turbo.to/AbCdEf123456/demo.zip.html"
    )));
    assert!(is_file(&u("https://turb.cc/download/free/abcdef123456")));
    assert!(is_file(&u(
        "https://turbobit.net/download/redirect/Tok123/abcdef123456"
    )));
    assert!(is_folder(&u("https://turbobit.net/download/folder/12345")));
    assert!(is_folder(&u("https://www.trbt.cc/download/folder/12345")));

    assert_ne!(
        link_id(&u("https://turbobit.net/AbCdEf123456.html")),
        link_id(&u("https://turbobit.net/abcdef123456.html"))
    );
    assert_eq!(
        link_id(&u("https://www.turbo.to/AbCdEf123456/demo.zip.html")).as_deref(),
        Some("turbobit.net://AbCdEf123456")
    );
    assert_eq!(
        canonical(&u("https://turbobit.ru/AbCdEf123456.html"))
            .unwrap()
            .as_str(),
        "https://turbobit.net/AbCdEf123456.html"
    );

    assert!(!is_supported(&u("http://turbobit.net/AbCdEf123456.html")));
    assert!(!is_supported(&u("https://turbobit.net/AbCdEf123456")));
    assert!(!is_supported(&u(
        "https://turbobit.net.evil.test/AbCdEf123456.html"
    )));
    assert!(!is_supported(&u("https://hitfile.net/AbCdEf123456")));

    let synth_no_html = Config {
        host: "example-tb.test",
        domains: &["example-tb.test"],
        dead_domains: &[],
        needs_html_ending: false,
        min_pre_download_wait_secs: 38,
        fallback_wait_secs: 600,
        loopback_var: "JD_SYNTH_TB_PORT",
    };
    assert_eq!(
        link_id_with(&synth_no_html, &u("https://example-tb.test/AbCdEf123456")).as_deref(),
        Some("example-tb.test://AbCdEf123456")
    );
    assert!(parse_with(&synth_no_html, &u("https://example-tb.test/login")).is_none());
}

#[test]
fn matches_recorded_java_turbobit_cases() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/javafirst-api.txt");
    let raw = std::fs::read_to_string(path).unwrap();
    let lines: Vec<&str> = raw
        .lines()
        .filter_map(|l| l.strip_prefix("TurbobitCases "))
        .collect();
    assert_ne!(lines, [] as [&str; 0]);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("policy turbobit.wait=60 html_end=true sim=1"))
    );
    assert_eq!(
        extract_md5(&u(
            "https://dl.turbobit.net/f?md5=0123456789abcdef0123456789abcdef&x=1"
        ))
        .as_deref(),
        Some("0123456789abcdef0123456789abcdef")
    );
    assert_eq!(parse_human_size("4 KB"), Some(4000));

    let h = HeaderMap::new();
    assert_eq!(
        parse_v2_json(
            StatusCode::BAD_REQUEST,
            &h,
            r#"{"error_name":"file_is_not_available_for_download","data":[]}"#
        ),
        Err(Error::Missing)
    );
    assert_eq!(
        parse_v2_json(
            StatusCode::BAD_REQUEST,
            &h,
            r#"{"error_name":"invalid_captcha","data":[]}"#
        ),
        Err(Error::Captcha)
    );
    assert_eq!(
        parse_v2_json(
            StatusCode::BAD_REQUEST,
            &h,
            r#"{"message":"File size is greater than allowed"}"#
        ),
        Err(Error::Premium)
    );
}

#[test]
fn resolve_surfaces_captcha_ip_ban_premium_and_renews_direct_url() {
    let cancel = CancelToken::default();

    let api_cap = MockApi::new();
    api_cap.push_post(
        StatusCode::OK,
        r#"{"file":{"id":"AbCdEf123456","name":"demo.bin","size":5},"premiumOnlyDownload":false,"freeDownloadSize":1000}"#,
    );
    api_cap.push_post(StatusCode::OK, "{}");
    api_cap.push_get(
        StatusCode::OK,
        r#"{"driver":"turnstile","index":1,"publicKey":"pk"}"#,
    );
    assert_eq!(
        File::resolve_with(
            &TURBOBIT,
            &api_cap,
            &u("https://turbobit.net/AbCdEf123456.html"),
            &cancel
        )
        .unwrap_err(),
        Error::Captcha
    );

    let api_ban = MockApi::new();
    api_ban.push_post(
        StatusCode::OK,
        r#"{"file":{"id":"AbCdEf123456","name":"demo.bin","size":5},"premiumOnlyDownload":false,"freeDownloadSize":1000}"#,
    );
    api_ban.push_post(StatusCode::OK, r#"{"ipBan":{"delay":420}}"#);
    assert_eq!(
        File::resolve_with(
            &TURBOBIT,
            &api_ban,
            &u("https://turbobit.net/AbCdEf123456.html"),
            &cancel
        )
        .unwrap_err(),
        Error::RateLimited(420)
    );

    let api_prem = MockApi::new();
    api_prem.push_post(
        StatusCode::OK,
        r#"{"file":{"id":"AbCdEf123456","name":"big.bin","size":5000},"premiumOnlyDownload":false,"freeDownloadSize":1000}"#,
    );
    assert_eq!(
        File::resolve_with(
            &TURBOBIT,
            &api_prem,
            &u("https://turbobit.net/AbCdEf123456.html"),
            &cancel
        )
        .unwrap_err(),
        Error::Premium
    );

    let api_ok = MockApi::new();
    api_ok.push_post(
        StatusCode::OK,
        r#"{"file":{"id":"AbCdEf123456","name":"demo.bin","size":5},"premiumOnlyDownload":false,"freeDownloadSize":1000}"#,
    );
    api_ok.push_post(
        StatusCode::OK,
        r#"{"downloadUrl":"https://dl1.turbobit.net/tmp/1?md5=0123456789abcdef0123456789abcdef"}"#,
    );
    api_ok.push_download(StatusCode::FORBIDDEN, "text/html", b"expired");
    api_ok.push_post(
        StatusCode::OK,
        r#"{"downloadUrl":"https://dl1.turbobit.net/tmp/2?md5=0123456789abcdef0123456789abcdef"}"#,
    );
    api_ok.push_download(StatusCode::OK, "application/octet-stream", b"world");

    let file = File::resolve_with(
        &TURBOBIT,
        &api_ok,
        &u("https://turbobit.net/AbCdEf123456.html"),
        &cancel,
    )
    .unwrap();
    assert_eq!(file.name(), "demo.bin");
    assert_eq!(file.size(), Some(5));
    assert_eq!(file.md5(), Some("0123456789abcdef0123456789abcdef"));
    assert_eq!(file.max_chunks(8), 1);

    let mut resp = file.get_with(&api_ok, &HeaderMap::new(), &cancel).unwrap();
    let mut bytes = Vec::new();
    resp.body_mut().read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"world");
}

#[test]
fn folder_crawl_handles_nested_subfolders_and_partial_failures() {
    let api = MockApi::new();
    api.push_get(
        StatusCode::OK,
        r#"{"total":1,"records":3,"userdata":{"path":[{"name":"Root"}]},"rows":[
            {"id":"AbCdEf123456","cell":["1","f","<a target='_blank' href='/AbCdEf123456.html'>one.bin</a>","4 KB"]},
            {"id":"200","cell":["2","d","SubOk",""]},
            {"id":"300","cell":["3","d","SubMissing",""]}
        ]}"#,
    );
    api.push_get(
        StatusCode::OK,
        r#"{"total":1,"records":1,"userdata":{"path":[{"name":"SubOk"}]},"rows":[
            {"id":"XyZ987654321","cell":["1","f","<a target='_blank' href='/XyZ987654321.html'>two.bin</a>","2 MB"]}
        ]}"#,
    );
    api.push_get(StatusCode::NOT_FOUND, "{}");

    let crawl = collect_with(
        &TURBOBIT,
        &api,
        &u("https://turbobit.net/download/folder/100"),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(crawl.entries.len(), 2);
    assert_eq!(crawl.entries[0].folder, vec!["Root"]);
    assert_eq!(crawl.entries[0].estimated_size, Some(4000));
    assert_eq!(crawl.entries[1].folder, vec!["Root", "SubOk"]);
    assert_eq!(crawl.entries[1].estimated_size, Some(2_000_000));
    assert_eq!(crawl.failures.len(), 1);
    assert_eq!(crawl.failures[0].error, Error::Missing);
}

#[test]
fn hitfile_api_and_folder_identity() {
    let url = u("https://m.hitfile.net/AbCdEf123456");
    let config = site(&url).unwrap();
    assert!(is_extra_file(&url));
    assert!(!is_extra_file(&u("https://hitfile.net/login2")));
    assert!(!is_extra_file(&u("https://hitfile.net/AbCdEf123456.html")));
    assert_eq!(site_host(&url), Some("hitfile.net"));
    assert_eq!(link_id(&url).as_deref(), Some("hitfile.net://AbCdEf123456"));
    assert_eq!(
        canonical(&url).unwrap().as_str(),
        "https://hitfile.net/AbCdEf123456"
    );
    assert_eq!(
        config.v2_url("/").unwrap().host_str(),
        Some("app.hitfile.net")
    );
    assert_eq!(config.min_pre_download_wait_secs, 38);
    let api = MockApi::new();
    let cancel = CancelToken::default();
    api.push_post(StatusCode::OK,r#"{"file":{"id":"AbCdEf123456","name":"demo.bin","size":5},"premiumOnlyDownload":false,"freeDownloadSize":1000}"#);
    api.push_post(
        StatusCode::OK,
        r#"{"downloadUrl":"https://dl1.hitfile.net/tmp/1"}"#,
    );
    let file = File::resolve_with(config, &api, &url, &cancel).unwrap();
    assert_eq!(file.name(), "demo.bin");
    assert_eq!(file.max_chunks(4), 1);
    let folder = u("https://hitfile.net/download/folder/100");
    assert!(is_extra_folder(&folder));
    api.push_get(StatusCode::OK,r#"{"total":1,"records":1,"userdata":{"path":[{"name":"Root"}]},"rows":[{"id":"AbCdEf123456","cell":["1","f","<a href='/AbCdEf123456'>one.bin</a>","4 KB"]}]}"#);
    let crawl = collect_with(config, &api, &folder, &cancel).unwrap();
    assert_eq!(crawl.entries[0].stored, canonical(&url).unwrap());
}
