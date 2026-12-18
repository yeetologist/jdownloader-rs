use super::{net::Api, *};
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use std::{
    collections::HashMap,
    io::{self, Cursor},
    path::PathBuf,
    sync::Mutex,
};

const TOKEN: &str = "abababababababababababababababababababababababababababababababab";

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cyberfile")
}

fn media_bytes(len: usize) -> Vec<u8> {
    (0..len)
        .map(|k| u8::try_from((k * 31 + 7) % 251).unwrap_or(0))
        .collect()
}

struct Fixture {
    routes: Vec<Vec<String>>,
    log: Mutex<Vec<String>>,
}

impl Fixture {
    fn new() -> Self {
        let text = std::fs::read_to_string(dir().join("routes.txt")).unwrap();
        let routes = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .map(|l| l.split_whitespace().map(str::to_owned).collect())
            .collect();
        Self {
            routes,
            log: Mutex::new(Vec::new()),
        }
    }

    fn serve(
        &self,
        method: &str,
        url: &Url,
        body: Option<&str>,
        headers: &HeaderMap,
        cookie: Option<&HeaderValue>,
    ) -> Response {
        let mut params: HashMap<String, String> = url.query_pairs().into_owned().collect();
        if let Some(body) = body {
            params.extend(url::form_urlencoded::parse(body.as_bytes()).into_owned());
        }
        let cookies: HashMap<String, String> = cookie
            .and_then(|c| c.to_str().ok())
            .map(|c| {
                c.split(';')
                    .filter_map(|p| p.trim().split_once('='))
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        self.log.lock().unwrap().push(format!(
            "{method} {}{}",
            url.host_str().unwrap_or(""),
            url.path()
        ));
        'routes: for r in &self.routes {
            if r[0] != method || r[1] != url.path() {
                continue;
            }
            let arrow = r.iter().position(|t| t == "->").unwrap();
            for cond in &r[2..arrow] {
                let (kind, kv) = cond.split_once(':').unwrap();
                let (k, v) = kv.split_once('=').unwrap();
                let src = if kind == "q" { &params } else { &cookies };
                if src.get(k).map(String::as_str) != Some(v) {
                    continue 'routes;
                }
            }
            let status: u16 = r[arrow + 1].parse().unwrap();
            let mut builder = http::Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, r[arrow + 2].as_str());
            for extra in &r[arrow + 4..] {
                if let Some(c) = extra.strip_prefix("set-cookie:") {
                    builder = builder.header(header::SET_COOKIE, format!("{c}; path=/"));
                }
            }
            let target = &r[arrow + 3];
            let bytes = if let Some(loc) = target.strip_prefix("redirect:") {
                builder = builder.header(header::LOCATION, loc);
                Vec::new()
            } else if let Some(len) = target.strip_prefix("media:") {
                let all = media_bytes(len.parse().unwrap());
                match headers
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                {
                    Some(range) => {
                        let (s, e) = range.split_once('-').unwrap();
                        let start: usize = s.parse().unwrap();
                        let end = e
                            .parse::<usize>()
                            .unwrap_or(all.len() - 1)
                            .min(all.len() - 1);
                        builder = builder.status(206).header(
                            header::CONTENT_RANGE,
                            format!("bytes {start}-{end}/{}", all.len()),
                        );
                        all[start..=end].to_vec()
                    }
                    None => all,
                }
            } else {
                std::fs::read(dir().join(target)).unwrap()
            };
            let body: Box<dyn io::Read + Send> = Box::new(Cursor::new(bytes));
            return builder.body(body).unwrap();
        }
        http::Response::builder()
            .status(404)
            .body(Box::new(Cursor::new(Vec::new())) as Box<dyn io::Read + Send>)
            .unwrap()
    }
}

