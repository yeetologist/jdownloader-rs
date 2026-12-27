use super::{net::Api, *};
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, header};
use jd_form::cancel::CancelToken;
use std::{collections::HashMap, io, path::PathBuf};

const TOKEN: &str = "abababababababababababababababababababababababababababababababab";

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/cyberfile")
}

use crate::hostweb::fixture::{Fixture as Routes, media_bytes};

struct Fixture(Routes);

impl Fixture {
    fn new() -> Self {
        Self(Routes::new(dir()))
    }
}

impl std::ops::Deref for Fixture {
    type Target = Routes;
    fn deref(&self) -> &Routes {
        &self.0
    }
}

impl Api for Fixture {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.0.get(url, headers, cookie)
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.0.post(url, headers, body, cookie)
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
        let mut session = net::session(site(&url("https://cyberfile.me")).unwrap(), &api, None);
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

fn yetishare() -> Fixture {
    Fixture(Routes::new(dir().with_file_name("yetishare")))
}

#[test]
fn catalog_matches_java_inventory() {
    let inventory = include_str!("../../../../fixtures/yetishare/inventory.tsv");
    let mut domains = std::collections::HashSet::new();
    assert_eq!(ALL_SITES.len(), 85);
    for s in ALL_SITES {
        assert_eq!(s.domains[0], s.host);
        for &domain in s.domains.iter().chain(s.dead_domains) {
            assert!(domains.insert(domain), "{domain}");
            assert_eq!(domain, domain.to_ascii_lowercase());
            for spec in crate::providers::NATIVE {
                if spec.id != crate::providers::CYBERFILE.id
                    && spec.id != crate::providers::YETISHARE.id
                    && domain != "usersdownload.com"
                {
                    assert!(!spec.domains.contains(&domain), "{domain}");
                }
            }
            let file = url(&format!("http://{domain}/Ab9/demo.bin"));
            assert_eq!(site_host(&file), Some(s.host));
            assert_eq!(is_extra_file(&file), s.host != HOST);
            assert_eq!(link_id(&file).unwrap(), format!("{}://Ab9", s.host));
            let normalized = canonical(&file).unwrap();
            assert_eq!(normalized.host_str(), Some(s.host));
            assert_eq!(normalized.scheme(), "https");
            assert_eq!(canonical(&normalized), Some(normalized));
            for path in [
                "folder/abcdef0123456789abcdef0123456789",
                "shared/Ab_C-9",
                "folder/123/Title?sharekey=abc",
            ] {
                let folder = url(&format!("https://{domain}/{path}"));
                assert!(is_collection(&folder));
                assert_eq!(is_extra_collection(&folder), s.host != HOST);
                assert_eq!(
                    canonical(&folder).unwrap().as_str(),
                    format!("https://{}/{path}", s.host)
                );
            }
        }
    }
    assert_eq!(domains.len(), 113);
    assert_eq!(inventory.lines().skip(1).count(), 85);
    for row in inventory.lines().skip(1) {
        let fields: Vec<_> = row.split('\t').collect();
        for domain in fields[1].split(',') {
            let s = site(&url(&format!("https://{domain}/Ab9"))).unwrap();
            if fields[0] == "ImgpornTo" && domain == "thotdrive.com" {
                assert_eq!(s.java, "ThotdriveCom");
                continue;
            }
            let class = if fields[0] == "RapiduVip" {
                "PobierajNet"
            } else {
                fields[0]
            };
            assert_eq!(s.java, class);
            assert_eq!(
                s.dead_domains.contains(&domain),
                fields[2].split(',').any(|dead| dead == domain)
            );
            if s.dead_domains.contains(&domain) {
                assert!(!(s.pages)(domain));
                assert!(!s.matches_media(domain));
            }
            assert_eq!(s.resumable, fields[3] == "true");
            let cap = fields[4]
                .parse::<usize>()
                .ok()
                .filter(|n| *n > 0)
                .unwrap_or(crate::providers::DIRECT_MAX_CHUNKS);
            assert_eq!(s.max_chunks, cap);
            assert_eq!(s.max_simultaneous, fields[5].parse().ok());
            assert_eq!(s.requires_www, fields[6] == "true");
            assert_eq!(s.info_page, fields[7] == "true");
        }
    }
}

#[test]
fn subclass_paths_and_password_scopes() {
    for (input, expected) in [
        (
            "https://n3.filex.cx/video/embed/A1/640x360/clip.mp4",
            "https://filex.cx/A1/clip.mp4",
        ),
        (
            "https://letsupload.co/plugins/mediaplayer/site/_embed.php?u=A1",
            "https://letsupload.io/A1",
        ),
        (
            "https://brfiles.com/f/A1/demo",
            "https://brfiles.com/f/A1/demo",
        ),
        ("https://rapidu.vip/A-1", "https://pobieraj.net/A-1"),
    ] {
        assert_eq!(canonical(&url(input)), Some(url(expected)));
        assert_eq!(link_id(&url(input)), link_id(&url(expected)));
    }
    for invalid in [
        "https://bowfile.com.evil.test/A1",
        "https://user@bowfile.com/A1",
        "https://bowfile.com:444/A1",
        "https://bowfile.com/account/login",
        "https://bowfile.com/A-1",
    ] {
        assert!(!is_supported(&url(invalid)));
    }
    let mut book = Passwords::default();
    book.insert(
        &url("https://letsupload.org/A1"),
        Password::new("secret").unwrap(),
    );
    assert!(book.get(&url("https://letsupload.io/A1")).is_some());
    assert!(book.get(&url("https://bowfile.com/A1")).is_none());
}

#[test]
fn bowfile_download_renewal_and_collection() {
    let api = yetishare();
    let cancel = CancelToken::default();
    let book = Passwords::default();
    let source = url("https://bowfile.com/Demo");
    let info = file::check_with(&api, &source, &cancel).unwrap();
    assert_eq!(info.name.as_deref(), Some("demo.bin"));
    let file = File::open(&api, &source, &book, &cancel).unwrap();
    assert_eq!(file.max_chunks(99), 1);
    assert!(file.resumable());
    *file.current.lock().unwrap() = url("https://cdn.bowfile.com/expired");
    let response = file.fetch(&api, &HeaderMap::new()).unwrap();
    assert_eq!(response.status(), 200);
    let mut body = Vec::new();
    std::io::Read::read_to_end(&mut response.into_body(), &mut body).unwrap();
    assert_eq!(body, media_bytes(64));
    let result =
        crawl::crawl(&api, &url("https://bowfile.com/shared/ABC"), &book, &cancel).unwrap();
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].stored, source);
    assert_eq!(
        api.log
            .lock()
            .unwrap()
            .iter()
            .filter(|s| *s == "POST www.bowfile.com/finish")
            .count(),
        2
    );
}

