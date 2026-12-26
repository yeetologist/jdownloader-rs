use super::*;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::Mutex,
    time::Duration,
};

struct Mock<'a>(Mutex<VecDeque<(&'a str, &'a str)>>);
impl<'a> Mock<'a> {
    fn new(rows: &[(&'a str, &'a str)]) -> Self {
        Self(Mutex::new(rows.iter().copied().collect()))
    }
    fn open(&self, url: &str) -> Result<File, Error> {
        File::open(self, &Url::parse(url).unwrap(), &CancelToken::default())
    }
    fn check(&self, url: &str) -> Result<Info, Error> {
        check_with(self, &Url::parse(url).unwrap(), &CancelToken::default())
    }
    fn done(&self) {
        assert!(self.0.lock().unwrap().is_empty());
    }
}
impl Api for Mock<'_> {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let (path, body) = self.0.lock().unwrap().pop_front().unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.path(), path);
        assert!(!headers.contains_key(header::AUTHORIZATION));
        if path.starts_with("/v1.0/") {
            assert_eq!(headers[header::ORIGIN], "https://onedrive.live.com");
            assert_eq!(param(url, "authkey").as_deref(), Some("!a"));
        }
        if path == "/api/v2/folder" {
            assert_eq!(param(url, "weblink").as_deref(), Some("abc/DEF/file.zip"));
        }
        if path == "/finish" {
            assert_eq!(cookie.unwrap(), "sid=abc");
        }
        let mut builder = http::Response::builder();
        if let Some(target) = body.strip_prefix("->") {
            builder = builder.status(302).header(header::LOCATION, target);
        }
        if body == "missing" {
            builder = builder.status(404);
        }
        if body == "denied" {
            builder = builder.status(403);
        }
        if body.contains("form-download") {
            builder = builder.header(header::SET_COOKIE, "sid=abc; Path=/; Secure");
        }
        let mime = if body == "bytes" {
            "application/octet-stream"
        } else if body.starts_with('{') {
            "application/json"
        } else {
            "text/html"
        };
        Ok(builder
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_LENGTH, body.len())
            .body(Box::new(io::Cursor::new(body.as_bytes().to_vec())) as crate::probe::Body)
            .unwrap())
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if url.path() == "/finish" {
            assert_eq!(body, "csrf=abc");
        } else {
            assert!(body.contains("x-page-id=abc"));
        }
        self.get(url, headers, cookie)
    }
    fn pause(&self, _: Duration) {}
}

const TERA: &str = "https://www.dubox.com/sharing/link?surl=foo&fsid=12";
const NEXUS: &str =
    "https://www.nexusmods.com/Core/Libs/Common/Widgets/DownloadPopUp?id=123&game_id=9";
const DRIVE: &str = "https://onedrive.live.com/redir.aspx?cid=ABC&resid=ABC%21123&authkey=%21a";
const APK: &str = "https://apkmirror.com/apk/a/b/c/d-apk-download/";
const MOD: &str = "https://moddbdecrypted.com/games/foo/downloads/bar";
const UP: &str = "https://uploadhaven.com/download/0123456789abcdef0123456789abcdef";
const POST: &str = "https://kemono.party/site/user/4/post/7";
const PIN: &str = "https://de.pinterest.de/pin/56/";
const MAIL: &str = "https://cloud.mail.ru/public/abc/DEF/file.zip";
const CIV: &str = "https://civitai.red/images/54";
const TUMBLR: &str = "https://64.media.tumblr.com/a/b.png";
const ARCHIVE: &str = "https://archive.org/download/item/book.zip/page.txt";

