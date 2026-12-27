use super::*;
use crate::probe::Response;
use std::{
    collections::VecDeque,
    io::{self, Cursor},
    sync::Mutex,
};

type Test = Result<(), Error>;
const POSITIVE: &[&str] = &[
    "mocha.my/share/a_b",
    "myrient.erista.me/files/Pack/",
    "123pan.com/s/key#folderID=5",
    "picdrop.com/user-1/key",
    "premiumize.me/files?folder_id=x",
    "app.zevera.com/files",
    "pornhost.com/123/",
    "qiwi.gg/folder/0123456789abcdef01234567",
    "rootz.so/folder/X",
    "saikoanimes.net/baixarr/folderr/?id=1:2",
    "simfil.es/folder/42/",
    "solidfiles.com/v/x",
    "swiftuploads.com/a/folder",
    "akirabox.to/x/folder",
    "thisvid.com/albums/name/",
    "thisvid.com/playlist/1/video/a/",
    "u.115.com/folder/ab",
    "uploadfiles.io/f/Q",
    "ulozto.net/folder/R/S/name/X",
    "upfiles.app/f/X",
    "u1.getuploader.com/a/",
    "uploadg.com/drive/s/012345678901234567890123456789",
    "upsto.re/d/Z",
    "workupload.com/archive/X",
    "wrzuta.net/folder/ABCDEFGHI123",
    "www.xup.in/a,12/mini",
];
const NEGATIVE: &[&str] = &[
    "myrient.erista.me/files/",
    "123pan.com/s/key#fileID=5",
    "picdrop.com/u/k?file=123",
    "qiwi.gg/folder/abc",
    "rootz.so/d/X",
    "evilworkupload.com/archive/X",
    "workupload.com/file/X",
    "simfileshare.net/download/42/",
    "thisvid.com/albums/most-popular/",
    "uploader.jp/a/",
    "uploadg.com/drive/s/short",
    "ufile.io/file",
    "upfiles.app/abc",
    "wrzuta.net/folder/AA",
];

