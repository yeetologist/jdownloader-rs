use super::*;
use crate::hostweb::fixture::Fixture;
use std::fmt::Write;

type Check = Result<(), Box<dyn std::error::Error>>;

fn replay(
    input: &str,
    routes: &[(&str, &str)],
    options: &Options,
) -> Result<Output, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut table = String::new();
    for (i, (path, content)) in routes.iter().enumerate() {
        let file = format!("page{i}");
        std::fs::write(dir.path().join(&file), content)?;
        let response = if content.starts_with("redirect:") {
            format!("302 text/html {content}")
        } else {
            format!("200 text/html {file}")
        };
        writeln!(table, "GET {path} -> {response}")?;
    }
    std::fs::write(dir.path().join("routes.txt"), table)?;
    let api = Fixture::new(dir.path().to_owned());
    let out = run(&Url::parse(input)?, options, &CancelToken::default(), &api)?;
    assert!(out.items.len() <= options.max_items);
    Ok(out)
}

#[test]
fn routes_and_aliases() -> Check {
    assert_eq!(
        ALL_DOMAINS.len(),
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len()
    );
    for raw in [
        "https://instagram.com/user/reel/A_9/",
        "https://mobile.twitter.com/i/web/status/91",
        "https://blog.tumblr.com/",
        "https://de.pinterest.co.uk/author/board/section",
        "https://m.facebook.com/photo.php?fbid=4",
        "https://vkvideo.ru/video-1_2",
        "https://odnoklassniki.ru/videoembed/13",
        "https://api.pinterest.com/url_shortener/a/redirect/",
        "https://e.issuu.com/embed.html#3/4",
        "https://photos.app.goo.gl/ABC",
    ] {
        let url = Url::parse(raw)?;
        assert!(is_container(&url), "{raw}");
        assert!(link_id(&url).is_some());
    }
    for raw in [
        "https://x.com.invalid/a",
        "https://a@t.co/b",
        "https://64.media.tumblr.com/file.jpg",
        "https://pinterest.de/ideas/a",
        "https://vk.com/doc1_2",
        "https://photos.google.com/share/a",
        "https://photos.google.com/share/a/photo/b?key=k",
        "https://scribd.com/document/2/title",
        "https://slideshare.net/category/slides",
        "https://instagram.com:123/p/abc",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    assert_eq!(
        link_id(&Url::parse("http://twitter.com/user/status/1#fragment")?).as_deref(),
        Some("x.com://user/status/1")
    );
    Ok(())
}

#[test]
fn shorteners_return_destinations() -> Check {
    for (host, target) in [
        ("t.co", "https://example.test/abc"),
        ("pin.it", "https://pinterest.com/pin/4"),
        ("fb.watch", "https://facebook.com/watch/?v=8"),
        ("tmblr.co", "https://a.tumblr.com/post/3"),
        (
            "vk.cc",
            "https://vk.com/away.php?to=https%3A%2F%2Fexample.test%2Fabc",
        ),
    ] {
        let output = replay(
            &format!("https://{host}/A"),
            &[("/A", &format!("redirect:{target}"))],
            &Options::default(),
        )?;
        assert_eq!(
            output.items[0].url.as_str(),
            if host == "vk.cc" {
                "https://example.test/abc"
            } else {
                target
            }
        );
    }
    let out = replay(
        "https://t.co/b",
        &[(
            "/b",
            r#"<meta http-equiv="refresh" content="0;URL=https://example.test/b#_=_">"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].url.as_str(), "https://example.test/b");
    Ok(())
}

#[test]
fn public_media_selection() -> Check {
    for (url, body, file) in [
        (
            "https://instagram.com/p/AB",
            r#"<script>window._sharedData = {"graphql":{"shortcode_media":{"display_url":"https://cdn.test/cover.jpg","edge_sidecar_to_children":{"edges":[{"node":{"video_url":"https://cdn.test/film.mp4"}}]}}}};</script>"#,
            "film.mp4",
        ),
        (
            "https://x.com/u/status/1",
            r#"{"data":{"tweetResult":{"result":{"legacy":{"extended_entities":{"media":[{"media_url_https":"https://cdn.test/poster.jpg","video_info":{"variants":[{"bitrate":2,"url":"https://cdn.test/hd.mp4"},{"bitrate":1,"url":"https://cdn.test/sd.mp4"}]}}]}}}}}}"#,
            "hd.mp4",
        ),
        (
            "https://tumblr.com/a/4",
            r#"{"response":{"content":[{"type":"image","media":[{"width":800,"url":"https://cdn.test/full.jpg"},{"width":100,"url":"https://cdn.test/thumb.jpg"}]}]}}"#,
            "full.jpg",
        ),
        (
            "https://pinterest.it/pin/1",
            r#"{"images":{"orig":{"url":"https://cdn.test/orig.jpg"}}}"#,
            "orig.jpg",
        ),
        (
            "https://facebook.com/reel/18",
            r#"<script type="application/json">{"browser_native_sd_url":"https://cdn.test/sd.mp4","browser_native_hd_url":"https://cdn.test/hd.mp4"}</script>"#,
            "hd.mp4",
        ),
        (
            "https://vk.ru/wall-1_2",
            r#"{"attachments":[{"audio":{"artist":"A","title":"T","url":"https://cdn.test/a.mp3"}}]}"#,
            "a.mp3",
        ),
        (
            "https://ok.ru/video/5",
            r#"{"videos":[{"name":"hd","url":"https://cdn.test/high.mp4"},{"name":"low","url":"https://cdn.test/low.mp4"}]}"#,
            "high.mp4",
        ),
        (
            "https://slideshare.net/slideshow/demo/22",
            r#"<img data-testid="vertical-slide-image" srcset="https://cdn.test/large.jpg 900w, https://cdn.test/small.jpg 300w">"#,
            "large.jpg",
        ),
    ] {
        let source = Url::parse(url)?;
        let out = replay(url, &[(source.path(), body)], &Options::default())?;
        assert_eq!(out.items.len(), 1, "{url}");
        assert!(out.items[0].url.path().ends_with(file), "{url}");
    }
    Ok(())
}

#[test]
fn shared_photos_and_publication() -> Check {
    let out = replay(
        "https://photos.app.goo.gl/A",
        &[
            ("/A", "redirect:https://photos.google.com/share/abc?key=k"),
            (
                "/share/abc",
                r#"<title>Shared album - Ann – June &amp; July - Google Photos</title>["abcdefghijklmnopqrstuv",["https://example.test/p"]]"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.package.as_deref(), Some("June & July"));
    assert_eq!(
        out.items[0].url.as_str(),
        "https://photos.google.com/share/abc/photo/abcdefghijklmnopqrstuv?key=k"
    );
    let out = replay(
        "https://e.issuu.com/embed.html#3/4",
        &[
            (
                "/config/4.json",
                r#"{"ownerUsername":"ann","documentURI":"issue"}"#,
            ),
            (
                "/api/content-service/public.reader.dynamic",
                r#"{"result":{"data":{"json":{"metadata":{"title":"June"}}}}}"#,
            ),
            (
                "/ann/issue/reader3_4.json",
                r#"{"document":{"pages":[{"imageUri":"cdn.test/p"},{"isPagePaywalled":true}]}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("June_page_0001.jpg"));
    assert_eq!(out.partial, Some(Error::Restricted));
    Ok(())
}

#[test]
fn paging_dedup_and_limits() -> Check {
    let routes = [
        (
            "/collections/1/demo",
            "<span class=\"subtitle\">2 books</span>",
        ),
        (
            "/collections/1/get_collection_documents q:page=0",
            r#"{"objects":"<a href=\"https://www.scribd.com/doc/3/D\">D</a>","has_more":true}"#,
        ),
        (
            "/collections/1/get_collection_documents q:page=1",
            r#"<a href="/doc/3/D">D</a><a href="/doc/4/E">E</a>"#,
        ),
    ];
    for (pages, items, count) in [(3, 5, 2), (2, 5, 1), (3, 1, 1)] {
        let out = replay(
            "https://www.scribd.com/collections/1/demo",
            &routes,
            &Options {
                max_pages: pages,
                max_items: items,
                ..Options::default()
            },
        )?;
        assert_eq!(out.items.len(), count);
        assert_eq!(out.items[0].name.as_deref(), Some("D.pdf"));
        assert_eq!(out.partial, None);
    }
    Ok(())
}

#[test]
fn restrictions() -> Check {
    for (body, error) in [
        ("login_required", Error::AccountRequired),
        ("captcha_required", Error::CaptchaRequired),
        ("Too many requests", Error::RateLimited(None)),
        ("Access denied", Error::Restricted),
        ("Page isn't available", Error::NotFound),
    ] {
        let err = replay(
            "https://instagram.com/p/x",
            &[("/p/x", body)],
            &Options::default(),
        )
        .err()
        .ok_or(Error::Protocol)?;
        assert_eq!(err.downcast_ref::<Error>(), Some(&error));
    }
    Ok(())
}

#[test]
fn guest_fallbacks_and_board_bookmarks() -> Check {
    let out = replay(
        "https://x.com/a/status/55",
        &[
            ("/a/status/55", "<html></html>"),
            (
                "/tweet-result q:id=55",
                r#"{"mediaDetails":[{"media_url_https":"https://cdn.test/a.jpg"}]}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("a.jpg"));
    let out = replay(
        "https://a.tumblr.com/",
        &[
            ("/", "<html></html>"),
            (
                "/api/v2/blog/a.tumblr.com/posts",
                r#"{"response":{"blog":{"title":"Albums"},"posts":[{"original_size":{"url":"https://cdn.test/1.jpg"}}],"_links":{"next":{"href":"/v2/next"}}}}"#,
            ),
            (
                "/api/v2/next",
                r#"{"response":{"posts":[{"original_size":{"url":"https://cdn.test/2.jpg"}}]}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.package.as_deref(), Some("Albums"));
    let out = replay(
        "https://pinterest.com/a/art/",
        &[
            (
                "/a/art/",
                r#"{"initialReduxState":{"resources":{"BoardResource":[{"data":{"name":"Art","id":"4"}}],"BoardFeedResource":[{"data":[{"board_section":{"title":"Ink"},"images":{"orig":{"url":"https://cdn.test/1.jpg"}}}],"nextBookmark":"page2"}]}}}"#,
            ),
            (
                "/resource/BoardFeedResource/get/ q:source_url=/a/art/",
                r#"{"resource_response":{"data":[{"images":{"orig":{"url":"https://cdn.test/2.jpg"}}}],"bookmark":"-end-"}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].subdir.as_deref(), Some("Ink"));
    assert_eq!(out.package.as_deref(), Some("Art"));
    Ok(())
}

#[test]
fn album_links_and_cancellation() -> Check {
    let out = replay(
        "https://ok.ru/video/c1",
        &[(
            "/video/c1",
            r#"<span class="album-info_name textWrap">Films</span><a href="/video/22" title="Test">watch</a>"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("Test.mp4"));
    let out = replay(
        "https://vk.ru/album-1_3",
        &[(
            "/album-1_3",
            r#"<div data-photo-id="-1_2"></div><a href="/video-1_3">Video</a>"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(
            &Url::parse("https://instagram.com/p/test")?,
            &Options::default(),
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
