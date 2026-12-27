use super::*;
use crate::hostweb::fixture::Fixture;
use std::{fmt::Write, fs};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn replay(raw: &str, routes: &[(&str, u16, &str)], opts: &Options) -> Test<Result<Output, Error>> {
    let tmp = tempfile::tempdir()?;
    let mut table = String::new();
    for (index, (request, status, body)) in routes.iter().enumerate() {
        let file = if body.starts_with("redirect:") {
            (*body).to_owned()
        } else {
            fs::write(tmp.path().join(index.to_string()), body)?;
            index.to_string()
        };
        writeln!(table, "{request} -> {status} text/html {file}")?;
    }
    fs::write(tmp.path().join("routes.txt"), table)?;
    let api = Fixture::new(tmp.path().to_owned());
    let result = run(&api, &Url::parse(raw)?, opts, &CancelToken::default());
    assert_eq!(
        api.log.lock().map_err(|_| Error::Io)?.len(),
        routes.len(),
        "{raw}"
    );
    Ok(result)
}
#[test]
fn routes_and_guards() -> Test {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 86);
    for path in [
        "dw.com/de/test/av-7",
        "cdn.dwnld.net/a1",
        "ebay.co.uk/itm/23",
        "ebiblioteca.org/lecturas/?/v/1",
        "efukt.com/out.php?id=1",
        "comics.8muses.com/comics/album/test",
        "8tracks.com/user/mix",
        "elitebabes.com/entry/",
        "embedy.cc/movies/XYZ=",
        "emuparadise.me/test/rom/1234",
        "emuparadise.me/roms/roms.php?gid=8",
        "emulatorgames.net/download/test",
        "epubbooks.com/book/1-test",
        "discuss.eroscripts.com/t/test/1",
        "erotelki.org/photos/test/2-title.html",
        "etsy.com/uk/listing/2/name",
        "a.exposure.co/title",
        "there.to/f/test",
        "javip.pro/v/slug#javclName=1234",
        "fakku.net/a/b/read",
        "members.fantasymassage.com/en/video//title/1",
        "fbjav.com/test-8",
        "short.articlix.com/abc",
        "festivalohnebands.de/bilder/test/",
        "fex.net/en/s/abc#8",
    ] {
        let u = Url::parse(&format!("http://{path}"))?;
        assert!(is_container(&u), "{path}");
        let normalized = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(normalized.scheme(), "https");
        assert_eq!(link_id(&u), link_id(&normalized));
    }
    for raw in [
        "https://fex.net/s/abc#bad",
        "https://fex.net.invalid/s/abc",
        "https://user@etsy.com/listing/1/title",
        "https://www.exposure.co/story",
        "https://elitebabes.com/models/",
        "https://8tracks.com/explore/new",
        "https://emuparadise.me/a/b/1234-download",
        "https://fc.lc:8080/abc",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    Ok(())
}
#[test]
fn fex_auth_pagination_and_limits() -> Test {
    let token = (
        "GET /api/v1/anonymous/upload-token",
        200,
        r#"{"token":"anonymous"}"#,
    );
    let locked = ("GET /api/v2/file/share/children/abc/9 q:page=1", 401, "");
    let url = "https://fex.net/s/abc#9";
    assert_eq!(
        replay(url, &[token, locked], &Options::default())?,
        Err(Error::PasswordRequired)
    );
    let routes = [
        token,
        locked,
        (
            "POST /api/v2/file/share/abc/auth",
            200,
            r#"{"token":"scope"}"#,
        ),
        (
            "GET /api/v2/file/share/s/children/abc/9 q:page=1",
            200,
            r#"{"children":[{"id":2,"name":"Child","is_dir":true}],"pagination":{"pages":2}}"#,
        ),
        (
            "GET /api/v2/file/share/s/children/abc/9 q:page=2",
            200,
            r#"{"children":[{"id":3,"name":"a.txt","download_url":"https://files.invalid/a","size":55}],"pagination":{"pages":2}}"#,
        ),
    ];
    let mut opts = Options {
        password: Some("fixture".to_owned()),
        ..Options::default()
    };
    let output = replay(url, &routes, &opts)??;
    assert_eq!(output.items.len(), 2);
    assert_eq!(output.items[0].subdir.as_deref(), Some("Child"));
    assert_eq!(output.items[0].url.as_str(), "https://fex.net/s/abc#2");
    assert_eq!(output.items[1].size, Some(55));
    assert_eq!(output.items[1].password, opts.password);
    opts.max_pages = 1;
    assert_eq!(replay(url, &routes[..4], &opts)??.items.len(), 1);
    opts.max_pages = 2;
    opts.max_items = 1;
    assert_eq!(replay(url, &routes[..4], &opts)??.items.len(), 1);
    Ok(())
}
#[test]
fn discourse_batches() -> Test {
    let data=serde_json::json!({"title":"Topic","post_stream":{"stream":[1,2],"posts":[{"id":1,"post_number":1,"cooked":r#"<a href="/uploads/id.funscript">Example.roll.funscript</a><a href="/uploads/p.jpg"></a>"#}]}}).to_string();
    let more=serde_json::json!({"post_stream":{"posts":[{"post_number":2,"cooked":r#"<a href="/uploads/skip.jpg"></a><a href="/uploads/v.mp4"></a>"#}]}}).to_string();
    let output = replay(
        "https://discuss.eroscripts.com/t/topic/1",
        &[
            ("GET /t/topic/1.json", 200, &data),
            ("GET /t/1/posts.json q:post_ids[]=2", 200, &more),
        ],
        &Options::default(),
    )??;
    assert_eq!(output.items.len(), 3);
    assert_eq!(output.items[1].name.as_deref(), Some("Example-1.jpg"));
    assert_eq!(output.items[2].url.path(), "/uploads/v.mp4");
    Ok(())
}
#[test]
fn xhr_and_quality() -> Test {
    let opts = Options::default();
    let out = replay(
        "https://embedy.cc/movies/id=",
        &[
            (
                "GET /movies/id=",
                200,
                r#"<meta property="og:title" content="Example">"#,
            ),
            (
                "POST /video.get/ q:video=id=",
                200,
                r#"{"response":[0,{"files":{"720":"https://cdn.embedy.cc/file"}}]}"#,
            ),
        ],
        &opts,
    )??;
    assert_eq!(out.items[0].name.as_deref(), Some("Example_720.mp4"));
    assert_eq!(
        out.items[0].referer.as_ref().map(Url::path),
        Some("/movies/id=")
    );
    let out = replay(
        "https://fembed.net/f/abc",
        &[
            ("GET /f/abc", 200, "<title>Clip - Free download</title>"),
            (
                "POST /api/source/abc",
                200,
                r#"{"success":true,"data":[{"file":"/small","label":"360p","type":"mp4"},{"file":"/large","label":"720p","type":"mp4"}]}"#,
            ),
        ],
        &opts,
    )??;
    assert_eq!(out.items[0].name.as_deref(), Some("Clip-720p.mp4"));
    let out = replay(
        "https://festivalohnebands.de/bilder/bilder-2026/",
        &[
            (
                "GET /bilder/bilder-2026/",
                200,
                r#"<div data-vc-public-nonce="a" data-vc-grid-settings="{&quot;action&quot;:1,&quot;style&quot;:2,&quot;page_id&quot;:3,&quot;items_per_page&quot;:4,&quot;shortcode_id&quot;:5,&quot;tag&quot;:6}">"#,
            ),
            (
                "POST /wp-admin/admin-ajax.php q:vc_post_id=3 q:_vcnonce=a",
                200,
                r#"<img src="/wp-content/uploads/a.jpg">"#,
            ),
        ],
        &opts,
    )??;
    assert_eq!(out.items[0].subdir.as_deref(), Some("FoB/2026"));
    Ok(())
}
#[test]
fn redirects_and_attention() -> Test {
    let opts = Options::default();
    let out = replay(
        "https://dwnld.net/abc",
        &[("GET /abc", 302, "redirect:https://files.invalid/test")],
        &opts,
    )??;
    assert_eq!(out.items[0].url.host_str(), Some("files.invalid"));
    for (url, path, status, body, error) in [
        (
            "https://fc.lc/abc",
            "GET /abc",
            200,
            "g-recaptcha",
            Error::CaptchaRequired,
        ),
        (
            "https://fakku.net/a/b/read",
            "GET /a/b/read",
            200,
            "login",
            Error::AccountRequired,
        ),
        (
            "https://etsy.com/listing/1/title",
            "GET /listing/1/title",
            404,
            "",
            Error::NotFound,
        ),
        (
            "https://ebay.com/itm/1",
            "GET /itm/1",
            400,
            "",
            Error::NotFound,
        ),
    ] {
        assert_eq!(replay(url, &[(path, status, body)], &opts)?, Err(error));
    }
    assert_eq!(
        replay(
            "https://members.fantasymassage.com/en/video//test/1",
            &[],
            &opts
        )?,
        Err(Error::AccountRequired)
    );
    let out = replay(
        "https://erotelki.org/engine/go.php?url=aHR0cHM6Ly9leGFtcGxlLmNvbQ==",
        &[],
        &opts,
    )??;
    assert_eq!(out.items[0].url.as_str(), "https://example.com/");
    Ok(())
}

#[test]
fn listing_extractors() -> Test {
    for (path, body, target) in [
        (
            "dw.com/en/story/av-1",
            r#"<source src="https://video.invalid/master.m3u8" type="application/x-mpegURL">"#,
            "/master.m3u8",
        ),
        (
            "ebay.com/itm/123",
            r#"<title>Example | eBay.de</title>{"maxImageUrl":"https://images.invalid/s200.jpg","maxImageUrl":"https://images.invalid/s900.jpg"}"#,
            "/s900.jpg",
        ),
        (
            "etsy.com/listing/1/sample",
            r#"<img data-src-zoom-image="https://images.invalid/large.jpg">"#,
            "/large.jpg",
        ),
        (
            "a.exposure.co/story",
            r#"<script>photos = [{"asset_url":"https://images.invalid/1.jpg?q=2"}]</script>"#,
            "/1.jpg",
        ),
        (
            "efukt.com/123-example.html",
            r#"<a target="_blank" href="/content/img.jpg">"#,
            "/content/img.jpg",
        ),
        (
            "8muses.com/comics/album/one",
            r#"<a href="/picture/one/1">"#,
            "/picture/one/1",
        ),
        (
            "elitebabes.com/test-page/",
            r#"<source src="https://video.invalid/a.mp4" type="video/mp4">"#,
            "/a.mp4",
        ),
        (
            "emuparadise.me/roms/test/1234",
            r#"<a href="/roms/test/1234-download">Download Test</a> (1 MB)"#,
            "/roms/test/1234-download",
        ),
        (
            "epubbooks.com/book/2-sample",
            r#"<li class="list-group-item clearfix">Kindle <a href="/downloads/4">12 KB</a></li>"#,
            "/downloads/4",
        ),
        (
            "fakku.net/a/b/read",
            r#"<title>Example</title>window.params.thumbs = ["/thumbs/2.thumb.jpg"]; "//t.fakku.net/images/book/images/""#,
            "/images/book/images/2.jpg",
        ),
        (
            "fbjav.com/sample-2",
            r#"{"thumbnailUrl":"https://images.invalid/cover.jpg"}"#,
            "/cover.jpg",
        ),
        (
            "8tracks.com/tracks/1",
            r#"<h2 id="artist_name">Artist</h2>Album:</strong>Example&nbsp;&nbsp; "name":"Track""#,
            "/tracks/1",
        ),
    ] {
        let raw = format!("https://{path}");
        let req = format!("GET {}", Url::parse(&raw)?.path());
        let result = replay(&raw, &[(&req, 200, body)], &Options::default())?;
        assert!(result.is_ok(), "{path} {result:?}");
        let out = result?;
        assert_eq!(out.items.len(), 1, "{path}");
        assert_eq!(out.items[0].url.path(), target, "{path}");
    }
    Ok(())
}

#[test]
fn intermediate_forms_and_unload_links() -> Test {
    let opts = Options::default();
    let out = replay(
        "https://emulatorgames.net/roms/a/b",
        &[
            (
                "GET /roms/a/b",
                200,
                r#"<form method="post" action="/download/b"><input name="key" value="test"></form><div data-id="4">"#,
            ),
            ("POST /download/b q:key=test", 200, "ok"),
            (
                "POST /prompt/ q:get_type=post q:get_id=4",
                200,
                r#"["https://files.invalid/game.zip"]"#,
            ),
        ],
        &opts,
    )??;
    assert_eq!(out.items[0].url.path(), "/game.zip");
    let page = format!(
        "<h3><strong>Books</strong></h3>openUnload(2, 7){}",
        " ".repeat(250)
    );
    let out = replay(
        "https://ebiblioteca.org/lecturas/?/v/2",
        &[
            ("GET /lecturas/", 200, &page),
            (
                "GET /descargar.php q:x=2 q:cual=7",
                200,
                "Descargar() { window.location = 'https://files.invalid/book'",
            ),
        ],
        &opts,
    )??;
    assert_eq!(out.package.as_deref(), Some("Books"));
    assert_eq!(out.items[0].url.path(), "/book");
    Ok(())
}

#[test]
fn fakku_title_required() -> Test {
    let html =
        r#"window.params.thumbs = ["/thumbs/2.thumb.jpg"]; "//t.fakku.net/images/book/images/""#;
    assert_eq!(
        replay(
            "https://fakku.net/a/b/read",
            &[("GET /a/b/read", 200, html)],
            &Options::default()
        )?,
        Err(Error::Protocol)
    );
    Ok(())
}

#[test]
fn tracks_session_and_title() -> Test {
    let out = replay(
        "https://8tracks.com/user/mix",
        &[
            (
                "GET /user/mix",
                200,
                r#"<meta content="First" property="og:title"><a href="/mixes/9/"><span id="tracks_count">1</span>"#,
            ),
            (
                "GET /sets/new q:format=jsonh",
                200,
                r#"{"play_token":"123"}"#,
            ),
            (
                "GET /sets/123/play q:mix_id=9",
                200,
                r#"{"set":{"track":{"track_file_stream_url":"https://audio.invalid/stream"}}}"#,
            ),
            (
                "GET /mixes/9/tracks_for_international.jsonh",
                200,
                r#"{"tracks":[{"performer":"Artist","name":"Track"}]}"#,
            ),
        ],
        &Options::default(),
    )??;
    assert_eq!(out.items[0].name.as_deref(), Some("01.Artist - Track.mp3"));
    assert_eq!(out.items[0].url.path(), "/stream");
    Ok(())
}
