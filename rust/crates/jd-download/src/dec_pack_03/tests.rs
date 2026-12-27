use super::*;
use crate::probe::Response;
use std::{
    fmt::Write as _,
    io::{self, Read},
    sync::Mutex,
};

type Test = Result<(), Box<dyn std::error::Error>>;
struct Replies<'a>(Mutex<std::slice::Iter<'a, (&'a str, u16, &'a str)>>);
impl Replies<'_> {
    fn reply(&self, u: &Url, h: &HeaderMap, data: Option<&str>) -> io::Result<Response> {
        let (path, status, text) = *self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .next()
            .ok_or_else(|| io::Error::other("unexpected request"))?;
        assert_eq!(&u[url::Position::BeforePath..], path);
        if path == "/shared" {
            let v: Value = serde_json::from_str(data.ok_or_else(|| io::Error::other("no body"))?)?;
            assert_eq!(v["Limit"], 100);
            assert_eq!(v["HashValue"], "abc");
            if !text.contains("NextToken") {
                assert_eq!(v["NextToken"], "second");
            }
        }
        if path == "/unlock" {
            assert_eq!(data, Some("pass=a%26b"));
        }
        if path == "/abcdefghij.json" && status == 200 {
            assert_eq!(h["x-download-pass"], "a&b");
            assert_eq!(h["referer"], "https://dropden.com/abcdefghij");
        }
        let mut builder = http::Response::builder().status(status);
        if status == 302 {
            builder = builder.header("location", text);
        }
        let reader: Box<dyn Read + Send> = Box::new(io::Cursor::new(text.as_bytes().to_vec()));
        builder.body(reader).map_err(io::Error::other)
    }
}
impl Api for Replies<'_> {
    fn get(&self, u: &Url, h: &HeaderMap, _: Option<HeaderValue>) -> io::Result<Response> {
        self.reply(u, h, None)
    }
    fn post(
        &self,
        u: &Url,
        h: &HeaderMap,
        data: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.reply(u, h, Some(&data))
    }
}
fn replay(raw: &str, steps: &[(&str, u16, &str)], options: &Options) -> Result<Output, Error> {
    let api = Replies(Mutex::new(steps.iter()));
    run(
        &Url::parse(raw).map_err(|_| Error::InvalidUrl)?,
        options,
        &CancelToken::default(),
        &api,
    )
}
fn one(raw: &str, html: &str) -> Result<Output, Error> {
    let url = canonical(&absolute(raw)?).ok_or(Error::InvalidUrl)?;
    replay(
        raw,
        &[(&url[url::Position::BeforePath..], 200, html)],
        &Options::default(),
    )
}
#[test]
fn routes_and_boundaries() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 70);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 70);
    for host in ALL_DOMAINS {
        let path = match group(host) {
            Some("couchtuner.show") => "/2020/09/show",
            Some("cuttty.com") => "/Ab1",
            Some("asianctv.site") => "/show.html",
            Some("dl-protect.cc") => "/abc?x",
            _ => continue,
        };
        let u = absolute(&format!("https://www.{host}{path}"))?;
        assert_eq!(site_host(&u), group(host));
        assert!(link_id(&u).is_some());
    }
    for url in [
        "https://x.crackhub.site/item",
        "https://dropmeafile.com/abc",
        "https://douyin.com/a",
        "https://app.degoo.com.evil.test/share/abc",
        "https://dramacool.so/drama-detail/x",
        "https://user@cuty.io/AbC",
        "https://www.czechav.com/members/gallery/a/",
        "https://cuty.io:8443/abc",
    ] {
        assert!(!is_container(&Url::parse(url)?));
    }
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        crawl(
            &absolute("https://cuty.io/Abc")?,
            &Options::default(),
            &token
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn articles() -> Test {
    for (url, html, expected) in [
        (
            "http://corenews.me/show/",
            r#"<div class="contenttext"><a href="http://bit.ly/uploadedpr"><a href="https://a.test/x"><p><strong>Tracklist:</strong>"#,
            "https://a.test/x",
        ),
        (
            "https://couchtuner.click/2026/01/show",
            r#"<iframe src="/other"></iframe>Watch it here: <a href="/chosen">"#,
            "https://couchtuner.click/chosen",
        ),
        (
            "https://crackhub.site/show",
            r#"<h2 class="a">Downloads</h2><a href="https://a.test/x">X</a><footer class="entry-meta">"#,
            "https://a.test/x",
        ),
        (
            "https://cracked.com/video_12_show.html",
            r#"<iframe id=youtubePlayer src="//youtube.com/embed/abc">"#,
            "http://www.youtube.com/embed/abc",
        ),
        (
            "https://cybersansar.com.np/ev_thumbnail_view.php?gal_id=1",
            r#"<td class="title-event">Event</td><a class="photolink"><img src="graphics/thumb/x.jpg">"#,
            "https://cybersansar.com/graphics/x.jpg",
        ),
        (
            "https://dancehallarena.com/song/",
            r#"<iframe src="//www.youtube.com/watch"><iframe src="//a.test/file">"#,
            "https://a.test/file",
        ),
        (
            "https://dramacool.link/show.html",
            "<title>Watch Show | Drama</title>/streaming.php?id=12345678",
            "https://vidbasic.top/embed/12345678",
        ),
        (
            "https://downmagaz.net/books/123-title.html",
            r#"href="x" data-field="abc" data-down="3" &down='+(down*4)"#,
            "https://downmagaz.net/out.php?f=abc&down=12",
        ),
    ] {
        let out = one(url, html)?;
        assert_eq!(out.items.len(), 1, "{url}");
        assert_eq!(out.items[0].url.as_str(), expected);
    }
    Ok(())
}
#[test]
fn metadata() -> Test {
    let out = one(
        "https://deluxemusic.tv/show",
        r#"dataId: "aa-bb" dataId: "aa-bb""#,
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(
        out.items[0].referer,
        Some(absolute("https://deluxemusic.tv/show")?)
    );
    let out = one(
        "https://datpiff.com/My-Album-mixtape.123.html",
        r#"<li class="artist">A</li><ul class="tracklist"><li title="Track"><b class="tracknumber">1.</b>openTrackDownload('12') content="Album" itemprop="inAlbum" content="PT1M2S" itemprop="duration"</li></ul>"#,
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("A - Album - Track.mp3"));
    assert_eq!(out.items[1].size, Some(62 * 20480));
    let out = one(
        "http://doci.pl/user/a",
        r#"<title>Docs - Doci.pl</title><p class="text-ellipsis elipsis-file"><a href="/user/b">Book</a>Rozmiar: 2 KB"#,
    )?;
    assert_eq!(out.package.as_deref(), Some("Docs"));
    assert_eq!(out.items[0].name.as_deref(), Some("Book.pdf"));
    let out = one(
        "https://doci.pl/user/b",
        r#"<div class="content"><section><h1>Book</h1><a id="file-download" data-file-id=12>"#,
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("Book"));
    Ok(())
}
#[test]
fn access_and_redirects() -> Test {
    assert_eq!(
        one("https://czechav.com/members/gallery/a/", ""),
        Err(Error::AccountRequired)
    );
    assert_eq!(
        one("https://cuty.io/Abc", "cf-turnstile"),
        Err(Error::CaptchaRequired)
    );
    assert_eq!(
        one("https://devideosrc.co/movie/tt11", r#"data-sitekey="abc""#),
        Err(Error::CaptchaRequired)
    );
    assert_eq!(
        one("https://dlcrypt.net/views/a", "Link Removed or Expaired"),
        Err(Error::NotFound)
    );
    let opts = Options {
        password: Some("a&b".to_owned()),
        ..Options::default()
    };
    let out = replay(
        "https://dlcrypt.net/gets/a",
        &[
            ("/gets/a", 200, "/views/a"),
            (
                "/views/a",
                200,
                r#"<form action="/unlock" method="post"><input name="pass"></form>"#,
            ),
            (
                "/unlock",
                200,
                r#"<a href="https://files.test/1" target="_blank">"#,
            ),
        ],
        &opts,
    )?;
    assert_eq!(out.items.len(), 1);
    let out = replay(
        "https://cript.to/folder/AA",
        &[
            (
                "/folder/AA",
                200,
                r#"var folder = 'Docs'; onclick="popup('/link')""#,
            ),
            ("/link", 302, "https://files.test/a"),
        ],
        &opts,
    )?;
    assert_eq!(out.package.as_deref(), Some("Docs"));
    let out = replay(
        "https://v.iesdouyin.com/A1/",
        &[("/A1/", 302, "https://www.douyin.com/video/123")],
        &opts,
    )?;
    assert_eq!(out.items[0].url.path(), "/video/123");
    let out = replay(
        "https://cuty.io/Ab1",
        &[
            (
                "/Ab1",
                200,
                r#"<form id="submit-form" method="post" action="/go/1"></form>"#,
            ),
            ("/go/1", 302, "https://files.test/2"),
        ],
        &opts,
    )?;
    assert_eq!(out.items[0].url.path(), "/2");
    Ok(())
}
#[test]
fn folders() -> Test {
    let opts = Options {
        password: Some("a&b".to_owned()),
        ..Options::default()
    };
    let out = replay(
        "https://dropden.com/abcdefghij",
        &[
            ("/abcdefghij.json", 401, ""),
            (
                "/abcdefghij.json",
                200,
                r#"{"items":[{"url":"/file","size":3,"metadata":{"name":"a.bin"}}]}"#,
            ),
        ],
        &opts,
    )?;
    assert_eq!(out.items[0].password, opts.password);
    let out = replay(
        "https://dropmeafile.com/#abc",
        &[
            ("/js/index.js", 200, ""),
            (
                "/dropmeafile/abc",
                200,
                r#"{"files":[{"id":1,"name":"b"}]}"#,
            ),
        ],
        &opts,
    )?;
    assert_eq!(out.items[0].url.path(), "/dropmeafile/abc/1");
    let steps = [
        (
            "/shared",
            200,
            r#"{"Items":[{"Name":"folder","ID":2,"IsContainer":true}],"NextToken":"second"}"#,
        ),
        (
            "/shared",
            200,
            r#"{"Items":[{"Name":"file","ID":3,"IsContainer":false,"Size":123}]}"#,
        ),
    ];
    let out = replay("https://app.degoo.com/share/abc", &steps, &opts)?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("folder"));
    assert_eq!(out.items[1].size, Some(123));
    let limited = Options {
        max_pages: 1,
        ..opts
    };
    let out = replay("https://app.degoo.com/share/abc", &steps, &limited)?;
    assert_eq!(out.items.len(), 1);
    let out = replay(
        "https://cum.st/creators/service/1?tab=dms&ppage=2",
        &[
            (
                "/api/v1/service/user/1/profile",
                200,
                r#"{"name":"Creator"}"#,
            ),
            (
                "/api/v1/service/user/1/dms?n=50&o=50",
                200,
                r#"{"dms":[{"id":"msg"}]}"#,
            ),
            (
                "/api/v1/service/user/1/dm/msg",
                200,
                r#"{"attachments":[{"storageKey":"key","variants":[{"name":"small"},{"name":"original.jpg"}]}]}"#,
            ),
        ],
        &limited,
    )?;
    assert_eq!(out.package.as_deref(), Some("service - Creator"));
    assert_eq!(out.items[0].name.as_deref(), Some("key.jpg"));
    Ok(())
}
fn payload(json: &str) -> Result<String, std::fmt::Error> {
    let mut s = String::new();
    for b in json.bytes() {
        write!(s, "{b:02x}")?;
    }
    Ok(s)
}
#[test]
fn local_helpers() -> Test {
    let opts = Options::default();
    let direct = payload(
        r#"{"url":"https://files.test/a","size":32,"name":"A","referer":"https://site.test/"}"#,
    )?;
    let out = replay(
        &format!("http://dummydirect.jdownloader.org/{direct}"),
        &[],
        &opts,
    )?;
    assert_eq!(out.items[0].size, Some(32));
    let cnl = payload(
        r#"{"crypted":"bO8edOBzEfN/xCBOre0rIxKj84DWCi/hbSyORczqw616sPd6trvyAz5RbRfmpcyR","k":"00112233445566778899aabbccddeeff","package":"Pack","source":"https%3A%2F%2Fsite.test%2F"}"#,
    )?;
    let out = replay(
        &format!("https://dummycnl.jdownloader.org/#{cnl}"),
        &[],
        &opts,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].url.as_str(), "https://files.test/b");
    assert_eq!(out.items[0].referer, Some(absolute("https://site.test/")?));
    let out = replay("jdlist://aHR0cHM6Ly9maWxlcy50ZXN0L2E=", &[], &opts)?;
    assert_eq!(out.items[0].url.path(), "/a");
    Ok(())
}

#[test]
fn protect_requires_unlock_and_scopes_password() -> Test {
    let url = "https://dl-protect.net/abc?x";
    let link = r#"<a class="btn-proceed" href="https://a.test/file">"#;
    assert_eq!(one(url, link), Err(Error::Protocol));
    let form = r#"<form action="/open" method="post"><input name="subform" value="unlock"></form>"#;
    let output = replay(
        url,
        &[("/abc?x", 200, form), ("/open", 200, link)],
        &Options::default(),
    )?;
    assert_eq!(output.items[0].url.as_str(), "https://a.test/file");
    let bad =
        r#"<form action="https://evil.test/unlock" method="post"><input name="password"></form>"#;
    let options = Options {
        password: Some("abc".to_owned()),
        ..Options::default()
    };
    assert_eq!(
        replay(url, &[("/abc?x", 200, bad)], &options),
        Err(Error::Restricted)
    );
    Ok(())
}
