use super::*;
use crate::probe::{Body, Response};
use http::{HeaderMap, HeaderValue, header};
use std::{collections::VecDeque, io, sync::Mutex};

struct Mock<'a>(Mutex<VecDeque<(&'a str, &'a str)>>);
impl Api for Mock<'_> {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let (path, data) = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))?;
        assert!(url.as_str().contains(path), "{url} should contain {path}");
        if url.host_str() == Some("www.pixiv.net") {
            assert_eq!(
                headers.get(header::REFERER),
                Some(&HeaderValue::from_static("https://www.pixiv.net/"))
            );
        }
        if url.host_str() == Some("e-hentai.org") {
            assert_eq!(cookie, Some(HeaderValue::from_static("nw=session")));
        }
        http::Response::builder()
            .header(header::CONTENT_TYPE, "text/html")
            .body(Box::new(io::Cursor::new(data.as_bytes().to_vec())) as Body)
            .map_err(io::Error::other)
    }
    fn post(
        &self,
        _: &Url,
        _: &HeaderMap,
        _: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        Err(io::Error::other("unexpected POST"))
    }
}
fn replay(input: &str, steps: &[(&str, &str)], limit: usize) -> Result<Output, Error> {
    let api = Mock(Mutex::new(steps.iter().copied().collect()));
    let output = run(
        &api,
        &address(&format!("https://{input}"))?,
        &Options {
            max_items: limit,
            ..Options::default()
        },
        &CancelToken::default(),
    )?;
    assert_eq!(output.partial, None, "{input}");
    assert!(api.0.into_inner().map_err(|_| Error::Io)?.is_empty());
    Ok(output)
}