impl Api for Fixture {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        Ok(self.serve("GET", url, None, headers, cookie.as_ref()))
    }

    fn post(&self, url: &Url, body: String, cookie: Option<HeaderValue>) -> io::Result<Response> {
        Ok(self.serve("POST", url, Some(&body), &HeaderMap::new(), cookie.as_ref()))
    }

    fn pause(&self, _: std::time::Duration) {}
}

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

fn java_rows(kind: &str) -> Vec<String> {
    std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/javafirst-providers.txt"),
    )
    .unwrap()
    .lines()
    .filter_map(|l| l.strip_prefix(&format!("CyberfileCases {kind} ")))
    .map(str::to_owned)
    .collect()
}

fn field<'a>(row: &'a str, key: &str) -> Option<&'a str> {
    let start = row.find(&format!(" {key}="))? + key.len() + 2;
    let rest = &row[start..];
    let nested: &[&str] = match key {
        "check" => &[" last="],
        "last" => &[" offline="],
        "error" => &[" unanswered="],
        _ => &[],
    };
    if !nested.is_empty() {
        return Some(
            nested
                .iter()
                .filter_map(|m| rest.find(m))
                .min()
                .map_or(rest, |end| &rest[..end]),
        );
    }
    let end = [
        " name=",
        " size=",
        " path=",
        " pkg=",
        " fileId=",
        " pw=",
        " status=",
        " wait=",
        " msg=",
        " host=",
        " crawler=",
        " linkID=",
        " last=",
        " offline=",
        " trigger=",
        " continue=",
        " pwform=",
        " pwflow=",
        " unanswered=",
    ]
    .iter()
    .filter_map(|m| rest.find(m))
    .min()
    .unwrap_or(rest.len());
    Some(&rest[..end])
}

fn java_class(java: &str) -> String {
    if java == "none" {
        return "none".into();
    }
    let padded = format!(" {java}");
    let status = field(&padded, "status").unwrap_or("");
    let wait = field(&padded, "wait").unwrap_or("-1");
    match (java.split(' ').next().unwrap_or(""), status) {
        ("AccountRequiredException", _) => "private".into(),
        (_, "32") => "offline".into(),
        (_, "4096" | "16") => format!("limit:{wait}"),
        (_, "2048") => format!("unavailable:{wait}"),
        (_, "131072") => "fatal".into(),
        (_, "4194304") => "unsupported".into(),
        other => format!("{other:?}"),
    }
}

fn rust_class(error: Option<Error>) -> String {
    match error {
        None => "none".into(),
        Some(Error::Private) => "private".into(),
        Some(Error::Missing) => "offline".into(),
        Some(Error::RateLimited(s)) => format!("limit:{}", s * 1000),
        Some(Error::Unavailable(s)) => format!("unavailable:{}", s * 1000),
        Some(Error::Fatal) => "fatal".into(),
        Some(Error::Unsupported) => "unsupported".into(),
        Some(other) => format!("{other:?}"),
    }
}

#[test]
fn recognition_and_identity_match_java_patterns() {
    let rows = java_rows("pattern");
    assert!(rows.len() >= 20);
    for row in rows {
        let raw = row.split(' ').next().unwrap();
        let parsed = url(raw);
        let host = field(&row, "host") == Some("true");
        let crawler = field(&row, "crawler") == Some("true");
        assert_eq!(is_file(&parsed), host, "{row}");
        assert_eq!(is_collection(&parsed), crawler, "{row}");
        if host {
            assert_eq!(link_id(&parsed).as_deref(), field(&row, "linkID"), "{row}");
        }
    }
    assert_ne!(
        link_id(&url("https://cyberfile.me/AbCd")),
        link_id(&url("https://cyberfile.me/abcd"))
    );
    assert_eq!(
        link_id(&url(
            "https://cyberfile.su/folder/0123456789ABCDEF0123456789ABCDEF"
        )),
        link_id(&url(
            "https://www.cyberfile.me/folder/0123456789abcdef0123456789abcdef"
        ))
    );
    assert_eq!(
        canonical(&url("http://WWW.CYBERFILE.SU/AbCd/a%20b.bin"))
            .unwrap()
            .as_str(),
        "https://cyberfile.me/AbCd/a%20b.bin"
    );
    let policy = java_rows("policy").pop().unwrap();
    assert!(
        policy.contains("chunks=1")
            && policy.contains("resume=true")
            && policy.contains("domains=cyberfile.me,cyberfile.su")
    );
    assert_eq!(MAX_CHUNKS, 1);
    assert!(policy.ends_with("fallback=a b.bin"));
    assert_eq!(
        parse(&url("https://cyberfile.su/AbCd/a%20b.bin")),
        Some(Resource::File {
            id: "AbCd".into(),
            name: Some("a b.bin".into())
        })
    );
    assert_eq!(
        redact(&url("https://cyberfile.me/folder/123/x?sharekey=Key-1")),
        "cyberfile.me/folder/…"
    );
}

