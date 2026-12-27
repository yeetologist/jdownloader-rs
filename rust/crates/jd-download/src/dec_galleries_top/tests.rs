use super::*;
use crate::hostweb::fixture::Fixture;
use std::{error::Error as StdError, fs};

type TestResult<T = ()> = Result<T, Box<dyn StdError>>;

fn replay(input: &str, routes: &[(&str, &str)], options: &Options) -> TestResult<Output> {
    let temp = tempfile::tempdir()?;
    let mut table = String::new();
    for (i, (request, body)) in routes.iter().enumerate() {
        use std::fmt::Write;
        writeln!(table, "{request} -> 200 text/html {i}")?;
        fs::write(temp.path().join(i.to_string()), body)?;
    }
    fs::write(temp.path().join("routes.txt"), table)?;
    let fixture = Fixture::new(temp.path().to_owned());
    let out = run(
        &fixture,
        &Url::parse(input)?,
        options,
        &CancelToken::default(),
    )?;
    assert_eq!(out.partial, None, "{input}");
    assert_eq!(
        fixture.log.lock().map_err(|_| Error::Io)?.len(),
        routes.len(),
        "{input}"
    );
    Ok(out)
}

#[test]
fn domains_and_aliases() -> TestResult {
    let domains: HashSet<_> = ALL_DOMAINS.iter().copied().collect();
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    assert_eq!(domains.len(), 56);
    for (raw, expected) in [
        (
            "http://m.imgur.com/a/abcDE/all#foo",
            "https://imgur.com/a/abcDE",
        ),
        (
            "https://thumbs2.imagebam.com/1/aa/bb/Abc_t.jpg",
            "https://imagebam.com/view/Abc",
        ),
        (
            "https://s1.turboimg.net/t1/5_one.jpg",
            "https://turboimagehost.com/p/5/one.jpg.html",
        ),
        (
            "https://jpg.church/album/slug.abc",
            "https://goonbox.cr/a/abc",
        ),
        (
            "https://next.photobucket.com/u/user/a/abcd",
            "https://photobucket.com/u/user/a/abcd",
        ),
    ] {
        let url = Url::parse(raw)?;
        assert_eq!(canonical(&url), Some(Url::parse(expected)?));
        assert_eq!(link_id(&url), link_id(&Url::parse(expected)?));
    }
    for raw in [
        "ftp://imgur.com/a/abcde",
        "https://imgur.com.evil.test/a/abcde",
        "https://imgur.com/download/abcde",
        "https://imgur.com/a/1234",
        "https://xxxporn.pics/sex/123",
        "https://erome.com:333/a/1",
        "https://u@imx.to/g/1",
        "https://pixabay.com/photos/cat-42/",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    Ok(())
}

#[test]
fn html_cases() -> TestResult {
    html_rows()
        .iter()
        .try_for_each(|&(input, body, expected)| check_html(input, body, expected))
}
fn html_rows() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        (
            "saint.to/a/abcde",
            r#"const FILES = [{"id":"K","name":"f","size":7}];"#,
            "/d/K",
        ),
        (
            "imagebam.com/gallery/z",
            r#"<a href="/image/ABC">"#,
            "/image/ABC",
        ),
        (
            "imgbox.com/g/ab",
            r#"<h1>Album - 1 images</h1><a href="/C"><img alt="C.jpg">"#,
            "/C",
        ),
        (
            "imgbox.com/C",
            r#"<img src="https://i.imgbox.com/c.jpg">"#,
            "/c.jpg",
        ),
        (
            "pixhost.to/gallery/ab",
            r#"<a href="/show/7/2_cat.jpg">"#,
            "/show/7/2_cat.jpg",
        ),
        (
            "imagetwist.com/p/person/12",
            r#"<a href="https://imagetwist.com/abcd12345678">"#,
            "/abcd12345678",
        ),
        (
            "imx.to/g/42",
            r#"<a href="https://imx.to/i/cat" title="cat.jpg">"#,
            "/i/cat",
        ),
        (
            "turboimagehost.net/album/5/cats/",
            r#"<a href="/p/2/cat.jpg.html">"#,
            "/p/2/cat.jpg.html",
        ),
        (
            "pimpandhost.com/album/2",
            r#"<a href="/image/10" data-filename="x.jpg" data-size="5">"#,
            "/image/10",
        ),
        (
            "up2img.com/album/ABC123/trip/",
            r#"<a href="/viewimage/a/b/c/MQ==.html">"#,
            "/album/ABC123/trip/viewimage/a/b/c/MQ==.html",
        ),
        (
            "imgtaxi.com/gallery-3.html",
            r#"<div class='all_images'><a href="/img-q.html"><img src="https://imgtaxi.com/images/small/q.jpg"/></a></div></div>"#,
            "/img-q.html",
        ),
        ("erocurves.com/album", r#"<a href="/pic.jpg">"#, "/pic.jpg"),
        (
            "commons.wikimedia.org/wiki/Category:Pictures_by_User:Cat",
            r#"<li class="gallerybox"><a href="/wiki/File:Cat.jpg" title="File:Cat.jpg">2 KB</a></li>"#,
            "/wiki/File:Cat.jpg",
        ),
        (
            "pixabay.com/videos/cat-12/",
            r#"{"contentUrl":"https://cdn.test/cat.mp4"}"#,
            "/cat.mp4",
        ),
        (
            "pixabay.com/music/cat-5/",
            r#"<a href="https://cdn.test/audio.mp3" class="audio-download download-button">"#,
            "/audio.mp3",
        ),
        (
            "cyberdrop.me/a/cats",
            r#"dynamicEl: [{"downloadUrl":"https://cdn.test/cat.jpg"}]"#,
            "/cat.jpg",
        ),
    ]
}
fn check_html(input: &str, body: &str, expected: &str) -> TestResult {
    let raw = format!("https://{input}");
    let url = Url::parse(&raw)?;
    let route = if input.starts_with("imagetwist") {
        "GET / q:fld_id=12 q:usr_login=person".to_owned()
    } else {
        format!("GET {}", url.path())
    };
    let out =
        replay(&raw, &[(&route, body)], &Options::default()).map_err(|e| format!("{raw} {e}"))?;
    assert_eq!(out.items.len(), 1, "{input}");
    assert_eq!(out.items[0].url.path(), expected, "{input}");
    match input {
        "saint.to/a/abcde" => {
            assert_eq!(out.items[0].name.as_deref(), Some("f"));
            assert_eq!(out.items[0].size, Some(7));
        }
        "imgbox.com/g/ab" => assert_eq!(out.items[0].url.as_str(), "http://imgbox.com/C"),
        s if s.starts_with("pixabay.com/") => assert_eq!(
            out.items[0].url.as_str(),
            format!("https://cdn.test{expected}")
        ),
        _ => (),
    }
    Ok(())
}

