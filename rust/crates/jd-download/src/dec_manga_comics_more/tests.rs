use super::*;
use crate::probe::{Body, Response};
use http::{HeaderMap, HeaderValue, header};
use std::{collections::VecDeque, io, sync::Mutex};
struct Replay<'a>(Mutex<VecDeque<(&'a str, &'a str)>>);
impl Replay<'_> {
    fn step(&self, url: &Url) -> io::Result<String> {
        let (path, data) = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("extra request"))?;
        assert!(url.as_str().contains(path), "{url} missing {path}");
        Ok(data.to_owned())
    }
}
fn response(data: String, token: Option<String>) -> io::Result<Response> {
    let mut r = http::Response::builder().header(header::CONTENT_TYPE, "text/html");
    if let Some(t) = token {
        r = r.header("x-token", t);
    }
    if data == "gone" {
        r = r.status(404);
    }
    r.body(Box::new(io::Cursor::new(data.into_bytes())) as Body)
        .map_err(io::Error::other)
}
impl Api for Replay<'_> {
    fn get(&self, url: &Url, _: &HeaderMap, cookie: Option<HeaderValue>) -> io::Result<Response> {
        if url.host_str() == Some("fanfox.net") {
            assert_eq!(cookie, Some(HeaderValue::from_static("isAdult=1")));
        }
        response(self.step(url)?, None)
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        assert_eq!(headers["x-csrf-token"], "fixture");
        let obj = api::json(&body).map_err(io::Error::other)?;
        let plain = hanime::token(api::field(&obj["token"]).map_err(io::Error::other)?)
            .map_err(io::Error::other)?;
        assert_eq!(plain["slug"], "demo");
        let data = self.step(url)?;
        let token = hanime::encode(&api::json(&data).map_err(io::Error::other)?)
            .map_err(io::Error::other)?;
        if plain["directive"] == "get_download_links" {
            assert_eq!(plain["hentai_video_id"], 42);
            response(serde_json::json!({"token":token}).to_string(), None)
        } else {
            assert_eq!(plain["directive"], "htv_player_handshake");
            response("{}".to_owned(), Some(token))
        }
    }
}
fn replay(
    input: &str,
    steps: &[(&str, &str)],
    pages: usize,
    items: usize,
) -> Result<Output, Error> {
    let api = Replay(Mutex::new(steps.iter().copied().collect()));
    let url = Url::parse(&format!("https://{input}")).map_err(|_| Error::InvalidUrl)?;
    let output = run(
        &api,
        &url,
        &Options {
            max_pages: pages,
            max_items: items,
            ..Options::default()
        },
        &CancelToken::default(),
    );
    assert!(
        api.0.into_inner().map_err(|_| Error::Io)?.is_empty(),
        "{input}"
    );
    output
}
#[test]
fn routes_and_limits() -> Result<(), Error> {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 39);
    for domain in ALL_DOMAINS {
        let url = Url::parse(&format!("https://{domain}/")).map_err(|_| Error::InvalidUrl)?;
        assert_eq!(site_host(&url), Some(*domain));
    }
    for raw in [
        "https://readmng.com/uploads/123",
        "https://evil.manga-tx.com/manga/demo",
        "https://fanfox.net/manga/x/c2/1.html",
        "https://hentai.animestigma.com/feed/",
        "https://user@hentaidude.com/",
        "https://zipcomic.com:44/a-issue-1",
        "https://ilikecomix.com.evil.test/a/b",
    ] {
        assert!(
            !is_container(&Url::parse(raw).map_err(|_| Error::InvalidUrl)?),
            "{raw}"
        );
    }
    let url = Url::parse("http://www.mangafox.la/manga/a/c2#x").map_err(|_| Error::InvalidUrl)?;
    assert_eq!(
        link_id(&url).as_deref(),
        Some("https://fanfox.net/manga/a/c2")
    );
    assert_eq!(replay("hentaidude.com/", &[], 0, 1)?, Output::default());
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        run(
            &Replay(Mutex::default()),
            &url,
            &Options::default(),
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
type Case<'a> = (&'a str, &'a str, &'a str, &'a str, Option<&'a str>);
const CASES: &[Case<'_>] = &[
    (
        "manga-tx.com/manga/my-book/chapter-2.5/",
        "chapter-2.5",
        r#"<img id="image-1" data-src="https://cdn.test/1.jpeg" class="wp-manga-chapter-img">"#,
        "/1.jpeg",
        Some("my book_2.5_1.jpg"),
    ),
    (
        "mangafox.com/manga/book/v2/c1",
        "c1/1.html",
        r#"<meta name="og:title" content="Book Page 1">var imagecount = 101;"#,
        "/manga/book/v2/c1/1.html",
        Some("Book – page 001.jpg"),
    ),
    (
        "mangakoi.com/manga/book/c1.5",
        "mangahome.com",
        r#"<img class="image" src="/skip"><img class="image" src="/b.jpg">"#,
        "/b.jpg",
        Some("book_0001.5_001.jpg"),
    ),
    (
        "mangatown.com/manga/book/c2/",
        "c2/",
        r#"<img src="//cdn.test/store/manga/book/01.png"><option value="1">2</option>"#,
        "/manga/book/c2/1.html",
        Some("book_0002_001.png"),
    ),
    (
        "mangahost4.com/manga/book/one-shot",
        "one-shot",
        r#"var pages = [{"url":"https://img.test/images/1.jpg.webp"}];"#,
        "/mangas_files/1.jpg",
        None,
    ),
    (
        "unionleitor.top/leitor/book/1",
        "leitor",
        r#"<img data-lazy="https://img.test/i.jpg">"#,
        "/i.jpg",
        None,
    ),
    (
        "newcomic.info/test.html",
        "test",
        r#"<div class="newcomic-m-buttons"><a href="//cdn.test/b.zip"><div class="newcomic-section newcomic-related">"#,
        "/b.zip",
        None,
    ),
    (
        "readallcomics.com/book/",
        "book",
        r#"<img src="https://cdn.test/logo.png"><img src="https://cdn.test/01.jpg">"#,
        "/01.jpg",
        Some("readallcomics.com_1.jpg"),
    ),
    (
        "readcomicsonline.ru/comic/book/2",
        "book",
        r#"<div id="all"><img data-src='/p.jpg'></div>"#,
        "/p.jpg",
        Some("book_2_1.jpg"),
    ),
    (
        "readmng.com/book/3.5",
        "/3.5/all-pages",
        r#"ts_reader.run({"sources":[{"images":["https://cdn.test/1.png"]}]});"#,
        "/1.png",
        Some("book_3.5_1.png"),
    ),
    (
        "zipcomic.com/book-issue-1",
        "issue",
        r#"<img class=img-responsive src="https://cdn.test/01.jpg" alt="Test Issue #1">"#,
        "/01.jpg",
        Some("book issue 1_1.jpg"),
    ),
    (
        "ilikecomix.com/manga/c/book/one/",
        "book",
        r#"<img id="image-1" data-src="/1.png">"#,
        "/1.png",
        None,
    ),
    (
        "hentai.animestigma.com/demo/",
        "demo",
        r#"<a rel="bookmark" title="Sample"><iframe src="https://cdn.test/a.mp4" frameborder="0" scrolling="no">"#,
        "/a.mp4",
        Some("Sample.mp4"),
    ),
];
#[test]
fn single_pages() -> Result<(), Error> {
    for &(input, req, html, path, name) in CASES {
        let out = replay(input, &[(req, html)], 1, 1)?;
        assert_eq!(out.items.len(), 1, "{input}");
        let item = &out.items[0];
        assert_eq!(item.url.path(), path, "{input}");
        assert_eq!(item.name.as_deref(), name, "{input}");
        assert_eq!(item.subdir, out.package);
        assert!(item.referer.is_some());
    }
    Ok(())
}
#[test]
fn api_fixtures() -> Result<(), Error> {
    let genshin = replay(
        "genshin.hoyoverse.com/en/manga/detail/5",
        &[(
            "iInfoId=5",
            r#"{"retcode":0,"data":{"sTitle":"Book","sChanId":[42],"sExt":"{\"42_0\":[{\"url\":\"https://img.test/a.png\",\"name\":\"cover.png\"}]}"}}"#,
        )],
        1,
        5,
    )?;
    assert_eq!(genshin.items[0].name.as_deref(), Some("cover.png"));
    let walker = replay(
        "comic-walker.com/viewer/test",
        &[
            (
                "/viewer/",
                r#"<title>Book - 無料コミック ComicWalker</title><div data-api-endpoint-url='{"nc":"https://api.comic-walker.com"}'>"episode_id":"11""#,
            ),
            (
                "/episodes/11/frames",
                r#"{"source_url":"https:\/\/img.test\/01.webp"}"#,
            ),
        ],
        2,
        3,
    )?;
    assert_eq!(walker.items[0].name.as_deref(), Some("Book_1.webp"));
    let reader = replay(
        "mangareader.to/read/book-1/en/chapter-2",
        &[
            (
                "/read/",
                r#"<meta property="og:title" content="Book"><div data-reading-id="23">"#,
            ),
            (
                "/ajax/image/list/chap/23?mode=vertical&quality=high&hozPageSize=1",
                r#"{"status":true,"html":"<div data-url=\"https://img.test/a.jpg\">"}"#,
            ),
        ],
        2,
        5,
    )?;
    assert_eq!(reader.items[0].name.as_deref(), Some("Book_1.jpg"));
    Ok(())
}
#[test]
fn kakalot_pagination_and_referer() -> Result<(), Error> {
    let page = r#"{"success":true,"data":{"chapters":[{"chapter_slug":"chapter-1"},{"chapter_slug":"chapter-1"}],"pagination":{"has_more":true}}}"#;
    let out = replay(
        "mangakakalot.com/manga/book",
        &[
            ("mangakakalot.gg", ""),
            ("offset=0", page),
            ("offset=2", page),
        ],
        4,
        5,
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.partial, None);
    let out = replay(
        "mangakakalot.gg/manga/book/chapter-1-5",
        &[(
            "chapter-1-5",
            "<img src='https://img.test/a.jpg' loading='lazy'>",
        )],
        1,
        2,
    )?;
    assert_eq!(out.package.as_deref(), Some("book Chapter 1.5"));
    assert_eq!(
        out.items[0].referer.as_ref().map(Url::as_str),
        Some("https://mangakakalot.gg/")
    );
    Ok(())
}
#[test]
fn pagination_and_partial() -> Result<(), Error> {
    let html = r#"<a href="https://wiemanga.com/manga/b.html">Book</a><a href="https://wiemanga.com/chapter/b/7">Kapitel 3</a><option value="/chapter/b/7-1.html"><option value="/chapter/b/7-2.html"><img id='comicpic' src='https://img.test/one.jpg'>"#;
    let out = replay(
        "wiemanga.com/chapter/b/7",
        &[("b/7", html), ("7-2.html", "gone")],
        2,
        3,
    )?;
    assert_eq!(
        out.items[0].name.as_deref(),
        Some("Book-Kapitel_3-Seite_1.jpg")
    );
    assert_eq!(out.partial, Some(Error::NotFound));
    let listing = r#"<a title="Episode" href="https://hentaidude.com/test-1/"><a href="/page/2/" class="styled-button">Next</a>"#;
    let out = replay(
        "hentaidude.com/?tid=2",
        &[("tid=2", listing), ("/page/2/", listing)],
        2,
        4,
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].name.as_deref(), Some("Episode.mp4"));
    assert_eq!(
        replay("hentaidude.com/", &[("/", listing)], 1, 3)?.partial,
        None
    );
    Ok(())
}
#[test]
fn hanime_stream_fallback() -> Result<(), Error> {
    let out = replay(
        "hanime.tv/videos/hentai/demo",
        &[
            (
                "/demo",
                r#"<div data-video-id="42" data-video-slug="demo">"#,
            ),
            ("csrf-token", r#"{"csrf_token":"fixture"}"#),
            ("handshake", r#"{"download_links":[]}"#),
            (
                "handshake",
                r#"{"sources":[{"label":"360p","height":360,"src":"/360.m3u8"},{"label":"720p","height":720,"src":"/720.m3u8"}]}"#,
            ),
        ],
        4,
        1,
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("demo_720p.mp4"));
    assert_eq!(out.items[0].url.as_str(), "https://hanime.tv/720.m3u8");
    Ok(())
}
#[test]
fn failures() {
    for (html, error) in [
        ("gone", Error::NotFound),
        ("captcha required", Error::CaptchaRequired),
        ("account required", Error::AccountRequired),
        ("", Error::Empty),
    ] {
        assert_eq!(
            replay("manga-tx.com/manga/book", &[("book", html)], 1, 1),
            Err(error)
        );
    }
}

#[test]
fn java_envelope() -> Result<(), Error> {
    assert_eq!(
        hanime::token(
            "ew0KICJ2IiAgICA6IDEsDQogImFsZyIgIDogIkFFUy0yNTYtR0NNIiwNCiAiaXYiICAgOiAiLVktSVV2cXhHd2RmckpPUCIsDQogInRhZyIgIDogIjQ4Mm15dmxWN1FnRFlhck1nR1hpQmciLA0KICJkYXRhIiA6ICJaeVhVNXhtaW5TY3dyREJvdVMtOSINCn0"
        )?["slug"],
        "demo"
    );
    Ok(())
}
#[test]
fn series_and_gallery_branches() -> Result<(), Error> {
    for (input, html, expected) in [
        (
            "manga-tx.com/manga/book/",
            r#"<li class="wp-manga-chapter"><a href="/manga/book/chapter-1/">"#,
            "/manga/book/chapter-1/",
        ),
        (
            "fanfox.net/manga/book/",
            r#"<a href="/manga/book/v1/c1/1.html">"#,
            "/manga/book/v1/c1/1.html",
        ),
        (
            "mangareader.to/book-2",
            r#"<a href="/read/other-12/en/chapter-3"><a href="/read/book-2/en/chapter-2">"#,
            "/read/book-2/en/chapter-2",
        ),
        (
            "unionmangas.net/manga/book",
            r#"<a href="https://unionleitor.top/leitor/book/1">"#,
            "/leitor/book/1",
        ),
        (
            "comic-walker.com/contents/detail/demo",
            r#"<a href="/viewer/1">"#,
            "/viewer/1",
        ),
        (
            "readallcomics.com/category/book/",
            r#"<ul class="list-story"><li><a href="/book-2/"></a></li></ul>"#,
            "/book-2/",
        ),
        (
            "readcomicsonline.ru/comic/book",
            r#"<div class="chapter-title-rtl"><a href="/comic/book/3">"#,
            "/comic/book/3",
        ),
        ("readmng.com/book", r#"<a href="/book/1.2">"#, "/book/1.2"),
        (
            "ilikecomix.com/manga/c/book/",
            r#"<a href="/manga/c/other/1"><a href="/manga/c/book/one/">"#,
            "/manga/c/book/one/",
        ),
        (
            "ilikecomix.com/allporn/comics/book/test/",
            r#"<img id="image-1" src="/1.png">"#,
            "/1.png",
        ),
        (
            "ilikecomix.com/book/test/",
            r#"<a data-pswp-src="https://cdn.test/a.jpg">"#,
            "/a.jpg",
        ),
        (
            "mangahost.net/manga/test/1",
            r#"var images = ["https://img.mangahost.net/images/01.jpg.webp"]"#,
            "/mangas_files/01.jpg",
        ),
    ] {
        let out = replay(input, &[(input, html)], 2, 4)?;
        assert_eq!(out.items.len(), 1, "{input}");
        assert_eq!(out.items[0].url.path(), expected, "{input}");
    }
    Ok(())
}
#[test]
fn bookmark_and_embedded_player() -> Result<(), Error> {
    let out = replay(
        "hentai.animestigma.com/hentai-list-a-z/",
        &[
            ("list-a-z", r#"<a href="/book/">Book</a>"#),
            ("/book/", r#"<a href="/item/" rel="bookmark" title="Test">"#),
            (
                "/item/",
                r#"<a rel="bookmark" title="Test"><iframe src="/player/" frameborder="0" scrolling="no">"#,
            ),
            (
                "/player/",
                r#"<source src="https://cdn.test/video.mp4" type="video/mp4">"#,
            ),
        ],
        4,
        1,
    )?;
    assert_eq!(out.items[0].url.path(), "/video.mp4");
    assert_eq!(out.items[0].referer.as_ref().map(Url::path), Some("/item/"));
    Ok(())
}