#[test]
fn linkcheck_matches_java_info_rows() {
    let api = Fixture::new();
    for row in java_rows("info") {
        let id = row.split(' ').next().unwrap();
        let got = file::check_with(
            &api,
            &url(&format!("https://cyberfile.me/{id}")),
            &CancelToken::default(),
        );
        if row.contains(" error=") {
            assert_eq!(
                rust_class(got.err()),
                java_class(field(&row, "error").unwrap()),
                "{row}"
            );
            continue;
        }
        let info = got.unwrap();
        let name = field(&row, "name")
            .unwrap()
            .trim_start_matches("[NewYetiShare] ");
        assert_eq!(info.name.as_deref(), Some(name), "{row}");
        let size: i64 = field(&row, "size").unwrap().parse().unwrap();
        assert_eq!(
            info.size.map_or(-1, |s| i64::try_from(s).unwrap()),
            size,
            "{row}"
        );
    }
}

#[test]
fn error_classification_matches_java_rows() {
    for row in java_rows("errors") {
        let path = row.split(' ').next().unwrap();
        let api = Fixture::new();
        let mut session = net::Session::new(&api, None);
        let page = session
            .page(
                net::Method::Get,
                &url(&format!("https://www.cyberfile.me{path}")),
            )
            .unwrap();
        let check = field(&row, "check").unwrap();
        assert_eq!(
            rust_class(page::classify(&page.url, &page.body)),
            java_class(check),
            "{row}"
        );
        let last = field(&row, "last").unwrap();
        assert_eq!(
            rust_class(Some(page::last_resort(&page.url, &page.body, page.html))),
            java_class(last),
            "{row}"
        );
    }
    for row in java_rows("code") {
        let (code, java) = row.split_once(' ').unwrap();
        assert_eq!(
            rust_class(page::status_error(code.parse().unwrap())),
            java_class(java),
            "{row}"
        );
    }
    for row in java_rows("page") {
        let id = row.split(' ').next().unwrap();
        let html = std::fs::read_to_string(dir().join(format!("page_{}.html", id.to_lowercase())))
            .unwrap();
        assert_eq!(
            page::captcha(&html).to_string(),
            field(&row, "captcha").unwrap(),
            "{row}"
        );
        assert_eq!(
            page::wait_seconds(&html).map_or_else(|| "null".into(), |s| s.to_string()),
            field(&row, "wait").unwrap(),
            "{row}"
        );
        assert_eq!(page::internal_id(&html), field(&row, "fileId"), "{row}");
    }
}