#[test]
fn domains_and_routing() {
    let mut unique = HashSet::new();
    for &domain in ALL_DOMAINS {
        assert!(unique.insert(domain));
        assert_eq!(domain, domain.to_lowercase());
        assert!(!crate::providers::MEDIA_SITES.contains(&domain));
        assert!(
            !crate::providers::NATIVE
                .iter()
                .any(|s| s.domains.contains(&domain))
        );
    }
    for raw in [
        TERA, NEXUS, DRIVE, APK, MOD, UP, POST, PIN, MAIL, CIV, TUMBLR, ARCHIVE,
    ] {
        let mut u = Url::parse(raw).unwrap();
        let normalized = canonical(&u).unwrap();
        assert_eq!(canonical(&normalized), Some(normalized.clone()));
        assert_eq!(link_id(&normalized), link_id(&u));
        assert!(site_host(&u).is_some());
        assert!(is_file(&u));
        u.set_host(Some(&format!("{}.example", u.host_str().unwrap())))
            .unwrap();
        assert!(!is_file(&u));
    }
    for raw in [
        "https://archive.org/details/item",
        "https://archive.org/download/item/",
        "https://user@archive.org/download/x/y",
        "https://uploadhaven.com/download/ab",
        "https://tumblr.com/foo",
        "https://pinterest.com/board/x/",
        "https://civitai.com:444/images/4",
        "https://terabox.com/s/123",
        "https://onedrive.live.com/?id=foo",
        "https://kemono.party/foo/user/234",
        "http://nexusmods.com/game/mods/1",
        "https://moddb.com/games/abc",
        "https://apkmirror.com/apk/x/",
        "https://cloud.mail.ru/public/a",
    ] {
        assert!(!is_file(&Url::parse(raw).unwrap()), "{raw}");
    }
}

#[test]
fn alias_ids() {
    for (raw, host, key) in [
        (CIV, "civitai.com", "civitai://image/54"),
        (TERA, "terabox.com", "terabox.com://12"),
        (PIN, "pinterest.com", "pinterest_pin://56"),
        (DRIVE, "onedrive.live.com", "onedrive.live.com://ABC!123"),
        (NEXUS, "nexusmods.com", "nexusmods.com://123"),
    ] {
        let url = Url::parse(raw).unwrap();
        assert_eq!(site_host(&url), Some(host));
        assert_eq!(link_id(&url).as_deref(), Some(key));
    }
    for (alias, host) in [
        ("kemono.su", "kemono.cr"),
        ("coomer.party", "coomer.st"),
        ("pawchive.st", "pawchive.pw"),
    ] {
        let url = Url::parse(&POST.replace("kemono.party", alias)).unwrap();
        assert_eq!(canonical(&url).unwrap().host_str(), Some(host));
    }
}

fn replay(raw: &str, steps: &[(&str, &str)], name: &str, chunks: usize) {
    let check = Mock::new(&steps[..1]);
    let info = check.check(raw).unwrap();
    assert!(info.available);
    assert_eq!(info.name.as_deref(), Some(name));
    check.done();
    let api = Mock::new(steps);
    let file = api.open(raw).unwrap();
    assert_eq!(file.name(), Some(name));
    assert_eq!(file.max_chunks(9), chunks);
    assert_eq!(file.id(), link_id(&Url::parse(raw).unwrap()).unwrap());
    let mut body = String::new();
    file.fetch(&api, &HeaderMap::new())
        .unwrap()
        .into_body()
        .read_to_string(&mut body)
        .unwrap();
    assert_eq!(body, "bytes");
    api.done();
}

#[test]
fn direct_files() {
    for (raw, path, name, cap) in [
        (ARCHIVE, "/download/item/book.zip/page.txt", "page.txt", 1),
        (
            "https://ia123.archive.org/download/a/b.zip",
            "/download/a/b.zip",
            "b.zip",
            9,
        ),
        (TUMBLR, "/a/b.png", "b.png", 1),
        (
            "http://vtt.tumblr.com/tumblr_ABC.mp4",
            "/tumblr_ABC.mp4",
            "tumblr_ABC.mp4",
            1,
        ),
        (
            "https://x.datacloudmail.ru/weblink/view/a/b/c.zip",
            "/weblink/view/a/b/c.zip",
            "c.zip",
            9,
        ),
        (
            "https://civitai.com/api/download/models/45",
            "/api/download/models/45",
            "45",
            9,
        ),
    ] {
        replay(raw, &[(path, "bytes"), (path, "bytes")], name, cap);
    }
}

