use super::*;
use crate::hostweb::fixture::Fixture;
use std::{fmt::Write, fs};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn replay(
    input: &str,
    routes: &[(&str, u16, &str)],
    options: &Options,
) -> Test<Result<Output, Error>> {
    let dir = tempfile::tempdir()?;
    let mut table = String::new();
    for (i, (request, status, body)) in routes.iter().enumerate() {
        let file = if *status == 302 {
            format!("redirect:{body}")
        } else {
            i.to_string()
        };
        writeln!(table, "{request} -> {status} text/html {file}")?;
        fs::write(dir.path().join(i.to_string()), body)?;
    }
    fs::write(dir.path().join("routes.txt"), table)?;
    let fixture = Fixture::new(dir.path().to_owned());
    let result = run(
        &fixture,
        &Url::parse(input)?,
        options,
        &CancelToken::default(),
    );
    assert_eq!(
        fixture.log.lock().map_err(|_| Error::Io)?.len(),
        routes.len(),
        "{input}"
    );
    Ok(result)
}

fn one(input: &str, body: &str) -> Test<Output> {
    let url = canonical(&Url::parse(input)?).ok_or(Error::InvalidUrl)?;
    let out = replay(
        input,
        &[(&format!("GET {}", url.path()), 200, body)],
        &Options::default(),
    )??;
    assert_eq!(out.partial, None);
    assert!(out.items.iter().all(|v| v.referer.as_ref() == Some(&url)));
    Ok(out)
}

#[test]
fn routing() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 217);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 217);
    for input in [
        "https://voe.sx/not-an-id",
        "https://xhamster.com/videos/example",
        "https://pornhub.org/album/1",
        "https://voe.sx.bad.test/folder/abc",
        "https://x@pornbox.com/application/watch-page/1",
        "http://xh.video:123/a/X",
        "https://rule34video.party/video/42/foo/",
        "https://www.manyvids.com/Profile/foo",
    ] {
        assert!(!is_container(&Url::parse(input)?), "{input}");
    }
    for (input, host) in [
        (
            "http://fr.pornhubpremium.org/channels/test/videos",
            "pornhub.com",
        ),
        (
            "https://xhamster99.one/users/profiles/sample/photos",
            "xhamster.com",
        ),
        ("https://www.filemoon.to/abcd/a1", "filemoon.sx"),
        ("https://voeunblock.com/embed-abcdefghijkl", "voe.sx"),
        (
            "https://xvideos.red/pornstar-channels/name#_tabRed",
            "xvideos.com",
        ),
        ("https://www.playvids.com/en/v/abc", "playvids.com"),
        ("https://rule34gen.com/models/foo/", "rule34gen.com"),
    ] {
        let url = Url::parse(input)?;
        assert_eq!(site_host(&url), Some(host));
        assert!(link_id(&url).is_some_and(|v| v.starts_with(host)));
    }
    Ok(())
}

#[test]
fn hub_album_and_playlist() -> Test {
    let body = r#"<span class="photoAlbumTitleV2">One &amp; Two</span><a href="/photo/1"><div class="gifStamp"></div><li class="page_next"><a href="/album/9?page=2">"#;
    let out = replay(
        "https://pornhub.com/album/9",
        &[
            ("GET /album/9 q:page=2", 200, r#""/photo/1" "/photo/2""#),
            ("GET /album/9", 200, body),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.package.as_deref(), Some("One & Two"));
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("1.mp4"));
    let list = one(
        "https://www.pornhub.com/playlist/42",
        r#"<section id="videoPlaylist"><li data-vkey="phabc"></section><li data-vkey="phfff">"#,
    )?;
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].url.query(), Some("viewkey=phabc"));
    Ok(())
}