#[test]
fn download_resolution_matches_java_continue_links() {
    let api = Fixture::new();
    let mut book = Passwords::default();
    for row in java_rows("download") {
        let id = row.split(' ').next().unwrap();
        let source = url(&format!("https://cyberfile.me/{id}"));
        if row.contains("pwflow=wrong:false,s3cret:true") {
            assert_eq!(
                File::open(&api, &source, &book, &CancelToken::default()).unwrap_err(),
                Error::Password
            );
            book.insert(&source, Password::new("wrong").unwrap());
            assert_eq!(
                File::open(&api, &source, &book, &CancelToken::default()).unwrap_err(),
                Error::Password
            );
            book.insert(&source, Password::new("s3cret").unwrap());
        }
        let file = File::open(&api, &source, &book, &CancelToken::default()).unwrap();
        let media = file.current.lock().unwrap().clone();
        match field(&row, "continue").unwrap() {
            "null" => {
                assert_eq!(field(&row, "trigger"), Some("true"));
                assert_eq!(
                    media.as_str(),
                    format!("https://dl1.cyberfile.me/Trg1/trig.bin?download_token={TOKEN}")
                );
            }
            link => assert_eq!(media.as_str(), link, "{row}"),
        }
        assert!(file.name().is_some());
    }
}

#[test]
fn media_fetch_resumes_and_renews_through_stable_id() {
    let api = Fixture::new();
    let file = File::open(
        &api,
        &url("https://cyberfile.su/Fil1"),
        &Passwords::default(),
        &CancelToken::default(),
    )
    .unwrap();
    assert_eq!(file.name(), Some("Demo_Video_-_Part_One.mp4"));
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=1000-"));
    let response = file.fetch(&api, &headers).unwrap();
    assert_eq!(response.status(), 206);
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut response.into_body(), &mut body).unwrap();
    assert_eq!(body, media_bytes(1536)[1000..]);
    *file.current.lock().unwrap() = url(&format!(
        "https://dl1.cyberfile.me/Html1/fake.bin?download_token={TOKEN}"
    ));
    let renewed = file.fetch(&api, &HeaderMap::new()).unwrap();
    assert_eq!(renewed.status(), 200);
    assert!(file.current.lock().unwrap().path().starts_with("/Fil1/"));
    *file.current.lock().unwrap() = url("https://evil.example/x?download_token=1");
    assert!(file.fetch(&api, &HeaderMap::new()).is_err());
}

fn crawl_rows() -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for row in java_rows("crawl") {
        let key = row
            .split(" #")
            .next()
            .unwrap()
            .split(" total=")
            .next()
            .unwrap()
            .split(" error=")
            .next()
            .unwrap()
            .to_owned();
        map.entry(key).or_default().push(row);
    }
    map
}