#[test]
fn cloud_apis() {
    replay(
        DRIVE,
        &[
            (
                "/v1.0/drives/abc/items/ABC!123",
                r#"{"id":"ABC!123","name":"ok.zip","size":5,"@content.downloadUrl":"https://data.files.1drv.com/ok.zip"}"#,
            ),
            ("/ok.zip", "bytes"),
        ],
        "ok.zip",
        9,
    );
    replay(
        MAIL,
        &[
            (
                "/api/v2/folder",
                r#"{"status":200,"body":{"type":"file","name":"file.zip","size":5}}"#,
            ),
            ("/public/abc/DEF/file.zip", r#"{"pageId":"abc"}"#),
            ("/api/v2/tokens/download", "denied"),
            (
                "/api/v2/dispatcher",
                r#"{"body":{"weblink_get":[{"url":"https://a.datacloudmail.ru/weblink/get/t/"}]}}"#,
            ),
            ("/weblink/get/t/abc/DEF/file.zip", "bytes"),
        ],
        "file.zip",
        9,
    );
}

#[test]
fn gallery_files() {
    replay(
        CIV,
        &[
            (
                "/images/54",
                r#"<script type="application/json">{"props":{"pageProps":{"trpcState":{"json":{"queries":[{},{"queryKey":[["image","get"]],"state":{"data":{"name":"x.jpg?token=abc","url":"image","metadata":{"width":500,"size":5}}}}]}}}}}</script>"#,
            ),
            ("/xG1nkqKTMzGDvpLrqFT7WA/image/original=true/x.jpg", "bytes"),
        ],
        "x.jpg",
        9,
    );
    replay(
        POST,
        &[
            (
                "/api/v1/site/user/4/post/7",
                r#"{"post":{"attachments":[{"name":"some.png","path":"/aa/bb/photo.png"}]}}"#,
            ),
            ("/data/aa/bb/photo.png", "bytes"),
        ],
        "some.png",
        1,
    );
    replay(
        PIN,
        &[
            (
                "/pin/56/",
                r#"<title>Photo</title><link fetchpriority="high" href="https://i.pinimg.com/originals/a.jpeg">"#,
            ),
            ("/originals/a.jpeg", "bytes"),
        ],
        "56_Photo.jpeg",
        1,
    );
    replay(
        PIN,
        &[
            (
                "/pin/56/",
                r#"{"videos":{"videoList":{"v720P":{"url":"https://v.pinimg.com/v/a.mp4"}}}}"#,
            ),
            ("/v/a.mp4", "bytes"),
        ],
        "56.mp4",
        1,
    );
}

#[test]
fn download_steps() {
    replay(
        APK,
        &[
            (
                "/apk/a/b/c/d-apk-download/",
                r#"(1,234 bytes)<a href="/step/download/?key=ab">"#,
            ),
            ("/step/download/", r#"<a href="/wp/download.php?id=45">"#),
            ("/wp/download.php", "bytes"),
        ],
        "a_b_c_d.apk",
        9,
    );
    replay(
        MOD,
        &[
            (
                "/games/foo/downloads/bar",
                r#"<h5>Filename</h5><span class="summary">x.zip</span><i id="downloads23report">"#,
            ),
            (
                "/downloads/start/23/all",
                r#"Mirror provided by FDCCDN <a href="/members/register">Mirror provided by Mod DB #4 <a href="/downloads/mirror/1">"#,
            ),
            ("/downloads/mirror/1", "bytes"),
        ],
        "x.zip",
        9,
    );
    replay(
        UP,
        &[
            (
                "/download/0123456789abcdef0123456789abcdef",
                r#"File: test.zip<br>Size: 5 bytes <form method="post" action="/finish" id="form-download"><input type="hidden" name="csrf" value="abc"></form>var seconds=2;"#,
            ),
            ("/finish", r#""https://cdn.uploadhaven.com/item?key=abc""#),
            ("/item", "bytes"),
        ],
        "test.zip",
        1,
    );
}

#[test]
fn account_only_downloads() {
    for raw in [
        TERA,
        "nxm://skyrim/mods/9/files/123?key=abc&expires=9999999999&user_id=2",
    ] {
        let api = Mock::new(&[]);
        assert_eq!(
            api.check(raw).unwrap().restriction,
            Some(Error::AccountRequired)
        );
        assert_eq!(api.open(raw).err(), Some(Error::AccountRequired));
    }
    let page = (
        "/Core/Libs/Common/Widgets/DownloadPopUp",
        r#"<div class="header">mod.zip</div>"#,
    );
    let api = Mock::new(&[page, page]);
    let info = api.check(NEXUS).unwrap();
    assert_eq!(info.name.as_deref(), Some("mod.zip"));
    assert_eq!(info.restriction, Some(Error::AccountRequired));
    assert_eq!(api.open(NEXUS).err(), Some(Error::AccountRequired));
    api.done();
}

#[test]
fn missing_private_and_challenge_responses() {
    for (raw, path, body, error) in [
        (
            ARCHIVE,
            "/download/item/book.zip/page.txt",
            "You must log in to view this content",
            Error::AccountRequired,
        ),
        (TUMBLR, "/a/b.png", "missing", Error::Missing),
        (
            DRIVE,
            "/v1.0/drives/abc/items/ABC!123",
            r#"{"error":{"code":"accessDenied"}}"#,
            Error::AccountRequired,
        ),
        (MAIL, "/api/v2/folder", r#"{"status":400}"#, Error::Missing),
        (
            CIV,
            "/images/54",
            r#"<script type="application/json">{"props":{"pageProps":{"trpcState":{"json":{"queries":[]}}}}}</script>"#,
            Error::Missing,
        ),
        (PIN, "/pin/56/", "PinNotFound", Error::Missing),
        (POST, "/api/v1/site/user/4/post/7", "denied", Error::Private),
        (
            UP,
            "/download/0123456789abcdef0123456789abcdef",
            "Hotlink protection active",
            Error::Private,
        ),
        (
            APK,
            "/apk/a/b/c/d-apk-download/",
            "cf-turnstile",
            Error::Captcha,
        ),
        (
            MOD,
            "/games/foo/downloads/bar",
            "The download requested could not be found",
            Error::Missing,
        ),
        (
            NEXUS,
            "/Core/Libs/Common/Widgets/DownloadPopUp",
            "Please login or signup to download this file",
            Error::AccountRequired,
        ),
    ] {
        assert_eq!(
            Mock::new(&[(path, body)]).open(raw).err(),
            Some(error),
            "{raw}"
        );
    }
}

#[test]
fn rejects_untrusted_urls_before_contact() {
    for target in [
        "http://64.media.tumblr.com/x",
        "https://archive.org/a",
        "https://64.media.tumblr.com.invalid/x",
        "https://user@64.media.tumblr.com/x",
        "https://64.media.tumblr.com:8443/x",
    ] {
        assert_eq!(
            Mock::new(&[("/a/b.png", &format!("->{target}"))])
                .open(TUMBLR)
                .err(),
            Some(Error::Invalid)
        );
    }
    assert_eq!(
        Mock::new(&[(
            "/pin/56/",
            r#"<link fetchpriority="high" href="https://i.pinimg.com.invalid/x">"#
        )])
        .open(PIN)
        .err(),
        Some(Error::Invalid)
    );
    let api = Mock::new(&[
        ("/a/b.png", "bytes"),
        ("/a/b.png", "->https://unrelated.example/file"),
    ]);
    let file = api.open(TUMBLR).unwrap();
    assert!(file.fetch(&api, &HeaderMap::new()).is_err());
    api.done();
}

#[test]
fn short_link_and_pin_api_fallback() {
    let api = Mock::new(&[
        (
            "/s!shared",
            "->https://onedrive.live.com/?cid=ABC&id=ABC%21123&authkey=%21a",
        ),
        ("/", "landing page"),
        (
            "/v1.0/drives/abc/items/ABC!123",
            r#"{"id":"ABC!123","name":"ok.zip","size":5,"@content.downloadUrl":"https://data.files.1drv.com/ok.zip"}"#,
        ),
    ]);
    let file = api.open("https://1drv.ms/s!shared").unwrap();
    assert_eq!(file.id(), "onedrive.live.com://ABC!123");
    assert_eq!(file.size(), Some(5));
    api.done();
    let api = Mock::new(&[
        ("/pin/56/", "page"),
        (
            "/resource/PinResource/get/",
            r#"{"resource_response":{"data":{"images":{"url":"https://i.pinimg.com/x.jpg"}}}}"#,
        ),
    ]);
    assert_eq!(api.open(PIN).unwrap().name(), Some("56.jpg"));
    api.done();
}

#[test]
fn oversized_timer_and_expired_media() {
    let api = Mock::new(&[(
        "/download/0123456789abcdef0123456789abcdef",
        r#"<form id="form-join" method="post"></form>var seconds = 600;"#,
    )]);
    assert_eq!(api.open(UP).err(), Some(Error::Unavailable(603)));
    api.done();
    let api = Mock::new(&[("/a/b.png", "bytes"), ("/a/b.png", "<html>login</html>")]);
    let file = api.open(TUMBLR).unwrap();
    assert!(file.fetch(&api, &HeaderMap::new()).is_err());
    api.done();
}

#[test]
fn upstream_annotation_matches() {
    let rows = include_str!("../../../../fixtures/hosts_archive_dev/java-urls.txt");
    assert_eq!(rows.lines().count(), 12);
    for row in rows.lines() {
        let (_, raw) = row.rsplit_once(' ').unwrap();
        assert!(is_file(&Url::parse(raw).unwrap()), "{row}");
    }
}
