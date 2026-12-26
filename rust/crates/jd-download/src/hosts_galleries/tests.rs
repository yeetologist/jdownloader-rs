use super::*;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::Mutex,
};

type Case = (&'static str, &'static [&'static str], &'static str);

const CASES: &[Case] = &[
    (
        "imgur.com/download/Ab123",
        &[
            r#"<script>window.postDataJSON="{\"media\":[{\"url\":\"https://i.imgur.com/Ab123.jpg\",\"size\":4}]}"</script>"#,
        ],
        "i.imgur.com/Ab123.jpg",
    ),
    (
        "www.flickr.com/photos/user/42/in/album-1",
        &[
            r#""main":{"photo-models":[{"sizes":{"s":{"width":20,"url":"//live.staticflickr.com/s.jpg"},"o":{"width":200,"url":"//live.staticflickr.com/o.jpg"}}}]}, auth: auth,"#,
        ],
        "live.staticflickr.com/o.jpg",
    ),
    (
        "artist.deviantart.com/art/Test-42",
        &[r#"<a data-hook="download_button" href="https://a.wixmp.com/image.png">"#],
        "a.wixmp.com/image.png",
    ),
    (
        "www.pixiv.net/en/artworks/42",
        &[r#"{"body":{"title":"Test","urls":{"original":"https://i.pximg.net/original.png"}}}"#],
        "i.pximg.net/original.png",
    ),
    (
        "beta.sankakucomplex.com/en/post/show/42",
        &[r#"[{"id":"42","file_size":4,"file_url":"https://s.sankakucomplex.com/full.jpg"}]"#],
        "s.sankakucomplex.com/full.jpg",
    ),
    (
        "www.imagefap.com/video.php?vid=42",
        &[
            r#"flashvars.config = escape("https://www.imagefap.com/config")"#,
            "<videoLink>https://cdn.imagefap.com/item-360p.mp4</videoLink><videoLink>https://cdn.imagefap.com/item-720p.mp4</videoLink>",
        ],
        "cdn.imagefap.com/item-720p.mp4",
    ),
    (
        "comics.8muses.com/comics/picture/Book/42",
        &[r#"<input id="imageName" value="42.jpg">"#],
        "comics.8muses.com/image/fl/42.jpg",
    ),
    (
        "pichost.biz/viewer.php?id=photo.jpg",
        &["<img src='/img/photo.jpg'>"],
        "pichost.biz/img/photo.jpg",
    ),
    (
        "crazyshit.com/shitshow/42-demo",
        &["<div data-meme-gallery='https://cdn.crazyshit.com/demo.png'>"],
        "cdn.crazyshit.com/demo.png",
    ),
    (
        "livemixtapes.com/download/mp3/42/demo.html",
        &[
            "/images/share/42",
            r#"{"download_url":"https://cdn.livemixtapes.com/song.mp3"}"#,
        ],
        "cdn.livemixtapes.com/song.mp3",
    ),
    (
        "gotporn.com/video/42",
        &[
            "<div class='video-player-wrap'><source src='https://cdn.gotporn.com/file.mp4' type='video/mp4'>",
        ],
        "cdn.gotporn.com/file.mp4",
    ),
    (
        "sxyprn.net/post/abcdef0123456.html",
        &[
            r#"<div data-vnfo='{"abcdef0123456":"cdn/a/b/c/d/100/x12/y34"}'><script src="/js/main.js"></script>"#,
            r#"tmp[1] += "9" + "/""#,
        ],
        "sxyprn.com/cdn/a9/My1zeHlwcm4uY29tLTc./b/c/d/90/x12/y34",
    ),
    (
        "rec-tube.com/watch/42/",
        &["<title>Test</title>", r#"var id = "123""#],
        "rec-tube.com/file/123/",
    ),
    (
        "dirtyship.com/test-42/",
        &["<video src='https://cdn.dirtyship.com/demo.mp4'>"],
        "cdn.dirtyship.com/demo.mp4",
    ),
];

struct Mock(Mutex<VecDeque<Response>>);
fn response(status: u16, mime: &str, b: &str) -> Response {
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .body(Box::new(io::Cursor::new(b.as_bytes().to_vec())) as crate::probe::Body)
        .unwrap()
}
impl Mock {
    fn pages(pages: &[&str]) -> Self {
        Self(Mutex::new(
            pages
                .iter()
                .map(|s| response(200, "text/html", s))
                .collect(),
        ))
    }
    fn next(&self) -> io::Result<Response> {
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))
    }
    fn one(r: Response) -> Self {
        Self(Mutex::new(VecDeque::from([r])))
    }
}
impl Api for Mock {
    fn get(&self, url: &Url, _: &HeaderMap, _: Option<HeaderValue>) -> io::Result<Response> {
        assert_eq!(url.scheme(), "https");
        match url.host_str() {
            Some("imgur.com") => assert_eq!(url.path(), "/Ab123"),
            Some("sankakuapi.com") => {
                assert_eq!(url.query(), Some("lang=en&page=1&limit=1&tags=id_range:42"));
            }
            Some("crazyshit.com") => assert_eq!(url.path(), "/memes/42-demo"),
            _ => {}
        }
        self.next()
    }
    fn post(
        &self,
        url: &Url,
        _: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        assert_eq!(
            url.as_str(),
            "https://api.livemixtapes.com/v3/mixtapes/42/download"
        );
        assert_eq!(body, "");
        self.next()
    }
}
fn https(raw: &str) -> Url {
    Url::parse(&format!("https://{raw}")).unwrap()
}

#[test]
fn domains_and_ids() {
    let domains = ALL_DOMAINS.iter().copied().collect::<HashSet<_>>();
    assert_eq!(domains.len(), 15);
    for d in domains {
        assert_eq!(d, d.to_ascii_lowercase());
        assert!(!crate::providers::MEDIA_SITES.contains(&d));
        assert!(!crate::templates::ALL_DOMAINS.contains(&d));
    }
    for &(input, _, _) in CASES {
        let url = https(input);
        assert!(is_file(&url), "{input}");
        let canonical = canonical(&Url::parse(&format!("http://{input}#x")).unwrap()).unwrap();
        assert_eq!(canonical.scheme(), "https");
        assert!(canonical.fragment().is_none());
        assert_eq!(link_id(&url), link_id(&canonical));
        assert_eq!(site_host(&url), site_host(&canonical));
        let mut bad = url.clone();
        bad.set_host(Some(&format!("{}.invalid", url.host_str().unwrap())))
            .unwrap();
        assert!(!is_file(&bad));
        assert!(!is_file(&https(&format!("user@{input}"))));
    }
    assert_eq!(
        link_id(&https(CASES[11].0)).unwrap(),
        "sxyprn.com://abcdef0123456"
    );
    assert_eq!(link_id(&https(CASES[7].0)).unwrap(), "photo.jpg");
    assert_eq!(
        link_id(&https(CASES[9].0)).unwrap(),
        "livemixtapes.com://42download_single"
    );
}

#[test]
fn all_check_resolve_and_fetch() {
    for &(input, pages, media) in CASES {
        let url = https(input);
        let cancel = CancelToken::default();
        let info = check_with(&Mock::pages(pages), &url, &cancel);
        assert!(info.is_ok(), "{input} {info:?}");
        let file = File::resolve_with(&Mock::pages(pages), &url, &cancel).unwrap();
        assert_eq!(file.info, info.unwrap());
        assert_eq!(file.id(), link_id(&url).unwrap());
        assert_eq!(file.media, https(media));
        assert_eq!(file.max_chunks(0), 1);
        assert_ne!(file.name(), "");
        let api = Mock::one(response(200, "application/octet-stream", "data"));
        let mut bytes = Vec::new();
        file.fetch(&api, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"data");
    }
}

#[test]
fn errors_and_redirects() {
    for &(input, pages, _) in CASES {
        let url = https(input);
        let cancel = CancelToken::default();
        for (status, expected) in [
            (404, Error::Missing),
            (403, Error::Private),
            (429, Error::Unavailable(300)),
        ] {
            assert_eq!(
                check_with(&Mock::one(response(status, "text/html", "")), &url, &cancel),
                Err(expected),
                "{input}"
            );
        }
        let file = File::resolve_with(&Mock::pages(pages), &url, &cancel).unwrap();
        for mime in [
            "text/html",
            "application/json",
            "application/vnd.apple.mpegurl",
        ] {
            assert!(
                file.fetch(&Mock::one(response(200, mime, "error")), &HeaderMap::new())
                    .is_err()
            );
        }
        for target in [
            format!("https://{}.invalid/file", file.host),
            format!("http://{}/file", file.host),
            format!("https://user@{}/file", file.host),
        ] {
            let mut redirect = response(302, "text/html", "");
            redirect
                .headers_mut()
                .insert(header::LOCATION, target.parse().unwrap());
            assert_eq!(
                file.download(&Mock::one(redirect), &HeaderMap::new()).err(),
                Some(Error::Invalid)
            );
        }
        cancel.cancel();
        assert_eq!(
            file.download(&Mock::pages(&[]), &HeaderMap::new()).err(),
            Some(Error::Cancelled)
        );
    }
}

#[test]
fn restrictions() {
    for (index, body, error) in [
        (
            2,
            "This content is intended for mature audiences",
            Error::Private,
        ),
        (
            3,
            r#"{"error":true,"message":"login required"}"#,
            Error::Private,
        ),
        (4, "[]", Error::Missing),
        (
            5,
            r#"flashvars.config = escape("https://imagefap.com.invalid/x")"#,
            Error::Invalid,
        ),
        (9, "download-member-only", Error::Private),
        (
            10,
            "<source src='https://gotporn.com/x.m3u8'>",
            Error::Unsupported,
        ),
        (11, "Post Not Found", Error::Missing),
        (
            13,
            "<video src='https://dirtyship.com.invalid/f.mp4'>",
            Error::Invalid,
        ),
        (13, "cf-turnstile", Error::Captcha),
    ] {
        assert_eq!(
            check_with(
                &Mock::pages(&[body]),
                &https(CASES[index].0),
                &CancelToken::default()
            ),
            Err(error)
        );
    }
}

#[test]
fn variations_and_invalid_links() {
    for input in [
        "www.imgur.com/download/abCDe67",
        "flickr.com/photos/u/7/in/gallery-1@N01-8",
        "www.deviantart.com/stash/abc",
        "deviantart.com/name/status-update/42",
        "pixiv.net/novel/show.php?id=42",
        "www.pixiv.net/ajax/illust/42/ugoira_meta",
        "www.pixiv.net/member_illust.php?mode=manga&illust_id=42",
        "idol.sankakucomplex.com/posts/xyz",
        "imagefap.com/photo/42/",
        "8muses.com/forum/data/attachments/f-zip.42/",
        "crazyshit.com/cnt/medias/4-test",
        "crazyshit.com/cnt/pics/7",
        "livemixtapes.com/mixtape/abc",
        "club.livemixtapes.com/play/7",
        "www.gotporn.com/abc/video-42",
        "www.sxyprn.com/post/987654321abcd",
    ] {
        let url = https(input);
        assert!(is_file(&url), "{input}");
        assert_eq!(canonical(&canonical(&url).unwrap()), canonical(&url));
    }
    for input in [
        "www.imgur.com/download/123456",
        "flickr.com/photos/u/albums/123",
        "pixiv.net/novel/show.php?id=1&id=2",
        "pixiv.net/users/42",
        "imagefap.com/video.php?vid=foo",
        "8muses.com/picture/42",
        "pichost.biz/viewer.php?id=%2Fbad",
        "crazyshit.com/cnt/medias/abc",
        "gotporn.com/video/42/more",
        "sxyprn.com/post/abcd",
        "rec-tube.com:9000/watch/42/",
        "dirtyship.com/a/b/",
        "notdirtyship.com/test/",
    ] {
        assert!(!is_file(&https(input)), "{input}");
    }
}

#[test]
fn saved_pixiv_content() {
    let json = r#"{"body":{"createDate":"2024-02-10T10:10:10Z","title":"Test","userName":"User","content":"héllo"}}"#;
    for (input, name, expected) in [
        (
            "pixiv.net/novel/show.php?id=42",
            "2024-02-10_ User - Test.txt",
            "héllo",
        ),
        ("pixiv.net/ajax/illust/42/ugoira_meta", "42.json", json),
    ] {
        let api = Mock::pages(&[json]);
        let file = File::resolve_with(&api, &https(input), &CancelToken::default()).unwrap();
        assert_eq!(file.name(), name);
        assert_eq!(file.size(), Some(expected.len() as u64));
        assert!(!file.resumable());
        let mut text = String::new();
        file.fetch(&api, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, expected);
    }
}

#[test]
fn alternate_images_and_audio() {
    for (input, body, media) in [
        (
            "imgur.com/Ab123",
            "i.imgur.com/Ab123.gifv",
            "i.imgur.com/Ab123.mp4",
        ),
        (
            "deviantart.com/art/Test-42",
            r#"<script>window.__INITIAL_STATE__ = JSON.parse("{\"@@entities\":{\"deviation\":{\"42\":{\"media\":{\"baseUri\":\"https://a.wixmp.com/art\",\"prettyName\":\"a.jpg\",\"types\":[{\"t\":\"fullview\",\"c\":\"/v1,q_80/<prettyName>\"}],\"token\":[\"test\"]}}}}}");</script>"#,
            "a.wixmp.com/art/v1/a.jpg?token=test",
        ),
        (
            "chan.sankakucomplex.com/posts/0123456789abcdef0123456789abcdef",
            "Original: <a href='//s.sankakucomplex.com/test.gif'>",
            "s.sankakucomplex.com/test.gif",
        ),
        (
            "imagefap.com/photo/42/",
            "<img src='https://cdn.imagefap.com/images/full/142.jpg'><img src='https://cdn.imagefap.com/images/full/42.jpg'>",
            "cdn.imagefap.com/images/full/42.jpg",
        ),
        (
            "8muses.com/picture/book/1",
            r#"<script id="ractive-public" type="text/plain">{"picture":{"publicId":"test"}}</script>"#,
            "8muses.com/image/fl/test.jpg",
        ),
        (
            "8muses.com/forum/attachments/book-zip.123/",
            "",
            "8muses.com/forum/attachments/book-zip.123/",
        ),
        (
            "club.livemixtapes.com/play/42",
            "",
            "club.livemixtapes.com/play/42",
        ),
    ] {
        let file = File::resolve_with(
            &Mock::pages(&[body]),
            &https(input),
            &CancelToken::default(),
        )
        .unwrap();
        assert_eq!(file.media, https(media));
    }
}

#[test]
fn direct_link_check_and_document_detection() {
    let url = https("club.livemixtapes.com/play/42");
    let mut partial = response(206, "audio/mpeg", "a");
    partial.headers_mut().insert(
        header::CONTENT_RANGE,
        HeaderValue::from_static("bytes 0-0/450"),
    );
    assert_eq!(
        check_with(&Mock::one(partial), &url, &CancelToken::default())
            .unwrap()
            .size,
        Some(450)
    );
    let fake = response(
        200,
        "application/octet-stream",
        "  <!DOCTYPE html><title>Error</title>",
    );
    assert_eq!(
        check_with(&Mock::one(fake), &url, &CancelToken::default()),
        Err(Error::Invalid)
    );
}

#[test]
fn flickr_progressive_stream() {
    let api = Mock::pages(&[
        r#""main":{"photo-models":[{"mediaType":"video","secret":"sample"}]}, auth: auth, "api_key":"synthetic""#,
        r#"{"streams":{"stream":[{"type":"iphone_wifi","_content":"https://video.flickr.com/mobile.mp4"},{"type":"hls","_content":"https://video.flickr.com/playlist.m3u8"},{"type":700,"_content":"https://video.flickr.com/original.mp4"}]}}"#,
    ]);
    let file = File::resolve_with(&api, &https(CASES[1].0), &CancelToken::default()).unwrap();
    assert_eq!(file.media, https("video.flickr.com/original.mp4"));
    assert_eq!(file.max_chunks(usize::MAX), MAX_CHUNKS);
}