#[test]
fn letsupload_password_and_cross_site_rejections() {
    let api = yetishare();
    let cancel = CancelToken::default();
    let mut book = Passwords::default();
    let source = url("https://letsupload.co/Locked");
    assert_eq!(
        File::open(&api, &source, &book, &cancel).unwrap_err(),
        Error::Password
    );
    book.insert(&source, Password::new("secret").unwrap());
    let file = File::open(&api, &source, &book, &cancel).unwrap();
    assert_eq!(file.max_chunks(99), crate::providers::DIRECT_MAX_CHUNKS);
    assert_eq!(file.fetch(&api, &HeaderMap::new()).unwrap().status(), 200);
    for (path, error) in [
        ("Foreign", Error::Invalid),
        ("Wrong", Error::Invalid),
        ("Captcha", Error::Captcha),
        ("Premium", Error::Private),
        ("Gone", Error::Missing),
    ] {
        let source = url(&format!("https://bowfile.com/{path}"));
        assert_eq!(
            File::open(&api, &source, &book, &cancel).unwrap_err(),
            error
        );
    }
    assert_eq!(
        api.log
            .lock()
            .unwrap()
            .iter()
            .filter(|s| *s == "GET letsupload.io/Locked")
            .count(),
        2
    );
}

#[test]
fn site_specific_metadata_and_download_targets() {
    let html = r#"<title>Demo.bin | Fireload</title><p><strong>File Size:</strong>2 MB</p><script>{"dwait":"42"}</script>"#;
    assert_eq!(page::site_wait("fireload.com", html), Some(42));
    let (name, bytes) = page::site_info("fireload.com", html);
    assert_eq!(name.as_deref(), Some("Demo.bin"));
    assert_eq!(bytes, page::size("2 MB"));
    let html = format!("triggerFileDownload(123, '{TOKEN}')");
    assert_eq!(
        page::site_link("imgporn.to", &html).unwrap(),
        format!("/page/direct_download.php?fileId=123&fileHash={TOKEN}")
    );
    for host in ["1filesharing.com", "rapidshare.io"] {
        let target = format!("https://dl.{host}/A?download_token={TOKEN}");
        let html = format!(r#"<a href="https://docs.google.com/gview?url={target}">"#);
        assert_eq!(page::site_link(host, &html), Some(target));
    }
}

#[test]
fn bippupload_disables_ranges() {
    let api = yetishare();
    let file = File::open(
        &api,
        &url("https://bippupload.com/Single"),
        &Passwords::default(),
        &CancelToken::default(),
    )
    .unwrap();
    assert!(!file.resumable());
    assert_eq!(file.max_chunks(10), 1);
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=4-"));
    assert_eq!(file.fetch(&api, &headers).unwrap().status(), 200);
}