fn compare_files(java_files: &[&String], direct: &[&Entry]) {
    for (java, rust) in java_files.iter().zip(direct) {
        let target = java
            .split(" -> ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap();
        assert_eq!(rust.stored.as_str(), target, "{java}");
        assert_eq!(
            rust.name.as_deref(),
            field(java, "name")
                .map(|n| n.replace("../", ".._"))
                .as_deref(),
            "{java}"
        );
        assert_eq!(
            rust.size
                .map_or(-1, |s| i64::try_from(s).unwrap())
                .to_string(),
            field(java, "size").unwrap(),
            "{java}"
        );
        let path = field(java, "path").unwrap();
        let pkg = field(java, "pkg").unwrap();
        assert_eq!(
            rust.folder.join("/"),
            if path == "null" { pkg } else { path },
            "{java}"
        );
    }
}

#[test]
fn crawl_matches_java_with_documented_pagination_fix() {
    let api = Fixture::new();
    for (case, rows) in crawl_rows() {
        let (target, pw) = case
            .split_once(" pw=")
            .map_or((case.as_str(), None), |(t, p)| (t, Some(p)));
        let target = url(target);
        let mut book = Passwords::default();
        if let Some(pw) = pw.and_then(|p| p.split('|').next_back()) {
            book.insert(&target, Password::new(pw).unwrap());
        }
        let got = crawl::crawl(&api, &target, &book, &CancelToken::default());
        if let Some(err) = rows.iter().find_map(|r| field(r, "error")) {
            let expected = if err.starts_with("DecrypterException") {
                "Password".to_owned()
            } else if err.contains("EMPTY_FOLDER") {
                "Empty".to_owned()
            } else {
                java_class(err)
            };
            assert_eq!(rust_class(got.err()), expected, "{case}");
            continue;
        }
        let got = got.unwrap();
        let java_files: Vec<&String> = rows
            .iter()
            .filter(|r| {
                r.split(" -> ")
                    .nth(1)
                    .is_some_and(|t| !t.starts_with("https://cyberfile.me/folder/"))
            })
            .collect();
        let depth = got
            .entries
            .iter()
            .map(|e| e.folder.len())
            .min()
            .unwrap_or(0);
        let direct: Vec<&Entry> = got
            .entries
            .iter()
            .filter(|e| e.folder.len() == depth)
            .collect();
        compare_files(&java_files, &direct);
        if case.contains("0123456789abcdef") {
            assert_eq!(java_files.len(), 100, "Java stops after the first page");
            assert_eq!(
                direct.len(),
                103,
                "Rust follows Next to page 2 and stops at the short page"
            );
            assert!(
                direct
                    .iter()
                    .any(|e| e.name.as_deref() == Some(".._evil.bin"))
            );
        } else {
            assert_eq!(direct.len(), java_files.len(), "{case}");
        }
        if case.ends_with("ShareA") {
            assert_eq!(
                got.failures,
                vec![Failure {
                    folder: vec!["My Share & More".into()],
                    error: Error::Password
                }]
            );
            assert!(
                got.entries
                    .iter()
                    .any(|e| e.folder == ["My Share & More", "Season 1"])
            );
        }
    }
}

#[test]
fn crawl_is_bounded_cancellable_and_cycle_safe() {
    let api = Fixture::new();
    let token = CancelToken::default();
    token.cancel();
    let target = url("https://cyberfile.me/shared/ShareA");
    assert_eq!(
        crawl::crawl(&api, &target, &Passwords::default(), &token).unwrap_err(),
        Error::Cancelled
    );
    let got = crawl::crawl(
        &api,
        &target,
        &Passwords::default(),
        &CancelToken::default(),
    )
    .unwrap();
    let loads = api
        .log
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.ends_with("/folder/0123456789abcdef0123456789abcdef"))
        .count();
    assert_eq!(loads, 1, "self links are not re-crawled");
    let mut ids: Vec<_> = got
        .entries
        .iter()
        .map(|e| link_id(&e.stored).unwrap())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), got.entries.len());
    assert!(
        got.entries
            .iter()
            .all(|e| e.folder.iter().all(|c| !c.contains('/') && c != ".."))
    );
    let mut book = Passwords::default();
    book.insert(
        &url("https://cyberfile.me/folder/fedcba9876543210fedcba9876543210"),
        Password::new("s3cret").unwrap(),
    );
    let unlocked = crawl::crawl(&api, &target, &book, &CancelToken::default()).unwrap();
    assert_eq!(unlocked.failures, Vec::new());
    assert!(
        unlocked
            .entries
            .iter()
            .any(|e| e.folder == ["My Share & More", "Locked"]
                && e.name.as_deref() == Some("secret.bin"))
    );
}

#[test]
fn passwords_are_scoped_and_never_printed() {
    let lines = "{\"url\":\"https://cyberfile.su/folder/fedcba9876543210fedcba9876543210\",\"password\":\"s3cret\"}\n";
    let book = Passwords::read_lines(lines.as_bytes()).unwrap();
    assert!(
        book.get(&url(
            "https://cyberfile.me/folder/FEDCBA9876543210FEDCBA9876543210"
        ))
        .is_some()
    );
    assert!(
        book.get(&url(
            "https://cyberfile.me/folder/0123456789abcdef0123456789abcdef"
        ))
        .is_none()
    );
    assert!(book.get(&url("https://cyberfile.me/Pw01")).is_none());
    assert!(!format!("{book:?}").contains("s3cret"));
    assert!(
        Passwords::read_lines("{\"url\":\"https://example.com/x\",\"password\":\"p\"}".as_bytes())
            .is_err()
    );
}