#[test]
fn hamster_gallery_profile_and_short() -> Test {
    let out = one(
        "https://xhamster.com/photos/gallery/demo-123",
        r#"<title>Demo - 12 Pics | xHamster</title>{"photosCount":12,"photos":[{"imageURL":"https:\/\/img.test\/a.jpg"}]}"#,
    )?;
    assert_eq!(out.package.as_deref(), Some("Demo_123"));
    assert_eq!(out.items[0].name.as_deref(), Some("01_12.jpg"));
    let out = replay(
        "https://xhamster.com/users/profiles/name",
        &[
            (
                "GET /users/profiles/name/videos",
                200,
                r#"<script>window.initials={"maxVideoPages":2,"videoListComponent":{"videoThumbProps":[{"pageURL":"/videos/a","title":"A"}]}};</script>"#,
            ),
            (
                "GET /users/profiles/name/videos/2",
                200,
                r#"<a href="/videos/b">"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.items.len(), 2);
    let short = replay(
        "http://xh.video/a/Xy",
        &[("GET /a/Xy", 302, "https://xhamster.com/videos/test")],
        &Options::default(),
    )??;
    assert_eq!(short.items[0].url.path(), "/videos/test");
    Ok(())
}

#[test]
fn albums_and_favorites() -> Test {
    let out = one(
        "https://eporner.com/gallery/abc/my-trip/",
        r#"<a href="/photo/a1/test/"><img id="t1" src="https://img.test/200x100.gif">"#,
    )?;
    assert_eq!(out.package.as_deref(), Some("my trip"));
    assert_eq!(out.items[0].name.as_deref(), Some("1_test.mp4"));
    let out = one(
        "https://motherless.com/f/user/images",
        r#"<a href="/GABC/DEF" class="img-container">"#,
    )?;
    assert_eq!(out.items[0].subdir.as_deref(), Some("user/images"));
    assert_eq!(out.items[0].url.as_str(), "https://motherless.xxx/DEF");
    let out = one(
        "https://porntrex.com/albums/2/sample/",
        r#"<a href="https://img.test/a.jpg" class="item" rel="images">"#,
    )?;
    assert_eq!(out.items[0].url.path(), "/a.jpg");
    Ok(())
}

#[test]
fn async_playlists() -> Test {
    for (host, key) in [("rule34video.com", "from"), ("porntrex.com", "from1")] {
        let first = format!(
            r#"<h1 class="title_video">Test</h1><a data-playlist-item="/video/1/one"> {key}:02"#
        );
        let out = replay(
            &format!("https://{host}/playlists/7/show/"),
            &[
                (
                    &format!("GET /playlists/7/show/ q:{key}=2"),
                    200,
                    r#"data-playlist-item="/video/2/two""#,
                ),
                ("GET /playlists/7/show/", 200, &first),
            ],
            &Options::default(),
        )??;
        assert_eq!(out.items.len(), 2);
        assert_eq!(out.items[1].url.path(), "/video/2/two");
    }
    let out = one(
        "https://spankbang.party/abc/playlist/list",
        r#""/abc-1/playlist/list" "/other-2/playlist/list""#,
    )?;
    assert_eq!(out.items.len(), 1);
    Ok(())
}

#[test]
fn api_pages() -> Test {
    let out = replay(
        "https://xvideos.com/profiles/test",
        &[
            ("GET /profiles/test", 200, "profile"),
            (
                "POST /channels/test/videos/new q:is_first=true",
                200,
                r#"{"nb_videos":2,"videos":[{"id":1,"u":"/video1/a"}]}"#,
            ),
            (
                "POST /channels/test/videos/new/1 q:main_cats=false",
                200,
                r#"{"nb_videos":2,"videos":[{"id":2,"u":"/video2/b"}]}"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.items.len(), 2);
    let out = replay(
        "https://manyvids.com/Profile/9/name/",
        &[
            ("GET /Profile/9/name/Store/Videos/", 200, "store"),
            (
                "GET /bff/store/videos/9/ q:page=1",
                200,
                r#"{"data":[{"id":3,"slug":"demo","price":{"free":true}}],"pagination":{"nextPage":2}}"#,
            ),
            (
                "GET /bff/store/videos/9/ q:page=2",
                200,
                r#"{"data":[{"id":4,"title":"demo","creator":{"slug":"name"},"preview":{"url":"/preview.mp4"}}]}"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.items[0].url.path(), "/Video/3/demo");
    assert_eq!(out.items[1].name.as_deref(), Some("name_demo_PREVIEW.mp4"));
    let out = replay(
        "https://pornbox.com/application/watch-page/2",
        &[
            (
                "GET /contents/2",
                200,
                r#"{"scene_name":"Title","medias":[{"type":"free","media_id":7}]}"#,
            ),
            (
                "GET /media/7/stream q:label_id=29",
                200,
                r#"{"fallback":{"mp4":[{"src":"/a.mp4","bitrate":5},{"src":"/b.mp4","bitrate":9}]}}"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.items[0].url.path(), "/b.mp4");
    Ok(())
}

#[test]
fn embeds_and_tracks() -> Test {
    let out = one(
        "https://missav.com/dm2/fr/clip",
        r#"<a href="https://cdn.test/video" target="_blank" rel="nofollow noopener">"#,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].url.path(), "/en/clip");
    let out = one(
        "https://pornflip.com/v/abc",
        r#"<video data-src720="https://cdn.test/clip.mp4">"#,
    )?;
    assert_eq!(out.items[0].url.path(), "/clip.mp4");
    for url in [
        "https://filemoon.sx/abcd/abc",
        "https://voe.sx/e/abcdefghijkl",
    ] {
        let out = one(
            url,
            r#"<title>Clip</title><track kind="captions" src="/en.vtt"/>"#,
        )?;
        assert_eq!(out.items[1].name.as_deref(), Some("Clip.vtt"));
    }
    Ok(())
}

#[test]
fn limits_partial_and_errors() -> Test {
    let input = "https://voe.sx/folder/test";
    let body = r#"<h1>Folder</h1><a href="/abcdefghijkl"><h6>Clip</h6><a href="/abcdefghijkl"><a href="/folder/test?page=2">2</a>"#;
    for (max_pages, max_items) in [(1, 20), (20, 1)] {
        let out = replay(
            input,
            &[("GET /folder/test", 200, body)],
            &Options {
                max_items,
                max_pages,
                ..Options::default()
            },
        )??;
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].name.as_deref(), Some("Clip.mp4"));
    }
    let out = replay(
        input,
        &[
            ("GET /folder/test q:page=2", 403, "captcha required"),
            ("GET /folder/test", 200, body),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.partial, Some(Error::CaptchaRequired));
    for (code, body, error) in [
        (404, "", Error::NotFound),
        (403, "", Error::Restricted),
        (
            200,
            "This album is a private album uploaded by",
            Error::AccountRequired,
        ),
        (200, "This gallery needs password", Error::PasswordRequired),
        (200, "too many requests", Error::RateLimited(None)),
    ] {
        assert_eq!(
            replay(
                input,
                &[("GET /folder/test", code, body)],
                &Options::default()
            )?,
            Err(error)
        );
    }
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        crawl(&Url::parse(input)?, &Options::default(), &token),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn ajax_and_packed_captions() -> Test {
    let page = replay(
        "https://www.pornhub.com/channels/name/videos",
        &[
            ("GET /channels/name/videos", 200, r#"data-vkey="phabc""#),
            (
                "POST /channels/name/videos/ajax q:page=2 q:o=mr",
                200,
                r#"data-vkey="phabc" data-vkey="phdef""#,
            ),
            (
                "POST /channels/name/videos/ajax q:page=3",
                200,
                r#"data-vkey="phdef""#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.partial, None);
    let page = replay(
        "https://spankbang.com/abc/video/demo",
        &[
            ("GET /abc/video/demo", 200, r#"<div data-streamkey="key">"#),
            (
                "POST /api/videos/stream q:id=key",
                200,
                r#"{"720p":["https://cdn.test/a.mp4"]}"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(page.items[0].url.path(), "/a.mp4");
    let page = one(
        "https://filemoon.sx/e/abc",
        r#"p}('0:[{1:"2",3:"/en.4"}]',10,5,'tracks|kind|captions|file|vtt'.split('|')"#,
    )?;
    assert_eq!(page.items[1].url.path(), "/en.vtt");
    Ok(())
}
