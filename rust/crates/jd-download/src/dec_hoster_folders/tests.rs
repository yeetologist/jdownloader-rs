use super::*;
use crate::probe::Response;
use std::{
    collections::VecDeque,
    io::{self, Cursor},
    sync::Mutex,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const POSITIVE: &[&str] = &[
    "alterupload.com/en/dir/A1",
    "buzzheavier.com/123456789abc",
    "krakenfiles.com/profiles/alice/files/xyz",
    "send.cm/e/pack",
    "userscloud.com/s/foo",
    "sendgb.com/en/download/abc",
    "sendspace.com/filegroup/a%2B",
    "swisstransfer.com/d/abc-1",
    "we.tl/t-test",
    "1.gigafile.nu/12-xyz",
    "xgf.nu/abc",
    "www.xgf.nu/XYZ",
    "grosfi.ch/ABC",
    "nitro.download/folder/123/ABC=",
    "alfafile.net/folder/xyz",
    "fileditchalbums.st/0123456789?p=2",
    "anon.services/folder/0123456789abcdef0123456789abcdef",
    "doodstream.com/f/a",
    "dropmb.com/share/AB",
    "mega2.cc/en/123",
    "mountfile.net/d/abc",
    "webshare.cz/#/folder/abcd1234",
    "transfer.it/t/0123456789Ab",
    "w-si.link/dl/Ab12/xyz",
    "collect.wetransfer.com/board/b123",
    "video.mega.dp.ua/?video=abc",
    "sendgb.com/upload/?utm_source=ABC",
    "fuckingfast.net/123456789abc",
    "sendspace.com/folder/abc",
    "swisstransfer.com/dl/test",
];
const NEGATIVE: &[&str] = &[
    "1fichier.com/?abcde",
    "buzzheavier.com/123456789abc/download",
    "krakenfiles.com/view/a/file.html",
    "send.cm/123456789012",
    "send.now/d/abc",
    "sendgb.com/download/a/b",
    "sendspace.com/file/a",
    "swisstransfer.com/api/links/foo",
    "collect.wetransfer.com/board/abc/file",
    "gigafile.nu/12-abc",
    "xgf.nu/a/b",
    "nitroflare.com/view/abc",
    "alfafile.net/file/a",
    "fileditchalbums.st/123",
    "anon.services/file/0123456789abcdef0123456789abcdef",
    "dood.re/e/abc",
    "dood.to/d/abc",
    "dropmb.com/api/shares/123",
    "mega.dp.ua/f/1/0123456789abcdef0123456789abcdef",
    "mountfile.net/Abc",
    "webshare.cz/#/file/abcd1234",
    "transfer.it/t/short",
    "wesendit.com/dl/a/b/c",
    "evil.send.cm/s/x",
    "send.cm.evil/s/x",
    "we.tl/downloads/0123456789abcdef0123456789abcdef0123456789abcd/abcd",
];

#[test]
fn java_routes_and_file_boundaries() -> Test {
    assert_eq!(
        ALL_DOMAINS.iter().copied().collect::<HashSet<_>>().len(),
        90
    );
    assert_eq!(ALL_DOMAINS.len(), 90);
    for raw in POSITIVE {
        let u = endpoint(&format!("http://{raw}"))?;
        assert!(is_container(&u), "{u}");
        let normalized = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(normalized.scheme(), "https");
        assert_eq!(canonical(&normalized).as_ref(), Some(&normalized));
        assert_eq!(link_id(&normalized), link_id(&u));
        assert!(!is_container(&selected(&normalized, "item")));
    }
    for raw in NEGATIVE {
        let u = endpoint(&format!("https://{raw}"))?;
        assert!(!is_container(&u), "{u}");
        assert_eq!(canonical(&u), None);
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
        let mime = if url.host_str() == Some("webshare.cz") {
            "application/xml"
        } else {
            "text/html"
        };
        let mut r = http::Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, mime);
        if status == 302 {
            r = r.header(header::LOCATION, data);
        }
        if url.path() == "/dl/abc" {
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

#[test]
fn html_rows_and_packages() -> Test {
    for (url, body, name) in [
        (
            "buzzheavier.com/123456789abc",
            r#"<a href="/aaaaaaaaaaaa">a</a><td class="text-center">4 KB</td>"#,
            "a",
        ),
        (
            "krakenfiles.com/profiles/b",
            r#"<a href="/view/x/file.html" class="title">a</a><div class="nk-file-meta"><div class="tb-sub">4 KB</div>"#,
            "a",
        ),
        (
            "sendspace.com/folder/a",
            r#"<h1 class="droid">F</h1><a href="/file/b">a</a></td><td>4 KB</td>"#,
            "a",
        ),
        (
            "sendspace.com/filegroup/a",
            r#"<div class="groupedFile"><h4><b>a</b>4 KB</h4><a href="/file/b">b</a></div></div>"#,
            "a",
        ),
        (
            "grosfi.ch/ABC",
            r#"<div class="file_name"><a href="/ABC_2">a</a></div><b class="file_size">4 KB</b>"#,
            "a",
        ),
        (
            "fileditchalbums.st/1234567890",
            r#"<article class="card"><a class="name" href="https://files.test/a">a</a><span class="size">4 KB</span></article>"#,
            "a",
        ),
        (
            "mountfile.net/d/b",
            r#"<a href="/ABC" target="_blank">a</a></td> <td>4 KB</td>"#,
            "a",
        ),
        (
            "dood.to/f/b",
            r#"<li class="d-flex flex-wrap align-items-center justify-content-between mb-2"><a href="/d/file">x</a><div class="name"><h4>a</h4><span class="d-inline-block mr-1">4 KB</span></div></li>"#,
            "a.mp4",
        ),
        (
            "mega.dp.ua/ABC",
            r#"<tr><td><div class="urlfile">a</div><a href="https://mega.dp.ua/f/1/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">x</a><td style="x">4 KB</td></tr>"#,
            "a",
        ),
    ] {
        let out = run(url, &[("GET", 200, body)], None)?;
        assert_eq!(out.items.len(), 1, "{url}");
        assert_eq!(out.items[0].name.as_deref(), Some(name), "{url}");
        assert_eq!(out.items[0].size, Some(4000), "{url}");
    }
    let out = run(
        "alfafile.net/folder/b",
        &[(
            "GET",
            200,
            r#"<span class="ico_folder"></span>Pack<em><a href="/file/a">a</a><a href="/folder/b">b</a>"#,
        )],
        None,
    )?;
    assert_eq!(out.package.as_deref(), Some("Pack"));
    assert_eq!(out.items.len(), 1);
    Ok(())
}

#[test]
fn listing_requests_and_metadata() -> Test {
    for (url, request, body) in [
        (
            "nitroflare.net/folder/42/AB=",
            "POST|/ajax/folder.php|userId=42&folder=AB%3D&perPage=100&page=1",
            r#"{"total":1,"name":"F","files":[{"name":"a","url":"view/ABC","size":"12 B"}]}"#,
        ),
        (
            "webshare.cz/#/folder/abcdefgh",
            "POST|ident=abcdefgh&offset=0&limit=100&wst=",
            "<name>F</name><file><ident>abc</ident><name>a</name><size>12</size></file>",
        ),
        (
            "w-si.link/dl/Abc",
            "POST|api-prod.wesendit.com|publicId",
            r#"{"name":"F","files":[{"id":"f","name":"a","size":12}]}"#,
        ),
        (
            "anon.services/folder/0123456789abcdef0123456789abcdef",
            "GET|/api/folders/",
            r#"{"folder_name":"F","files":[{"file_uuid":"0123456789abcdef0123456789abcdef","filename":"a","size":12}]}"#,
        ),
        (
            "swisstransfer.com/d/abc",
            "GET|/api/links/abc",
            r#"{"data":{"container":{"message":"F","files":[{"UUID":"u","fileName":"a","receivedSizeInBytes":12}]}}}"#,
        ),
        (
            "swisstransfer.com/dl/abc",
            "GET|/dl/abc",
            r#"<script data-page="app">{"props":{"transfer":{"title":"F","files":[{"id":"u","path":"dir/a","size":12}]}}}</script>"#,
        ),
    ] {
        let mut steps = vec![];
        if url.starts_with("nitroflare.net/") {
            steps.push(("GET|nitroflare.com/", 200, "nitroflare.com"));
        }
        steps.push((request, 200, body));
        let out = run(url, &steps, None)?;
        assert_eq!(out.package.as_deref(), Some("F"), "{url}");
        assert_eq!(out.items[0].name.as_deref(), Some("a"));
        assert_eq!(out.items[0].size, Some(12));
    }
    Ok(())
}

#[test]
fn passwords_and_per_file_identity() -> Test {
    let out = run(
        "sendgb.com/abc",
        &[
            (
                "GET|/api/download/abc",
                200,
                r#"{"ok":true,"is_protected":true}"#,
            ),
            (
                "POST|/verify-password|application/json|a+b",
                200,
                r#"{"ok":true}"#,
            ),
            (
                "GET|?password=a%2Bb",
                200,
                r#"{"ok":true,"files":[{"name":"a","selection_id":"1"},{"name":"b","selection_id":"2"}]}"#,
            ),
        ],
        Some("a+b"),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].password.as_deref(), Some("a+b"));
    let out = run(
        "dropmb.com/share/abc",
        &[
            ("POST|/token|password", 200, "{}"),
            (
                "GET|/shares/abc",
                200,
                r#"{"files":[{"name":"a","id":1,"size":"3"}]}"#,
            ),
        ],
        Some("test"),
    )?;
    assert_eq!(out.items[0].url.path(), "/api/shares/abc/files/1");
    let out = run(
        "swisstransfer.com/dl/abc",
        &[
            ("GET", 200, r#"{"version":"v","props":{}}"#),
            (
                "POST|x-inertia-version|x-xsrf-token|a+b|password=a%2Bb",
                200,
                r#"{"props":{"transfer":{"files":[{"id":"u","path":"a","size":3}]}}}"#,
            ),
        ],
        Some("a+b"),
    )?;
    assert_eq!(out.items.len(), 1);
    let out = run(
        "1fichier.com/dir/ABC",
        &[
            (
                "?json=1",
                200,
                r#"[{"filename":"a","size":42,"link":"https://1fichier.com/?abcde"}]"#,
            ),
            ("?lg=en", 200, "<b>Shared folder F</b>"),
        ],
        None,
    )?;
    assert_eq!(out.package.as_deref(), Some("F"));
    Ok(())
}

#[test]
fn transfer_and_short_links() -> Test {
    let out = run(
        "xgf.nu/abc",
        &[("GET", 302, "https://12.gigafile.nu/12-abc")],
        None,
    )?;
    assert_eq!(out.items[0].url.path(), "/12-abc");
    let out = run(
        "12.gigafile.nu/12-abc",
        &[(
            "GET",
            200,
            r#"var files = [{"file":"x","size":1},{"file":"y","size":2}]; var file = "zip";"#,
        )],
        None,
    )?;
    assert_eq!(out.items.len(), 2);
    let out = run(
        "transfer.it/t/0123456789Ab",
        &[
            ("POST|domain=transferit|xi", 200, r#"[{"t":"UGFjaw"}]"#),
            (
                "POST|&x=0123456789Ab",
                200,
                r#"[{"f":[{"t":1,"h":"d"},{"t":0,"h":"n","p":"d","s":100}]}]"#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.package.as_deref(), Some("Pack"));
    assert_eq!(out.items[0].subdir.as_deref(), Some("d"));
    let out = run(
        "we.tl/t-test",
        &[
            (
                "GET",
                302,
                "https://wetransfer.com/downloads/0123456789abcdef0123456789abcdef0123456789abcd/abcd",
            ),
            (
                "GET|/downloads/",
                200,
                r#"<meta name="csrf-token" content="xyz">"#,
            ),
            (
                "POST|prepare-download|x-csrf-token|xyz|security_hash",
                200,
                r#"{"state":"downloadable","items":[{"id":"file","name":"dir/a","size":12}]}"#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("t-test/dir"));
    let items = (0..20)
        .map(|i| json!({"id":i,"name":"a"}))
        .collect::<Vec<_>>();
    let board = json!({"total_items":21,"name":"Pack","items":items}).to_string();
    let out = run(
        "boards.wetransfer.com/board/abc",
        &[
            ("POST|/authorize", 200, r#"{"token":"synthetic"}"#),
            ("GET|Bearer synthetic", 200, &board),
            ("GET|items?offset=20", 200, r#"[{"id":"b","name":"b"}]"#),
        ],
        None,
    )?;
    assert_eq!(out.items.len(), 21);
    Ok(())
}

#[test]
fn pagination_and_typed_failures() -> Test {
    let single = run(
        "send.now/s/abc",
        &[(
            "GET",
            200,
            r#"<a href="/123456789abc" class="tx-dark">one</a><span class="label label-success">4 KB</span>"#,
        )],
        None,
    )?;
    assert_eq!(single.package.as_deref(), Some("abc"));
    assert_eq!(single.items[0].name.as_deref(), Some("one"));
    assert_eq!(single.items[0].size, Some(4000));
    let first_page = r#"<a href="/123456789abc" class="tx-dark">one</a><a class="page-link" href="/?op=user_public&amp;page=2">2</a>"#;
    let out = run(
        "send.cm/e/abc",
        &[
            ("GET|/s/abc", 200, first_page),
            (
                "GET|op=user_public&page=2",
                200,
                r#"<a href="/123456789abc">one</a><a href="/123456789abd">two</a>"#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.items.len(), 2);
    let out = run(
        "send.now/s/abc",
        &[("GET", 200, first_page), ("GET", 429, "")],
        None,
    )?;
    assert!(matches!(out.partial, Some(Error::RateLimited(_))));
    let out = run(
        "fileditchalbums.st/1234567890",
        &[
            (
                "GET",
                200,
                r#"<a rel="next"><select id="fda-pp"><option value="20" selected><option value="100"></select>"#,
            ),
            (
                "GET|fda_pp=100",
                200,
                r#"<article class="card"><a class="name" href="https://files.test/one">a</a></article><a href="?p=2">"#,
            ),
            (
                "GET|?p=2",
                200,
                r#"<article class="card"><a class="name" href="https://files.test/two">b</a></article>"#,
            ),
        ],
        None,
    )?;
    assert_eq!(out.items.len(), 2);
    Ok(())
}

#[test]
fn restrictions_and_cancellation() -> Test {
    assert_eq!(
        run(
            "swisstransfer.com/d/abc",
            &[(
                "GET|authorization|YWJj",
                200,
                r#"{"data":{"type":"wrong_password"}}"#
            )],
            Some("abc")
        ),
        Err(Error::PasswordRequired)
    );
    assert_eq!(
        run("dropmb.com/share/abc", &[("POST", 403, "")], None),
        Err(Error::PasswordRequired)
    );
    assert_eq!(
        run(
            "krakenfiles.com/profiles/b",
            &[("GET", 200, "This profile is private")],
            None
        ),
        Err(Error::AccountRequired)
    );
    assert_eq!(
        run("send.cm/s/b", &[("GET", 200, ">Files not found")], None),
        Err(Error::NotFound)
    );
    assert_eq!(
        run("mountfile.net/d/abc", &[("GET", 404, "")], None),
        Err(Error::NotFound)
    );
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        execute(
            &endpoint("https://send.cm/s/abc")?,
            &Options::default(),
            &token,
            &Mock(Mutex::default())
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn password_forms_and_folder_scope() -> Test {
    let out = run(
        "1fichier.com/dir/ABC",
        &[
            ("GET|?json=1", 200, ""),
            (
                "GET|?lg=en",
                200,
                r#"<form action="/dir/ABC"><input name="pass"></form>"#,
            ),
            (
                "POST|?lg=en?json=1|pass=a%2Bb",
                200,
                r#"<a href="https://1fichier.com/?abcde">file</a></td><td>4 KiB</td>"#,
            ),
        ],
        Some("a+b"),
    )?;
    assert_eq!(out.items[0].password.as_deref(), Some("a+b"));
    assert_eq!(out.items[0].size, Some(4096));
    let out = run(
        "mega.dp.ua/ABC",
        &[
            (
                "GET",
                200,
                r#"<form action="/ABC"><input name="key" value="1"><input name="pass"></form>"#,
            ),
            (
                "POST|key=1&pass=a%2Bb",
                200,
                r#"<tr><td><div class="urlfile">a</div><a href="https://mega.dp.ua/f/1/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">x</a><td style="x">1.5 MB</td></tr>"#,
            ),
        ],
        Some("a+b"),
    )?;
    assert_eq!(out.items[0].size, Some(1_500_000));
    let blocked = run(
        "mega.dp.ua/ABC",
        &[(
            "GET",
            200,
            r#"<form action="https://mega2.cc/ABC"><input name="pass"></form>"#,
        )],
        Some("synthetic"),
    );
    assert_eq!(blocked, Err(Error::Restricted));
    Ok(())
}