#[test]
fn routes() -> Test {
    assert_eq!(
        ALL_DOMAINS.len(),
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len()
    );
    for raw in POSITIVE {
        let url = endpoint(&format!("http://{raw}"))?;
        let canonical = canonical(&url).ok_or(Error::InvalidUrl)?;
        assert!(is_container(&canonical), "{raw}");
        assert_eq!(link_id(&url), link_id(&canonical));
    }
    for raw in NEGATIVE {
        assert!(!is_container(&endpoint(&format!("http://{raw}"))?), "{raw}");
    }
    Ok(())
}
struct Mock<'a>(Mutex<VecDeque<(&'a str, u16, &'a str)>>);
impl Mock<'_> {
    fn reply(
        &self,
        method: &str,
        url: &Url,
        h: &HeaderMap,
        body: &str,
        cookie: Option<&HeaderValue>,
    ) -> io::Result<Response> {
        let (expected, status, data) = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))?;
        let request = format!("{method} {} {body} {h:?} {cookie:?}", url.as_str());
        for part in expected.split('|') {
            assert!(request.contains(part), "{request} lacks {part}");
        }
        let mime = if rx!(r"\.zip$").is_match(url.path()) {
            "application/zip"
        } else {
            "text/html"
        };
        let mut r = http::Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, mime);
        if status == 302 {
            r = r.header(header::LOCATION, data);
        }
        if url.path().starts_with("/drive/s/") {
            r = r.header(header::SET_COOKIE, "XSRF-TOKEN=a%2Bb; Path=/");
        }
        r.body(Box::new(Cursor::new(data.as_bytes().to_vec())) as crate::probe::Body)
            .map_err(io::Error::other)
    }
}
impl Api for Mock<'_> {
    fn get(&self, u: &Url, h: &HeaderMap, c: Option<HeaderValue>) -> io::Result<Response> {
        self.reply("GET", u, h, "", c.as_ref())
    }
    fn post(
        &self,
        u: &Url,
        h: &HeaderMap,
        b: String,
        c: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.reply("POST", u, h, &b, c.as_ref())
    }
}
fn run(url: &str, steps: &[(&str, u16, &str)], password: Option<&str>) -> Result<Output, Error> {
    let api = Mock(Mutex::new(steps.iter().copied().collect()));
    let options = Options {
        password: password.map(str::to_owned),
        ..Options::default()
    };
    let result = execute(
        &endpoint(&format!("https://{url}"))?,
        &options,
        &CancelToken::default(),
        &api,
    );
    assert!(api.0.lock().map_err(|_| Error::Io)?.is_empty());
    result
}
fn single(raw: &str, body: &str) -> Result<Output, Error> {
    run(raw, &[("GET", 200, body)], None)
}
#[test]
fn java_loopback_rows() -> Test {
    for (raw, body) in [
        (
            "simfileshare.net/folder/1/",
            r#"<h4>Folder: Pack</h4><a href="/download/42/">one.bin</a></td><td>4 KB</td>"#,
        ),
        (
            "rootz.so/folder/X",
            r#"{"data":{"folder":{"name":"Pack"},"files":[{"short_id":"xx","name":"one.bin","size":4000}]}}"#,
        ),
        (
            "ufile.io/f/X",
            r#"<h2>Pack</h2><div class="file-wrapper loaded text-center"><a href="/ab"><div class="name" title="one.bin"></div><div class="expiry">4 KB</div></div></div></div>"#,
        ),
    ] {
        let out = single(raw, body)?;
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.package.as_deref(), Some("Pack"));
        assert_eq!(out.items[0].name.as_deref(), Some("one.bin"));
        assert_eq!(out.items[0].size, Some(4000));
    }
    Ok(())
}
#[test]
fn directories() -> Test {
    let out = single(
        "myrient.erista.me/files/A%20B/C/",
        r#"<tr><td class="link"><a href="../"></a></td><td class="size">-</td></tr><tr><td class="link"><a href="a%20b.zip"></a></td><td class="size">2 KiB</td></tr><tr><td class="link"><a href="sub/"></a></td><td class="size">-</td></tr>"#,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("a b.zip"));
    assert_eq!(out.items[0].size, Some(2048));
    assert_eq!(out.items[1].subdir.as_deref(), Some("A B/C"));
    let direct = single("myrient.erista.me/files/A/b.zip", "")?;
    assert_eq!(direct.items[0].subdir.as_deref(), Some("A"));
    let out = single(
        "solidfiles.com/folder/A",
        r#"<h1 class="node-name">Pack</h1><ul><a href="/v/aa">one file</a><a href="/folder/B">child</a></ul>"#,
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("one_file"));
    assert_eq!(out.items[1].subdir.as_deref(), Some("Pack"));
    let out = single(
        "simfil.es/folder/2/",
        r#"<h4>Folder: Pack</h4>Back to parent:</strong> <a href="/folder/1/"><a href="/folder/2/"><a href="/folder/20/">"#,
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].url.path(), "/folder/20/");
    Ok(())
}
#[test]
fn qiwi_sources() -> Test {
    let raw = "qiwi.gg/folder/0123456789abcdef01234567";
    let out = single(
        raw,
        r#"<title>Pack • Download</title>\"files\":[{\"slug\":\"a\",\"fileName\":\"x\",\"fileSize\":\"123\"}],<a href="/folder/0123456789abcdef01234568">"#,
    )?;
    assert_eq!(out.items[0].size, Some(123));
    assert_eq!(out.items[1].subdir.as_deref(), Some("Pack"));
    let out = single(
        raw,
        r#"<div class="DownloadButton_FileName_1"><p>abc</p> <a target="_blank" href="https://qiwi.gg/file/a">"#,
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("abc"));
    Ok(())
}
#[test]
fn forms() -> Test {
    let form = r#"<form name="passwordprotected_archive" action="/check"><input name="csrf" value="t"></form>"#;
    assert_eq!(
        single("workupload.com/archive/X", form),
        Err(Error::PasswordRequired)
    );
    let out = run(
        "workupload.com/archive/X",
        &[
            ("GET", 200, form),
            (
                "POST|/check|csrf=t|passwordprotected_archive%5Bpassword%5D=a%26b",
                200,
                r#"<td>Archivname</td><td>Pack</td><table><tr><a href="/file/A"><td class="filename"><p>one &amp; two</p><td class="filesize">4 KB</td></tr></table>"#,
            ),
        ],
        Some("a&b"),
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("one & two"));
    assert_eq!(out.items[0].password.as_deref(), Some("a&b"));
    assert_eq!(out.items[0].size, Some(4000));
    let out = run(
        "u2.getuploader.com/a/",
        &[
            (
                "GET",
                200,
                r#"<form><input name="q" value="age_confirmation"></form>"#,
            ),
            (
                "POST|q=age_confirmation",
                200,
                r#""https://u2.getuploader.com/a/download/123""#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.items[0].url.path(), "/a/download/123");
    let out = run(
        "115.com/folder/a",
        &[
            ("GET", 200, "file-box pickcode file-lock"),
            (
                "POST|pass=p",
                200,
                "var UAPI = {aid: Number('1'),cid: Number('2'),user_id: Number('3')}",
            ),
            (
                "aid=1&cid=2&user_id=3",
                200,
                r#"{"data":[{"file_name":"X","file_size":"2 KB","pick_code":"Y"}]}"#,
            ),
        ],
        Some("p"),
    )?;
    assert_eq!(out.items[0].size, Some(2000));
    Ok(())
}
#[test]
fn api_passwords() -> Test {
    let out = run(
        "mocha.my/share/x",
        &[
            (
                "/api/shares/x",
                200,
                r#"{"share":{"isActive":true,"isFolder":true,"folderName":"F","passwordProtected":true}}"#,
            ),
            (
                "POST|verify-password|password",
                200,
                r#"{"accessToken":"x+"}"#,
            ),
            (
                "folder?accessToken=x%2B",
                200,
                r#"{"entries":[{"id":1,"fileName":"a","fileSize":12,"path":"b/a"}]}"#,
            ),
        ],
        Some("p"),
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("F/b"));
    let page = r#"window.g_initialProps = {"res":{"data":{"ShareName":"X","HasPwd":true}}};"#;
    let out = run(
        "123pan.com/s/key",
        &[
            ("/s/key", 200, page),
            (
                "SharePwd=p|ParentFileId=0",
                200,
                r#"{"data":{"InfoList":[{"Type":0,"FileId":2,"FileName":"test","Size":1},{"Type":1,"FileId":3,"FileName":"Y"}]}}"#,
            ),
        ],
        Some("p"),
    )?;
    assert_eq!(out.items[0].url.fragment(), Some("fileID=2"));
    assert_eq!(out.items[1].subdir.as_deref(), Some("X/Y"));
    assert_eq!(
        run(
            "123pan.com/s/key",
            &[
                ("/s/key", 200, page),
                ("SharePwd=p", 200, r#"{"code":5103}"#)
            ],
            Some("p")
        ),
        Err(Error::PasswordRequired)
    );
    let out = run(
        "ulozto.sk/folder/R/S/name/X",
        &[
            (
                "S/parents-up-to/R",
                200,
                r#"{"folder":{"name":"Pack","is_password_protected":true}}"#,
            ),
            (
                "file-list|x-password",
                200,
                r#"{"items":[{"name":"A","filesize":2,"url":"/file/abc"}]}"#,
            ),
            (
                "folder-list|depth=1",
                200,
                r#"{"subfolders":[{"name":"Child","slug":"c"}]}"#,
            ),
        ],
        Some("p"),
    )?;
    assert_eq!(out.items[1].subdir.as_deref(), Some("Pack/Child"));
    assert_eq!(out.items[1].url.path(), "/folder/R/S/c");
    Ok(())
}
#[test]
fn pagination() -> Test {
    let first = r#"{"files":[{"key":"a","name":"A","size":1}],"hasMore":true,"lastSortKey":"x+"}"#;
    let out = run(
        "picdrop.com/u/k",
        &[
            ("/api/content/u:k/files?limit=500", 200, first),
            (
                "lastSortKey=x%2B",
                200,
                r#"{"files":[{"key":"a","name":"A","size":1},{"key":"b","name":"B","size":2}],"hasMore":false}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.package.as_deref(), Some("u - k"));
    let partial = run(
        "picdrop.com/u/k",
        &[("limit=500", 200, first), ("lastSortKey", 404, "")],
        None,
    )?;
    assert_eq!(partial.partial, Some(Error::NotFound));
    for (max_pages, max_items) in [(1, 4), (4, 1)] {
        let api = Mock(Mutex::new(VecDeque::from([("limit=500", 200, first)])));
        let out = execute(
            &endpoint("https://picdrop.com/u/k")?,
            &Options {
                max_pages,
                max_items,
                password: None,
            },
            &CancelToken::default(),
            &api,
        )?;
        assert_eq!(out.partial, None);
        assert_eq!(out.items.len(), 1);
    }
    let out = run(
        "uploadg.com/drive/s/012345678901234567890123456789",
        &[
            (
                "GET",
                200,
                r#"window.bootstrapData = {"loaders":{"shareableLinkPage":{"link":{"hash":"abc","entry":{"name":"F"}},"folderChildren":{"data":[{"name":"a","id":1,"file_size":4}],"last_page":2,"total":2}}}};"#,
            ),
            (
                "shareable-links/abc|page=2|x-xsrf-token",
                200,
                r#"{"folderChildren":{"data":[{"name":"b","id":2,"file_size":5}],"last_page":2}}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.items.len(), 2);
    assert!(!is_container(&out.items[1].url));
    Ok(())
}
#[test]
fn galleries_and_hosters() -> Test {
    for (url, body, path) in [
        (
            "saikoanimes.net/baixarr/?id=ab",
            r"<nav class='container-down' data-url='https://example.org/a'><i class='down-icon'></i>a</nav>",
            "/a",
        ),
        (
            "pornhost.com/12/",
            r#"<div class="report button"><div class="thumb"><a href="/12/1.html">"#,
            "/12/1.html",
        ),
        (
            "upfiles.app/f/Q",
            r#"<a href="/login"><a href="/f/Q"><a href="/Aa">"#,
            "/Aa",
        ),
        ("upsto.re/d/X", r#"<td class="left"><a href="/Ab">"#, "/Ab"),
        (
            "wrzuta.net/folder/ABCDEFGHI123",
            r#"<tr><td><a href="/file/12345678901234567890/A"></td><td>4 KB</td></tr>"#,
            "/file/12345678901234567890/A",
        ),
        (
            "www.xup.in/a,1",
            r#"<a href="http://www.xup.in/dl,12/a/">"#,
            "/dl,12/a/",
        ),
        (
            "thisvid.com/albums/ab/",
            r#"<div class="tumbpu"><img src="https://media.thisvid.com/contents/albums/main/50x50/1/2/3.jpg">"#,
            "/contents/albums/main/700x525/1/2/3.jpg",
        ),
    ] {
        let out = single(url, body)?;
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].url.path(), path);
    }
    let out = single(
        "akirabox.to/a/folder",
        r#"<div class="col"><span>(4 KB)</span><a href="/a/file" class="d-file-name">A</a><a href="/b/file" class="d-file-name">B</a>"#,
    )?;
    assert_eq!(out.items[1].size, Some(2000));
    assert_eq!(out.items[1].name.as_deref(), Some("B"));
    Ok(())
}
#[test]
fn failures() {
    for raw in ["premiumize.me/files", "zevera.com/files?folder_id=12"] {
        assert_eq!(run(raw, &[], None), Err(Error::AccountRequired));
    }
    assert_eq!(
        single("workupload.com/archive/A", r#"class="fa fa-shield-check""#),
        Err(Error::CaptchaRequired)
    );
    assert_eq!(
        run("ufile.io/f/X", &[("GET", 404, "")], None),
        Err(Error::NotFound)
    );
    assert!(matches!(
        run("ufile.io/f/X", &[("GET", 429, "")], None),
        Err(Error::RateLimited(_))
    ));
}
#[test]
fn subfolders_redirects_and_cancellation() -> Test {
    let out = run(
        "123pan.com/s/key#folderID=42",
        &[(
            "ParentFileId=42|SharePwd=p",
            200,
            r#"{"data":{"InfoList":[{"Type":0,"FileId":1,"FileName":"x","Size":2}]}}"#,
        )],
        Some("p"),
    )?;
    assert_eq!(out.items[0].password.as_deref(), Some("p"));
    let out = run(
        &format!("uloz.to/download-tracking/{}", "a".repeat(96)),
        &[("GET", 302, "/file/x")],
        None,
    )?;
    assert_eq!(out.items[0].url.path(), "/file/x");
    let cancel = CancelToken::default();
    cancel.cancel();
    let mock = Mock(Mutex::new(VecDeque::new()));
    assert_eq!(
        execute(
            &endpoint("https://rootz.so/folder/A")?,
            &Options::default(),
            &cancel,
            &mock
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
