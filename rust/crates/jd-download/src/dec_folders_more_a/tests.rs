use super::*;
use crate::probe::Response;
use std::{
    collections::VecDeque,
    io::{self, Cursor},
    sync::Mutex,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const ROUTES: &[(&str, bool)] = &[
    ("cloud.saikoanimes.net/share/ABC/files/aa-bb", true),
    ("download.saikoanimes.net/drive/s/abc:X", true),
    ("storage.saikoanimes.net/drive/s/abc", true),
    ("easyupload.io/abc", true),
    ("emload.com/folder/1", true),
    ("emload.al/v2/folder/2", true),
    ("wdupload.com/folder/3", true),
    ("fshare.vn/folder/ABC", true),
    ("file-upload.net/gal-1/a/2.html", true),
    ("fileconvoy.com/dfl.php?id=abc", true),
    ("filefactory.com/share/fi:a,fi:b", true),
    ("filefactory.com/folder/0123456789abcdef", true),
    ("filer.net/folder/a", true),
    ("de.files.fm/u/AA", true),
    ("filesmonster.com/folders.php?fid=42", true),
    ("filesfly.cc/folders/0123456789", true),
    (
        "fireload.com/folder/0123456789abcdef0123456789abcdef/test",
        true,
    ),
    ("up.4share.vn/dlist/0123456789abcdef", true),
    ("4shared.com/dir/AA/2/slug", true),
    ("4shared-china.com/minifolder/aa", true),
    ("4s.io/folder/x", true),
    ("transfert.free.fr/AB", true),
    ("foo.fromsmash.com/foo", true),
    ("gigapeta.com/folder/aaaaaaaaaa", true),
    ("high-way.me/download.php#torrent", true),
    ("high-way.me/pages/center/", true),
    ("cloud.high-way.me/cloud/TV/", true),
    ("hu.lk/abc", true),
    ("hulkshare.com/playlist/12", true),
    ("idrive.com/idrive/sh/sh?k=aa", true),
    ("idrive.com/idrive/sh/sh/aa/sub", true),
    ("jumploads.com/folder/abc", true),
    ("goloady.com/folder/abc/slug", true),
    ("app.koofr.net/links/aa-bb?path=%2F", true),
    ("koofr.eu/short", true),
    ("k00.fr/xyz", true),
    ("kshared.com/folder/a", true),
    ("public.livedrive.com/portal/public-shares/user", true),
    ("members.luscious.net/albums/test_42/", true),
    ("meocloud.pt/link/aa/root", true),
    ("www.cloud.saikoanimes.net/share/a/files/aa", false),
    ("fshare.vn/file/AB", false),
    ("files.fm/f/abc", false),
    ("4share.vn/f/0123456789abcdef", false),
    ("luscious.net/albums/test", false),
    ("filefactory.com/folder/abc", false),
    ("idrive.com/idrive/sh/sh?k=a", false),
    ("fileconvoy.com/gf.php?id=abc", false),
    ("unrelated.filer.net/folder/a", false),
    ("high-way.me/download.php", false),
    ("gigapeta.com/folder/abcdef", false),
];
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
        let mime = "text/html";
        let mut r = http::Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, mime);
        if status == 302 {
            r = r.header(header::LOCATION, data);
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
fn run(raw: &str, steps: &[(&str, u16, &str)], password: Option<&str>) -> Result<Output, Error> {
    let api = Mock(Mutex::new(steps.iter().copied().collect()));
    let options = Options {
        password: password.map(str::to_owned),
        ..Options::default()
    };
    let result = execute(
        &url(&format!("https://{raw}"))?,
        &options,
        &CancelToken::default(),
        &api,
    );
    assert!(api.0.lock().map_err(|_| Error::Io)?.is_empty());
    result
}
#[test]
fn java_annotation_cases() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 36);
    assert_eq!(
        ALL_DOMAINS.iter().copied().collect::<HashSet<_>>().len(),
        36
    );
    for &(raw, valid) in ROUTES {
        let u = url(&format!("http://{raw}"))?;
        assert_eq!(is_container(&u), valid, "{raw}");
        assert_eq!(link_id(&u).is_some(), valid);
        if let Some(c) = canonical(&u) {
            assert_eq!(c.scheme(), "https");
            assert_eq!(canonical(&c), Some(c.clone()));
            assert!(!is_container(&selected(c, "one")));
        }
    }
    Ok(())
}
#[test]
fn local_shares_and_restrictions() -> Test {
    let output = run("filefactory.com/share/fi:a,fi:b", &[], None)?;
    assert_eq!(output.items.len(), 2);
    assert_eq!(
        output.items[0].url.as_str(),
        "https://www.filefactory.com/file/a"
    );
    assert_eq!(
        output.items[1].url.as_str(),
        "https://www.filefactory.com/file/b"
    );
    for raw in ["high-way.me/pages/center", "cloud.high-way.me/cloud/TV"] {
        assert_eq!(run(raw, &[], None), Err(Error::AccountRequired));
    }
    for (status, body, error) in [
        (404, "", Error::NotFound),
        (200, "> This link only for premium", Error::AccountRequired),
        (403, "g-recaptcha", Error::CaptchaRequired),
        (
            429,
            "",
            Error::RateLimited(Some(std::time::Duration::from_secs(300))),
        ),
    ] {
        assert_eq!(
            run("emload.al/folder/a", &[("GET", status, body)], None),
            Err(error)
        );
    }
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        execute(
            &url("https://files.fm/u/code")?,
            &Options::default(),
            &token,
            &Mock(Mutex::default())
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn folder_api_replays() -> Test {
    let output = run(
        "fshare.vn/folder/ABC",
        &[(
            "linkcode=ABC",
            200,
            r#"{"current":{"name":"Root"},"items":[{"linkcode":"AA","name":"a.bin","mimetype":"application/octet-stream","size":9},{"linkcode":"BB","name":"Sub","size":0}]}"#,
        )],
        None,
    )?;
    assert_eq!(output.package.as_deref(), Some("Root"));
    assert_eq!(
        output.items[0].url.as_str(),
        "https://www.fshare.vn/file/AA"
    );
    assert_eq!(output.items[0].size, Some(9));
    assert_eq!(output.items[1].subdir.as_deref(), Some("Sub"));
    let output = run(
        "filer.net/folder/a",
        &[
            ("/api/folder/a", 200, r#"{"code":201}"#),
            (
                "password=a%26b",
                200,
                r#"{"name":"Set","files":[{"hash":"abc","size":12,"name":"x.bin"}]}"#,
            ),
        ],
        Some("a&b"),
    )?;
    assert_eq!(output.items[0].url.as_str(), "https://filer.net/get/abc");
    assert_eq!(output.items[0].name.as_deref(), Some("x.bin"));
    assert_eq!(output.items[0].size, Some(12));
    let output = run(
        "4shared.com/folder/x/Root",
        &[
            ("GET", 200, ""),
            (
                "changeDir|dirId=x",
                200,
                r#"{"curdirName":"Root","info":{"files":[{"id":"aa","name":"file","size":9}],"dirs":[{"id":"bb","name":"Sub"}]}}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(
        output.items[0].url.as_str(),
        "https://www.4shared.com/file/aa/file.html"
    );
    assert_eq!(output.items[1].subdir.as_deref(), Some("Root/Sub"));
    Ok(())
}
#[test]
fn limits_and_partial_pages() -> Test {
    let u = url("https://gigapeta.com/folder/aaaaaaaaaa")?;
    let body =
        r#"<div id="content"><h1>Set</h1><a href="/dl/0123456789">x</a><a href="?p=2">2</a>"#;
    for (max_pages, max_items) in [(1, 9), (4, 1)] {
        let api = Mock(Mutex::new(VecDeque::from([("GET", 200, body)])));
        let options = Options {
            max_pages,
            max_items,
            password: None,
        };
        let output = execute(&u, &options, &CancelToken::default(), &api)?;
        assert_eq!(output.partial, None);
        assert_eq!(output.items.len(), 1);
    }
    let result = run(
        "gigapeta.com/folder/aaaaaaaaaa",
        &[("GET", 200, body), ("?p=2", 503, "")],
        None,
    )?;
    assert_eq!(result.partial, Some(Error::RateLimited(None)));
    assert_eq!(result.items[0].url.path(), "/dl/0123456789");
    Ok(())
}
#[test]
fn nested_shares() -> Test {
    let output = run(
        "cloud.saikoanimes.net/share/ABC/files/aa-bb",
        &[
            ("/api/sharing/ABC", 200, "{}"),
            (
                "/folders/aa-bb/ABC",
                200,
                r#"{"meta":{"root":{"data":{"attributes":{"name":"Root"}}}},"data":[{"data":{"type":"folder","id":"abcd","attributes":{"name":"Child"}}},{"data":{"type":"file","attributes":{"name":"a","file_url":"https://cdn.test/a","filesize":"2 KB"}}}]}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(output.items[0].subdir.as_deref(), Some("Root/Child"));
    assert_eq!(output.items[1].size, Some(2000));
    let output = run(
        "storage.saikoanimes.net/drive/s/abc",
        &[(
            "shareable-links/abc",
            200,
            r#"{"folderChildren":{"total":0},"link":{"id":5,"entry":{"url":"item","file_size":8,"name":"a"}}}"#,
        )],
        None,
    )?;
    assert_eq!(
        output.items[0].url.query(),
        Some("shareable_link=5&password=null&thumbnail=")
    );
    let output = run(
        "app.koofr.net/links/aa-bb",
        &[
            ("GET", 200, ""),
            ("password=key", 200, r#"{"isOnline":true,"name":"Root"}"#),
            (
                "bundle|path=%2F",
                200,
                r#"{"files":[{"type":"dir","name":"Sub"},{"type":"file","name":"a","size":5}]}"#,
            ),
        ],
        Some("key"),
    )?;
    assert!(is_container(&output.items[0].url));
    assert!(!is_container(&output.items[1].url));
    assert_eq!(output.items[1].password.as_deref(), Some("key"));
    Ok(())
}
#[test]
fn html_folders() -> Test {
    for (raw, body, path) in [
        (
            "easyupload.io/set",
            r#"<a data-url="abc"></a><div class="col s8 left-align valign-wrapper"><p>A</p></div>"#,
            "/abc",
        ),
        (
            "emload.com/folder/1",
            r#"<h2>Folder: Set: 1 Files</h2><a href="https://emload.com/file/abc">a</a>"#,
            "/file/abc",
        ),
        (
            "file-upload.net/gal-1/a/2.html",
            r#"<a href="/download-1/a.html">a</a><a href="/about">b</a>"#,
            "/download-1/a.html",
        ),
        (
            "fileconvoy.com/dfl.php?id=abc",
            r#"<a href="/gf.php?id=a">A</a></td><td>1 KB</td>"#,
            "/gf.php",
        ),
        (
            "de.files.fm/u/AA",
            r#"<title>Set | files.fm</title>var objFilesData = {"1":{"hash":"abc","display_name":"a","size":12}};"#,
            "/down.php",
        ),
        (
            "filesmonster.com/folders.php?fid=42",
            r#"<a href="https://filesmonster.com/download.php?id=ab">a</a>"#,
            "/download.php",
        ),
        (
            "filesfly.cc/folders/0123456789",
            r#"<div class="info"><a href="/aaaaaaaaaaaa">a</a><span>Uploaded Monday | 2 MB</span></div>"#,
            "/aaaaaaaaaaaa",
        ),
        (
            "up.4share.vn/d/0123456789abcdef",
            r#"<h1>Folder: Set</h1><a href="/f/aaaaaaaaaaaaaaaa"><i></i>A</a>"#,
            "/f/aaaaaaaaaaaaaaaa",
        ),
        (
            "goloady.com/folder/AA",
            r#"<a href="/folder/BB" data-isd="1"><h2 id="file-name-1">Child</h2></a>"#,
            "/folder/BB",
        ),
        (
            "kshared.com/folder/a",
            r#"<a href="https://kshared.com/file/aa"><h2 id="file-name-aa">Name</h2><h2>2 KB</h2></a>"#,
            "/file/aa",
        ),
        (
            "meocloud.pt/link/aa/root",
            r#"<a data-url-download="https://cdn.test/a"></a><span class="file_size">2 KB</span>"#,
            "/a",
        ),
        (
            "hulkshare.com/playlist/12",
            r#"<div class="newPlayer" id="hsPlayer12" pid="12" rel="22"></div>"#,
            "/playlistsong/22",
        ),
    ] {
        let result = run(raw, &[("GET", 200, body)], None)?;
        assert_eq!(result.items.len(), 1, "{raw}");
        assert_eq!(result.items[0].url.path(), path, "{raw}");
        let item = &result.items[0];
        match path {
            "/abc" => assert_eq!(item.name.as_deref(), Some("A")),
            "/gf.php" => assert_eq!(item.size, Some(1000)),
            "/down.php" => assert_eq!(item.size, Some(12)),
            "/aaaaaaaaaaaa" => assert_eq!(item.size, Some(2_000_000)),
            "/file/aa" | "/a" => assert_eq!(item.size, Some(2000)),
            _ => {}
        }
    }
    Ok(())
}
#[test]
fn listing_requests() -> Test {
    let output = run(
        "fireload.com/folder/0123456789abcdef0123456789abcdef/test",
        &[
            ("GET", 200, "$('#nodeId').val('45')"),
            (
                "POST|nodeId=45|pageStart=0",
                200,
                r#"<li dtfullurl="https://fireload.com/item" dtfilename="demo.bin" dtsizeraw="99"></li>"#,
            ),
        ],
        None,
    )?;
    assert_eq!(output.items[0].size, Some(99));
    let output = run(
        "public.livedrive.com/portal/public-shares/user",
        &[
            ("GET", 200, ""),
            (
                "count=50",
                200,
                r#"{"resourceList":[{"fileId":1,"type":1,"name":"a","size":7}],"pageCount":1}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(
        output.items[0].url.path(),
        "/portal/public-shares/user/file/*_MQ=="
    );
    let output = run(
        "transfert.free.fr/a1",
        &[
            (
                "transfers/a1",
                200,
                r#"{"files":[{"path":"sub/a","size":"5"}]}"#,
            ),
            ("path=sub%2Fa", 200, r#"{"url":"https://cdn.test/a"}"#),
        ],
        None,
    )?;
    assert_eq!(output.items[0].subdir.as_deref(), Some("sub"));
    let output = run(
        "idrive.com/idrive/sh/sh/aa",
        &[
            ("GET", 200, r#"var share_Response = {"shareid":"a"};"#),
            (
                "shareProperties|shareid=a",
                200,
                r#"{"serverAddress":"one.idrive.com","contents":[{"resourceType":"0","resourcePath":"/root"}]}"#,
            ),
            (
                "browseFolder|p=%2Froot",
                200,
                r#"{"message":"SUCCESS","path":"/root","contents":[{"name":"a","size":3}]}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(output.items[0].subdir.as_deref(), Some("root"));
    Ok(())
}
#[test]
fn transfer_and_album() -> Test {
    let output = run(
        "foo.fromsmash.com/foo",
        &[
            (
                "POST|/account",
                200,
                r#"{"account":{"token":{"token":"sample"}}}"#,
            ),
            (
                "target/foo.fromsmash.com%2Ffoo",
                200,
                r#"{"target":{"target":"abc","url":"https://one.fromsmash.co/"}}"#,
            ),
            ("preview|Bearer sample", 403, ""),
            (
                "smash-authorization|eA==",
                200,
                r#"{"transfer":{"status":"Uploaded","title":"Set"}}"#,
            ),
            (
                "files/preview|limit=9",
                200,
                r#"{"files":[{"name":"sub/a.bin","size":24,"download":"https://cdn.test/a"}]}"#,
            ),
        ],
        Some("x"),
    )?;
    assert_eq!(output.items[0].name.as_deref(), Some("a.bin"));
    assert_eq!(output.items[0].subdir.as_deref(), Some("sub"));
    let output = run(
        "members.luscious.net/albums/one-two_42/",
        &[
            ("GET", 200, r#"<a href="/download/r/1/42/">Zip</a>"#),
            ("/download/r/1/42/", 302, "https://9cloud.us/demo"),
            (
                "PictureListInsideAlbum",
                200,
                r#"{"data":{"picture":{"list":{"items":[{"id":1,"url_to_video":"/a.mp4","url_to_original":"/a.jpg"},{"id":2,"thumbnails":[{"height":5,"url":"/b"},{"height":3,"size":"xMax","url":"/c"}]}]}}}}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(output.items[0].name.as_deref(), Some("one two.zip"));
    assert_eq!(output.items[1].url.path(), "/a.mp4");
    assert_eq!(output.items[2].url.path(), "/c");
    Ok(())
}
#[test]
fn form_and_export() -> Test {
    let result = run(
        "gigapeta.com/folder/aaaaaa1111",
        &[
            (
                "GET",
                200,
                r#"<form action="/unlock" method="post"><input name="dirpass"><input type="hidden" name="token" value="demo"></form>"#,
            ),
            (
                "POST|/unlock|dirpass=a%26b|token=demo",
                200,
                r#"<a href="/dl/123456789a">a</a>"#,
            ),
        ],
        Some("a&b"),
    )?;
    assert_eq!(result.items[0].password.as_deref(), Some("a&b"));
    let result = run(
        "filefactory.com/folder/0123456789abcdef",
        &[
            ("GET", 200, "/folder/0123456789abcdef/?export=1"),
            (
                "?export=1",
                200,
                "url,size,filename\nhttps://www.filefactory.com/file/x,12,\"a,b.bin\"",
            ),
        ],
        None,
    )?;
    assert_eq!(result.items[0].name.as_deref(), Some("a,b.bin"));
    Ok(())
}