#[test]
fn referrers_and_resolution() -> TestResult {
    let input = "https://erome.com/a/id";
    let body = r#"<meta property="og:title" content="A &amp; B"><b id="user_name">user</b>
<div class="media-group"><img class="img" data-src="https://cdn.test/1.jpg"></div>
<div class="media-group"><video poster="https://cdn.test/2.jpg"><source src="https://cdn.test/2.mp4" type="video/mp4"></video></div>"#;
    let out = replay(input, &[("GET /a/id", body)], &Options::default())?;
    assert_eq!(out.package.as_deref(), Some("user - id - A & B"));
    assert_eq!(out.items.len(), 3);
    assert!(
        out.items
            .iter()
            .all(|e| e.referer.as_ref().map(Url::as_str) == Some(input))
    );
    let input = "https://wallpaperscraft.com/wallpaper/cat_2";
    let out = replay(
        input,
        &[(
            "GET /wallpaper/cat_2",
            r#"<h1>Download Cat</h1>Original Resolution: 3x4<a href="/download/cat_2/3x4"><a href="/download/cat_2/1x2"><img class="wallpaper__image" src="https://cdn.test/cat_1x2.jpg">"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].url.path(), "/cat_3x4.jpg");
    assert_eq!(out.items[0].referer, Some(Url::parse(input)?));
    Ok(())
}

#[test]
fn bounded_api_pagination() -> TestResult {
    let routes = [
        (
            "GET /api/albums/ab",
            r#"{"album":{"title":"Set","images_count":2},"images":[{"encoded_id":"1","original_filename":"a.jpg","size_bytes":10}],"pagination":{"last_page":2}}"#,
        ),
        (
            "GET /api/albums/ab/images q:page=2",
            r#"{"images":[{"encoded_id":"1"},{"encoded_id":"2","original_filename":"b.jpg","size_bytes":20}],"pagination":{"last_page":2}}"#,
        ),
    ];
    let input = "https://jpg.church/album/title.ab";
    let out = replay(input, &routes, &Options::default())?;
    assert_eq!(out.package.as_deref(), Some("Set"));
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].size, Some(10));
    assert_eq!(out.items[1].url.as_str(), "https://goonbox.cr/img/2");
    assert_eq!(out.items[0].url.as_str(), "https://goonbox.cr/img/1");
    assert_eq!(out.items[1].name.as_deref(), Some("b.jpg"));
    assert_eq!(out.items[1].size, Some(20));
    for options in [
        Options {
            max_items: 1,
            ..Options::default()
        },
        Options {
            max_pages: 1,
            ..Options::default()
        },
    ] {
        assert_eq!(replay(input, &routes[..1], &options)?.items.len(), 1);
    }
    Ok(())
}

#[test]
fn album_endpoints_and_nested_galleries() -> TestResult {
    let out = replay(
        "https://imgur.com/gallery/title-ABCDE",
        &[
            ("GET /gallery/title-ABCDE", "<title>Test - Imgur</title>"),
            (
                "GET /gallery/ABCDE/album_images/hit.json q:all=true",
                r#"{"data":{"images":[{"hash":"xy123","size":13}]}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].url.path(), "/download/xy123");
    let out = replay(
        "https://photobucket.com/u/owner",
        &[(
            "POST /api/graphql/v2",
            r#"{"data":{"getAllPublicAlbums":[{"id":"abc"}]}}"#,
        )],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].url.path(), "/u/owner/a/abc");
    let out = replay(
        "https://pichunter.com/models/test",
        &[
            ("GET /models/test", r#"<a href="/gallery/4">"#),
            (
                "GET /gallery/4",
                r#"<title>Test</title><a href="/1.jpg"><a href="/1.jpg">"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].package.as_deref(), Some("Test 4"));
    assert_eq!(out.items[0].name.as_deref(), Some("image_1.jpg"));
    Ok(())
}

#[test]
fn no_request_paths_and_cancellation() -> TestResult {
    for (raw, expected) in [
        (
            "https://i.imgur.com/abcde.jpg",
            "https://imgur.com/download/abcde",
        ),
        (
            "https://thumbs2.imagebam.com/1/aa/bb/Abc_t.jpg",
            "https://www.imagebam.com/view/Abc",
        ),
        ("https://cyberdrop.me/f/key", "https://cyberdrop.cr/f/key"),
    ] {
        let output = replay(raw, &[], &Options::default())?;
        assert_eq!(output.items[0].url.as_str(), expected);
    }
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        crawl(
            &Url::parse("https://imgbox.com/g/abc")?,
            &Options::default(),
            &token
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn profile_and_html_pagination() -> TestResult {
    let out = replay(
        "https://erome.com/user",
        &[
            ("GET /user q:page=2", r#"<a href="/a/B">"#),
            ("GET /user", r#"<a href="/a/A"></a><a href="/user?page=2">"#),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    let out = replay(
        "https://imx.to/g/album",
        &[
            ("GET /g/album q:page=2", r#"<a href="https://imx.to/i/b">"#),
            (
                "GET /g/album",
                r#"<a href="https://imx.to/i/a"><a href="/g/album?page=2" rel="next">"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].name.as_deref(), Some("b.jpg"));
    Ok(())
}
