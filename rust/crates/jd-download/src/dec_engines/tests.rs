use super::*;
use crate::hostweb::fixture::Fixture;
use std::fs;
type Test = Result<(), Box<dyn std::error::Error>>;

fn replay(raw: &str, routes: &str, bodies: &[&str]) -> Result<Output, Error> {
    let dir = tempfile::tempdir().map_err(|_| Error::Io)?;
    fs::write(dir.path().join("routes.txt"), routes).map_err(|_| Error::Io)?;
    for (i, s) in bodies.iter().enumerate() {
        fs::write(dir.path().join(i.to_string()), s).map_err(|_| Error::Io)?;
    }
    crawl_with_api(
        &Url::parse(raw).map_err(|_| Error::InvalidUrl)?,
        &Options::default(),
        &CancelToken::default(),
        &Fixture::new(dir.path().to_owned()),
    )
}

#[test]
fn annotations() -> Test {
    let urls = [
        "jd://directoryindex://https://example.org/files/",
        "https://x.high-way.me/dlt/abc/",
        "https://a.workers.dev/0:/foo/",
        "https://anotepad.com/notes/a1",
        "https://justpaste.it/A1",
        "https://jwpaste.com/v/123",
        "https://lnk.acb.im/A1",
        "https://paste2.org/A1",
        "https://pastehere.xyz/A1",
        "https://pastebin.com/raw/A1",
        "https://pastehill.com/embed/a1",
        "https://textup.fr/A1",
        "https://compupaste.com/?v=A1",
        "https://gpaste.us/a1",
        "https://ivpaste.com/view.php?id=A1",
        "https://pasfox.com/A1",
        "https://pasted.co/a1",
        "https://spaste.com/p?c=1234567890",
        "https://zpaste.net/p/A1",
        "https://bit.ly/A1",
        "https://abc.dlc.ovh/online/mostrar/a",
        "https://katfile.dlc.ovh/enlace/redireccion/b",
        "https://khsm.io/link/12",
        "https://ponychan.net/b/2.html",
        "https://uboachan.net/b/res/12.html",
        "https://8chan.moe/b/res/12.html#q3",
    ];
    for raw in urls {
        let url = Url::parse(raw)?;
        assert!(is_container(&url), "{url}");
        assert!(link_id(&url).is_some());
    }
    assert!(ALL_DOMAINS.windows(2).all(|pair| pair[0] < pair[1]));
    for raw in [
        "https://example.org/files/",
        "https://bit.ly.example.org/a",
        "https://evil.pastebin.com/A1",
        "https://pastebin.com/a/b",
        "https://justpaste.it/about",
        "https://controlc.com/login",
        "https://8chan.se/b/index.html",
        "https://user@bit.ly/a",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    assert_eq!(
        link_id(&Url::parse("http://www.pastebin.com/raw.php?i=A1")?).as_deref(),
        Some("pastebin.com://A1")
    );
    Ok(())
}

#[test]
fn paste_blocks() -> Test {
    for (host, element) in [
        ("anotepad.com/notes/a1", "div class='plaintext'"),
        ("justpaste.it/A1", "div id='articleContent'"),
        ("jwpaste.com/v/123", "pre"),
        ("lnk.acb.im/A1", "div class='base-block'"),
        ("paste2.org/A1", "ol class='highlight code'"),
        ("pastehere.xyz/A1", "div id='p_data'"),
        ("pastebin.com/raw/A1", "textarea"),
        ("textup.fr/A1", "div id='page-inner'"),
        ("compupaste.com/?v=A1", "div class='tab_content'"),
        ("gpaste.us/a1", "div class='overthrow content'"),
        ("pasfox.com/A1", "div id='myTabContent'"),
        ("pasted.co/a1", "div class='paste-content'"),
        ("spaste.com/p?c=1234567890", "div class='pasteContent'"),
        ("zpaste.net/p/A1", "div id='zPaste-links'"),
    ] {
        let raw = format!("https://{host}");
        let url = canonical(&Url::parse(&raw)?).ok_or(Error::InvalidUrl)?;
        let html = format!(
            "<a href='/ad'>ad</a><{element}>https://files.example/a https://files.example/a pw: test</{}>",
            element.split_whitespace().next().ok_or(Error::Protocol)?
        );
        let out = replay(
            &raw,
            &format!("GET {} -> 200 text/html 0", url.path()),
            &[&html],
        )?;
        assert_eq!(out.items.len(), 1, "{host}");
        assert_eq!(out.items[0].password.as_deref(), Some("test"));
        assert_eq!(out.items[0].url.as_str(), "https://files.example/a");
    }
    Ok(())
}
#[test]
fn paste_requests() -> Test {
    let out = replay(
        "https://pastehill.com/embed/a1",
        "GET /a1 -> 200 text/html 0 set-cookie:s=a\nPOST /get-paste q:slug=a1 q:_token=x c:s=a -> 200 application/json 1",
        &[
            "<meta name='csrf-token' content='x'>",
            r#"{"content":"aHR0cHM6Ly9maWxlcy5leGFtcGxlL2E="}"#,
        ],
    )?;
    assert_eq!(out.items[0].url.as_str(), "https://files.example/a");
    let out = replay(
        "https://ivpaste.com/view.php?id=A1",
        "GET /v/A1 -> 200 text/html 0\nGET /p/A1 -> 200 text/html 1",
        &[
            "ok",
            "<pre><a href='https://files.example/b'>file</a></pre>",
        ],
    )?;
    assert_eq!(out.items[0].url.path(), "/b");
    assert_eq!(
        replay(
            "https://gpaste.us/a1",
            "GET /a1 -> 200 text/html 0",
            &["<input type='password'>"]
        ),
        Err(Error::PasswordRequired)
    );
    assert_eq!(
        replay(
            "https://pasfox.co/a1",
            "GET /a1 -> 200 text/html 0",
            &["<form id='form_captcha'>"]
        ),
        Err(Error::CaptchaRequired)
    );
    Ok(())
}
#[test]
fn indexes() -> Test {
    let html = r#"<title>Index of /files/</title>
 <tr><td><a href="../">Parent</a></td><td>-</td></tr>
 <tr><td><a href="file%201">file</a></td><td>1.5K</td></tr>
 <tr><td><a href="child/">child</a></td><td class="s">-&nbsp;</td></tr>
 <tr class="file"><span class="name">c.zip</span><td data-size="15"></td></tr>
 <a href="d.rar">d.rar</a>  12-Jan-2020 10:00   999
 "#;
    let out = replay(
        "jd://directoryindex://https://example.org/files/",
        "GET /files/ -> 200 text/html 0",
        &[html],
    )?;
    assert_eq!(out.items.len(), 4);
    assert_eq!(out.items[0].name.as_deref(), Some("file 1"));
    assert_eq!(out.items[0].size, Some(1500));
    assert_eq!(out.items[1].subdir.as_deref(), Some("files/child"));
    assert_eq!(out.items[2].size, Some(15));
    assert_eq!(out.items[3].size, Some(999));
    Ok(())
}
#[test]
fn drive_pages() -> Test {
    let out = replay(
        "https://a.workers.dev/0:/foo/",
        "GET /0:/foo/ -> 200 text/html 0\nPOST /0:/foo/ q:page_index=0 -> 200 application/json 1\nPOST /0:/foo/ q:page_token=n -> 200 application/json 2\nPOST /0:/foo/ -> 500 text/html 0",
        &[
            "",
            r#"{"data":{"files":[{"name":"a b","mimeType":"application/octet-stream","size":"123"}]},"nextPageToken":"n"}"#,
            r#"{"files":[{"name":"sub","mimeType":"application/vnd.google-apps.folder"}]}"#,
        ],
    )?;
    assert_eq!(out.items[0].url.path(), "/0:/foo/a%20b");
    assert_eq!(out.items[0].size, Some(123));
    assert_eq!(out.items[1].url.path(), "/0:/foo/sub/");
    Ok(())
}

#[test]
fn redirect_targets() -> Test {
    let out = replay(
        "http://bit.ly/A1",
        "GET /A1 -> 302 text/html redirect:https://bitly.com/a/warning?hash=a&url=https%3A%2F%2Ffiles.example%2Fa",
        &[],
    )?;
    assert_eq!(out.items[0].url.as_str(), "https://files.example/a");
    for host in ["abc.dlc.ovh", "katfile.dlc.ovh"] {
        let out = replay(
            &format!("https://{host}/enlace/redireccion/b"),
            "GET /enlace/redireccion/b -> 200 text/html 0",
            &["<meta http-equiv='refresh' content='0; url=https://files.example/a'>"],
        )?;
        assert_eq!(out.items[0].url.path(), "/a");
    }
    let out = replay(
        "https://khsm.io/link/12",
        "GET /link/12 -> 200 text/html 0",
        &[r#""https://x.example/download/a" "https://x.example/download/b""#],
    )?;
    assert_eq!(out.items.len(), 2);
    Ok(())
}
#[test]
fn board_partial_and_thread() -> Test {
    let out = replay(
        "https://ponychan.net/b/2.html",
        "GET /b/index.html -> 200 text/html 0\nGET /b/2.html -> 404 text/html 0",
        &[
            r#"<header><h1>Board</h1></header><div class="file"><a href="/b/src/123.jpg">x</a><span class="postfilename">name.jpg</span> (2 KB)</div><form action="2.html"><input value="Next"></form>"#,
        ],
    )?;
    assert_eq!(out.partial, Some(Error::NotFound));
    assert_eq!(out.items[0].name.as_deref(), Some("123_name.jpg"));
    assert_eq!(out.items[0].size, Some(2000));
    let out = replay(
        "https://8chan.moe/b/res/12.html#q3",
        "GET /b/res/12.json -> 200 application/json 0",
        &[
            r#"{"boardName":"Board","files":[{"path":"/a","size":1,"originalName":"a.png"}],"posts":[{"postId":3,"files":[{"path":"/x.jpg","size":55}]}]}"#,
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].name.as_deref(), Some("x.jpg"));
    Ok(())
}
#[test]
fn cancelled() -> Test {
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(
            &Url::parse("https://bit.ly/A1")?,
            &Options::default(),
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn highway_filters_duplicate_archive_and_admin() -> Test {
    let html = r#"<title>Index of /torrent/</title>
 <a href="0123456789012345678901234567890123456789.zip">all</a> 12-Jan-2020 10:00 45
 <a href="__ADMIN__/">admin</a> 12-Jan-2020 10:00 -
 <a href="file.bin">file</a> 12-Jan-2020 10:00 45
 "#;
    let out = replay(
        "https://torrent.high-way.me/dlt/abc/",
        "GET /dlt/abc/ -> 200 text/html 0",
        &[html],
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].name.as_deref(), Some("file.bin"));
    assert_eq!(out.package.as_deref(), Some("abc"));
    Ok(())
}
