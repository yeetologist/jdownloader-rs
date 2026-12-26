use super::{
    ALL_DOMAINS, Api, CancelToken, Error, File, HeaderMap, HeaderValue, Response, Url, canonical,
    check_with, header, is_file, link_id, site_host,
};
use std::{
    collections::HashSet,
    io::{self, Read},
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Case = (&'static str, &'static str, &'static str, &'static str);
const CASES: &[Case] = &[
    (
        "ibb.co/Xy",
        "<a href='https://i.ibb.co/Xy/cat.png' download='Cat.png'>Download</a>",
        "i.ibb.co/Xy/cat.png",
        "Cat.png",
    ),
    (
        "www.imagevenue.com/I23",
        "<title>ImageVenue.com - Sky</title><img id='main-image' src='https://cdn-images.imagevenue.com/sky.jpg'>",
        "cdn-images.imagevenue.com/sky.jpg",
        "Sky.jpg",
    ),
    (
        "cdna.artstation.com/p/assets/images/large/a.jpg",
        "",
        "cdna.artstation.com/p/assets/images/large/a.jpg",
        "a.jpg",
    ),
    (
        "danbooru.donmai.us/posts/42",
        "<title>Cat | Danbooru</title><a href='/posts/42?original=1'>View original</a>",
        "cdn.donmai.us/cat.png",
        "42_Cat.png",
    ),
    (
        "gelbooru.com/index.php?page=post&s=view&id=5",
        "<a href='https://img3.gelbooru.com/original.gif'>Original image</a><img id=image src='/preview.jpg'>",
        "img3.gelbooru.com/original.gif",
        "5.gif",
    ),
    (
        "rule34.us/index.php?r=posts/view&id=6",
        "<a href='https://img2.rule34.us/art.png'><li class='character-tag'>tag</li></a>",
        "img2.rule34.us/art.png",
        "6.png",
    ),
    (
        "yande.re/post/show/7",
        r#"<meta property="og:title" content="Cat | #7 | yande.re"><script>Post.register_resp({"posts":[{"jpeg_url":"https://files.yande.re/c.jpg","jpeg_file_size":4}]});</script>"#,
        "files.yande.re/c.jpg",
        "7_Cat.jpg",
    ),
    (
        "test.booru.org/index.php?page=post&s=view&id=8",
        "<title>Clouds</title><video><source src='/a.m3u8'><source src='https://img.booru.org/b.webm'></video>",
        "img.booru.org/b.webm",
        "8_Clouds.webm",
    ),
    ("vocaroo.com/Hi", "", "media1.vocaroo.com/mp3/Hi", "Hi.mp3"),
    (
        "clyp.it/aa",
        r#"{"AudioFiles":[{"Title":"Song","SecureMp3Url":"https://a.clyp.it/aa.mp3"}]}"#,
        "a.clyp.it/aa.mp3",
        "Song.mp3",
    ),
    (
        "band.bandcamp.com/track/one",
        r#"<!-- track id 20 --><script data-tralbum='{"artist":"Band","trackinfo":[{"id":11},{"id":20,"track_num":2,"title":"Band - One","file":{"mp3-128":"https://t4.bcbits.com/one.mp3"}}]}'></script>"#,
        "t4.bcbits.com/one.mp3",
        "02.Band - One.mp3",
    ),
    (
        "audiomack.com/api/music/url/song/test/two",
        r#"{"results":{"id":12,"artist":"Band","title":"Two","streaming_url":"https://music.audiomack.com/two.m4a"}}"#,
        "music.audiomack.com/two.m4a",
        "Band - Two.m4a",
    ),
    (
        "stream7.mixcloud.com/test/mix.m4a",
        "",
        "stream7.mixcloud.com/test/mix.m4a",
        "mix.m4a",
    ),
    (
        "www.newgrounds.com/audio/listen/14",
        "<meta property='og:title' content='Sound'>",
        "www.newgrounds.com/audio/download/14",
        "Sound_14.mp3",
    ),
    (
        "www.newgrounds.com/portal/view/15",
        "<title>Movie</title>",
        "video.ngfiles.com/high.mp4",
        "Movie_15.mp4",
    ),
];

struct Mock {
    case: Case,
    code: u16,
    mime: &'static str,
    redirect: Option<&'static str>,
}
impl Mock {
    fn new(case: Case) -> Self {
        Self {
            case,
            code: 200,
            mime: "application/octet-stream",
            redirect: None,
        }
    }
}

impl Api for Mock {
    fn get(&self, url: &Url, h: &HeaderMap, cookie: Option<HeaderValue>) -> io::Result<Response> {
        let (input, page, media, _) = self.case;
        let mut builder = http::Response::builder();
        let path = url
            .as_str()
            .strip_prefix("https://")
            .ok_or_else(|| io::Error::other("scheme"))?;
        let cookie = cookie.as_ref().and_then(|v| v.to_str().ok());
        let body = if path == media {
            assert!(h.contains_key(header::REFERER));
            if input.starts_with("vocaroo") {
                assert_eq!(h[header::REFERER], "https://vocaroo.com/");
            }
            if let Some(loc) = self.redirect {
                builder = builder.status(302).header(header::LOCATION, loc);
            } else if self.code == 200 && h.contains_key(header::RANGE) {
                builder = builder
                    .status(206)
                    .header(header::CONTENT_RANGE, "bytes 0-0/4");
            } else {
                builder = builder.status(self.code);
            }
            builder = builder.header(header::CONTENT_TYPE, self.mime);
            if h.contains_key(header::RANGE) {
                "d"
            } else {
                "data"
            }
        } else if path == "www.imagevenue.com/I23" && cookie.is_none() {
            builder = builder.header(header::SET_COOKIE, "ok=1; Path=/");
            "Continue to your image"
        } else if path == "danbooru.donmai.us/posts/42?original=1" {
            "<a href='https://cdn.donmai.us/cat.png'>Save as</a>"
        } else if path == "www.newgrounds.com/portal/video/15" {
            assert_eq!(h["x-requested-with"], "XMLHttpRequest");
            r#"{"title":"Movie","sources":{"4k":[{"src":"https://video.ngfiles.com/a.mpd"}],"1080p":[{"src":"https://video.ngfiles.com/high.mp4"}],"360p":[{"src":"https://video.ngfiles.com/low.mp4"}]}}"#
        } else {
            if path.starts_with("gelbooru.com") || path.starts_with("rule34.us") {
                assert_eq!(cookie, Some("fringeBenefits=yup"));
            }
            assert_eq!(
                path,
                if input == "clyp.it/aa" {
                    "api.clyp.it/aa/playlist"
                } else {
                    input
                }
            );
            page
        };
        builder
            .body(Box::new(io::Cursor::new(body.as_bytes())) as crate::probe::Body)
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

#[test]
fn check_resolve_fetch_every_host() -> Test {
    let token = CancelToken::default();
    for &case in CASES {
        let api = Mock::new(case);
        let url = Url::parse(&format!("https://{}", case.0))?;
        assert!(is_file(&url), "{url}");
        assert!(link_id(&url).is_some());
        let info = check_with(&api, &url, &token)?;
        assert_eq!(info.name, case.3, "{url}");
        assert_eq!(info.size, Some(4));
        assert!(info.available);
        let file = File::resolve_with(&api, &url, &token)?;
        assert_eq!(file.name(), case.3);
        assert_eq!(file.url.as_str(), format!("https://{}", case.2));
        let mut bytes = Vec::new();
        file.fetch(&api, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data");
    }
    Ok(())
}

#[test]
fn rejects_errors_and_redirects_every_host() -> Test {
    for &case in CASES {
        let mut api = Mock::new(case);
        let url = Url::parse(&format!("https://{}", case.0))?;
        let token = CancelToken::default();
        for (code, error) in [
            (404, Error::Missing),
            (403, Error::Private),
            (451, Error::GeoBlocked),
            (429, Error::Unavailable(300)),
        ] {
            api.code = code;
            assert_eq!(check_with(&api, &url, &token), Err(error), "{url}");
        }
        api.code = 200;
        api.mime = "text/html; charset=utf-8";
        assert_eq!(check_with(&api, &url, &token), Err(Error::Invalid));
        api.mime = "application/dash+xml";
        assert_eq!(check_with(&api, &url, &token), Err(Error::Unsupported));
        api.redirect = Some("https://cdn.donmai.us.invalid/file");
        assert_eq!(check_with(&api, &url, &token), Err(Error::Invalid));
        let mut lookalike = url.clone();
        lookalike.set_host(Some(&format!("{}.invalid", url.host_str().ok_or("host")?)))?;
        assert!(!is_file(&lookalike));
    }
    Ok(())
}

#[test]
fn aliases_and_canonical_forms() -> Test {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 18);
    for (raw, expected) in [
        ("i.ibb.co/Ab", "i.ibb.co/Ab/Ab.png"),
        (
            "cdn-thumbs.imagevenue.com/a/b/c/X12_t.jpg",
            "www.imagevenue.com/X12",
        ),
        (
            "cdn-images.imagevenue.com/a/b/c/X12_o.jpg",
            "www.imagevenue.com/X12",
        ),
        (
            "img3.imagevenue.com/loc1/th_123.jpg",
            "www.imagevenue.com/view/o/?i=123.jpg&h=img3",
        ),
        (
            "cdno-data.imagevenue.com/html.img1/upload2/loc3/a.png",
            "www.imagevenue.com/view/o/?i=a.png&h=img1",
        ),
        (
            "stream1.mixcloud.com/a.m4a?sig=abc",
            "stream1.mixcloud.com/a.m4a?sig=abc",
        ),
    ] {
        let url = Url::parse(&format!("http://{raw}#fragment"))?;
        let clean = canonical(&url).ok_or("canonical")?;
        assert_eq!(clean.as_str(), format!("https://{expected}"));
        assert_eq!(canonical(&clean).as_ref(), Some(&clean));
    }
    for h in ["imgbb.com", "ibb.co", "i.ibb.co"] {
        let url = Url::parse(&format!("https://{h}/ABC"))?;
        assert_eq!(site_host(&url), Some("imgbb.com"));
        assert_eq!(link_id(&url).as_deref(), Some("imgbb.com://ABC"));
    }
    for raw in [
        "tbib.org/index.php?page=post&s=view&id=1",
        "safebooru.org/index.php?page=post&s=view&id=1",
        "thumbnailer.mixcloud.com/unsafe/a.jpg",
        "audiomack.com/song/a/b",
        "audiomack.com/a/song/b",
        "audiomack.com/embed1-large/a/b",
        "audiomack.com/api/music/url/album/a/b/1",
        "img1.imagevenue.com/img.php?loc=1&image=a.jpg",
    ] {
        assert!(is_file(&Url::parse(&format!("https://{raw}"))?), "{raw}");
    }
    for raw in [
        "ibb.co/album",
        "imagevenue.com/GA123",
        "artstation.com/p/assets/a.jpg",
        "mixcloud.com/user/track",
        "clyp.it:81/aa",
        "user@clyp.it/aa",
        "bandcamp.com/album/one",
        "gelbooru.com/index.php?page=post&s=view&id=1&id=2",
        "newgrounds.com/art/view/a/b",
        "danbooru.donmai.us/posts/no",
    ] {
        assert!(!is_file(&Url::parse(&format!("https://{raw}"))?), "{raw}");
    }
    Ok(())
}

#[test]
fn landing_restrictions_and_media_scope() -> Test {
    for (page, error) in [
        ("The artist requested removal of this page", Error::Missing),
        ("You need a gold account to see this image", Error::Private),
        ("Not available in your country", Error::GeoBlocked),
        (
            "<video><source src='https://cdn.donmai.us/x.m3u8'></video>",
            Error::Unsupported,
        ),
        (
            "<a href='http://cdn.donmai.us/a.png'>view original</a>",
            Error::Invalid,
        ),
        (
            "<a href='https://i.ibb.co/a.png'>view original</a>",
            Error::Invalid,
        ),
        (
            "<a href='https://cdn.donmai.us.evil/a.png'>view original</a>",
            Error::Invalid,
        ),
    ] {
        let api = Mock::new(("danbooru.donmai.us/posts/42", page, "", ""));
        assert_eq!(
            check_with(
                &api,
                &Url::parse("https://danbooru.donmai.us/posts/42")?,
                &CancelToken::default()
            ),
            Err(error)
        );
    }
    Ok(())
}

#[test]
fn disguised_documents_and_cancellation() -> Test {
    for (body, error) in [
        ("  <!DOCTYPE html><html>removed</html>", Error::Invalid),
        ("<html>error</html>", Error::Invalid),
        ("#EXTM3U\n", Error::Unsupported),
        ("<?xml version='1.0'?><MPD>", Error::Unsupported),
    ] {
        let response = http::Response::builder()
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Box::new(io::Cursor::new(body.as_bytes())) as crate::probe::Body)?;
        assert_eq!(super::inspect(response).err(), Some(error));
    }
    let token = CancelToken::default();
    for &case in CASES {
        let api = Mock::new(case);
        let url = Url::parse(&format!("https://{}", case.0))?;
        let file = File::resolve_with(&api, &url, &token)?;
        assert!(file.max_chunks(0) > 0);
        match site_host(&url) {
            Some("bandcamp.com") => assert_eq!(file.id(), "bandcamp://track/20"),
            Some("audiomack.com") => assert_eq!(file.id(), "audiomack://track12/album/null"),
            _ => assert_eq!(link_id(&url).as_deref(), Some(file.id())),
        }
        if !file.resumable() {
            assert_eq!(file.max_chunks(8), 1);
        }
    }
    token.cancel();
    for &case in CASES {
        let api = Mock::new(case);
        let url = Url::parse(&format!("https://{}", case.0))?;
        assert_eq!(check_with(&api, &url, &token), Err(Error::Cancelled));
    }
    Ok(())
}