#[test]
fn routing_and_cancellation() -> Result<(), Error> {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 33);
    for raw in [
        "pixiv.net.evil.test/artworks/1",
        "bad.pixiv.net/artworks/2",
        "user@pixiv.net/artworks/1",
        "nhentai.net/g/1/2/",
        "mangadex.org:42/chapter/abc",
        "hentai2read.com/hentai-list/",
    ] {
        assert!(!is_container(
            &Url::parse(&format!("https://{raw}")).map_err(|_| Error::InvalidUrl)?
        ));
    }
    let root = address("http://www.pixiv.net/en/artworks/42#comment")?;
    assert_eq!(
        link_id(&root).as_deref(),
        Some("https://www.pixiv.net/en/artworks/42")
    );
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        run(&Mock(Mutex::default()), &root, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn galleries() -> Result<(), Error> {
    for (url, body, expected) in [
        (
            "hitomila.to/g/1",
            r#"<img data-src="https://i.test/galleries/1/1t.jpg">"#,
            "/1.jpg",
        ),
        (
            "danbooru.donmai.us/posts?tags=a",
            r#"<article id="post_52">"#,
            "/posts/52",
        ),
        (
            "gelbooru.com/index.php?page=post&s=list&tags=a",
            r#"<a id="p13">"#,
            "s=view&id=13",
        ),
        (
            "cats.booru.org/index.php?page=post&s=list&tags=a",
            r#"<a id="p17">"#,
            "s=view&id=17",
        ),
        (
            "xbooru.com/index.php?page=post&s=list&tags=a",
            r#"<a id="s33">"#,
            "s=view&id=33",
        ),
        (
            "rule34.xxx/index.php?page=post&s=view&id=1",
            r#"<img src="https://cdn.test/a.jpg" id="image">"#,
            "/a.jpg",
        ),
        (
            "rule34.paheal.net/post/list/a/1",
            r#"<br><a href="https://x.paheal.net/_images/aa/b.png">"#,
            "/b.png",
        ),
        (
            "www.hentai-foundry.com/pictures/user/abc",
            r#"<div class="thumb_square"><a href="/pictures/user/abc/12"></a></div>"#,
            "/abc/12",
        ),
        (
            "hentai2read.com/test-chapter/1",
            r#"var rff_imageList = ["/one.jpg"];"#,
            "/hentai/one.jpg",
        ),
        (
            "hentairead.com/hentai/test/",
            r#"chapter_preloaded_images = [{"src":"https://cdn.test/t.jpg"}]"#,
            "/t.jpg",
        ),
        (
            "webtoons.com/en/a/b/c/viewer?title_no=1&episode_no=3",
            r#"<img class="_images" data-url="https://cdn.test/b.jpg">"#,
            "/b.jpg",
        ),
        (
            "open3dlab.com/project/ab/",
            r#"<a href="/project/mirror/download/abc/">"#,
            "/abc/",
        ),
        (
            "getcomics.org/test/book",
            r#"<section class="post-contents"><a href="https://host.test/book.zip"></a></section>"#,
            "/book.zip",
        ),
        (
            "azcomix.me/book/issue-1",
            r#"<img src="https://img.test/page.jpg" alt="Page 1">"#,
            "/page.jpg",
        ),
        ("nhentai.xxx/g/7/", r#"<a href="/g/7/1/">"#, "/g/7/1/"),
    ] {
        let out = replay(url, &[("", body)], 3)?;
        let item = out.items.first().ok_or(Error::Empty)?;
        assert!(item.url.as_str().ends_with(expected), "{url}");
        assert_eq!(item.referer, Some(address(&format!("https://{url}"))?));
    }
    Ok(())
}

#[test]
fn bounded_pages() -> Result<(), Error> {
    let out = replay(
        "e-hentai.org/g/1/a/",
        &[
            (
                "/g/1/a/",
                r#"<h1 id="gn">Book &amp; Ink</h1><a href="/s/b/1-1"></a><a href="?p=1">"#,
            ),
            (
                "?p=1",
                r#"<a href="/s/b/1-1"><a href="/s/c/1-2"><a href="/s/d/1-3"><a href="?p=2">"#,
            ),
        ],
        2,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].subdir.as_deref(), Some("Book & Ink"));
    assert_eq!(out.items[1].url.path(), "/s/c/1-2");
    Ok(())
}
#[test]
fn json_endpoints() -> Result<(), Error> {
    let out = replay(
        "mangadex.cc/chapter/abc",
        &[
            (
                "api.mangadex.org/chapter/abc?",
                r#"{"data":{"attributes":{"mangaTitle":"Book","chapter":"4","translatedLanguage":"en"}}}"#,
            ),
            (
                "/at-home/server/abc",
                r#"{"baseUrl":"https://cdn.test","chapter":{"hash":"abcd","data":["p.jpg","q.jpg"]}}"#,
            ),
        ],
        1,
    )?;
    assert_eq!(
        out.items[0].url.as_str(),
        "https://cdn.test/data/abcd/p.jpg"
    );
    assert_eq!(out.package.as_deref(), Some("Book-Ch_4-en"));
    let out = replay(
        "pixiv.net/artworks/42",
        &[
            (
                "/ajax/illust/42",
                r#"{"body":{"illustTitle":"Ink","pageCount":2}}"#,
            ),
            (
                "/pages?lang=en",
                r#"{"body":[{"urls":{"original":"https://i.test/1.png"}},{"urls":{"original":"https://i.test/2.png"}}]}"#,
            ),
        ],
        2,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(
        out.items[0].referer,
        Some(address("https://www.pixiv.net/")?)
    );
    let out = replay(
        "sketch.pixiv.net/@artist",
        &[(
            "/api/walls/@artist/posts/public.json",
            r#"{"data":{"items":[{"media":[{"photo":{"original":{"url":"https://i.test/a"}}}]}]}}"#,
        )],
        2,
    )?;
    assert_eq!(out.items[0].url.path(), "/a");
    let out = replay(
        "chan.sankakucomplex.com/posts?tags=a",
        &[
            (
                "sankakuapi.com/posts/keyset",
                r#"{"data":[{"id":1}],"meta":{"next":"b"}}"#,
            ),
            ("next=b", r#"{"data":[{"id":2}]}"#),
        ],
        2,
    )?;
    assert_eq!(out.items[1].url.path(), "/en/post/show/2");
    let out = replay(
        "nhentai.net/g/1/",
        &[(
            "/api/v2/galleries/1",
            r#"{"title":{"english":"Book"},"pages":[{},{}]}"#,
        )],
        5,
    )?;
    assert_eq!(out.items[1].url.path(), "/g/1/2/");
    Ok(())
}

#[test]
fn gallery_routing_and_feeds() -> Result<(), Error> {
    let gallery = format!(
        r#"var galleryinfo = {{"title":"Test","files":[{{"hash":"{}abc","haswebp":1}}]}};"#,
        "0".repeat(61)
    );
    let out = replay(
        "hitomi.la/reader/42.html",
        &[
            ("/galleries/42.html", "<html></html>"),
            ("/galleries/42.js", &gallery),
            (
                "/gg.js",
                "var gg = {b:'123/',m:function(g){var o=0;switch(g){case 3243:o=1;}return o;}};",
            ),
        ],
        1,
    )?;
    assert_eq!(
        out.items[0].url.host_str(),
        Some("w2.gold-usergeneratedcontent.net")
    );
    assert!(out.items[0].url.path().starts_with("/123/3243/"));
    let out = replay(
        "mangadex.org/title/abc/book?tab=chapters",
        &[
            (
                "/manga/abc/?",
                r#"{"data":{"attributes":{"title":{"en":"Book"}}}}"#,
            ),
            (
                "/feed?limit=32",
                r#"{"data":[{"id":"def","type":"chapter"}]}"#,
            ),
        ],
        5,
    )?;
    assert_eq!(
        out.items[0].url.as_str(),
        "https://mangadex.org/chapter/def"
    );
    let out = replay(
        "pixiv.net/users/45",
        &[
            ("/users/45", "<title>Ink [pixiv]</title>"),
            (
                "/profile/all",
                r#"{"body":{"illusts":{"123":null},"manga":{"456":null}}}"#,
            ),
        ],
        5,
    )?;
    assert_eq!(out.items.len(), 2);
    let out = replay(
        "pixiv.net/artworks/55",
        &[
            ("/illust/55", r#"{"body":{"illustType":2}}"#),
            (
                "/ugoira_meta",
                r#"{"body":{"originalSrc":"https://i.test/video.zip"}}"#,
            ),
        ],
        2,
    )?;
    assert_eq!(out.items[0].url.path(), "/video.zip");
    Ok(())
}

#[test]
fn pagination_limit_stops_before_next_request() -> Result<(), Error> {
    let api = Mock(Mutex::new(VecDeque::from([(
        "/index.php",
        r#"<a id="p13"></a><a href="?pid=42">Next</a>"#,
    )])));
    let url = address("https://gelbooru.com/index.php?page=post&s=list&tags=a")?;
    let out = run(
        &api,
        &url,
        &Options {
            max_pages: 1,
            ..Options::default()
        },
        &CancelToken::default(),
    )?;
    assert_eq!(out.partial, None);
    assert_eq!(out.package.as_deref(), Some("a"));
    assert_eq!(
        out.items[0].url.as_str(),
        "https://gelbooru.com/index.php?page=post&s=view&id=13"
    );
    Ok(())
}
