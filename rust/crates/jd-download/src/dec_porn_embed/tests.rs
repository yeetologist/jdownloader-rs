use super::*;
type Check = Result<(), Box<dyn std::error::Error>>;
#[test]
fn java_annotations() -> Check {
    let cases = [
        ("amateurmasturbations.com", "/12/title/"),
        ("badjojo.com", "/12/title/"),
        ("boobinspector.com", "/videos/12"),
        ("boysfood.com", "/free-porn-videos/12/title"),
        ("burningcamel.com", "/video/title/12"),
        ("burningcamel.com", "/2025/02/03/slug/"),
        ("camvideos.org", "/videos/12/title/"),
        ("caminspector.net", "/videos/12/title/"),
        ("camseek.tv", "/videos/12/title"),
        ("camwhores.tv", "/videos/private/title/"),
        ("cliphunter.com", "/videos/12/title"),
        ("crazyporn.xxx", "/videos/12/title/"),
        ("definebabe.com", "/video/abc/title/"),
        ("donkparty.com", "/videos/12/title"),
        ("ero-video.net", "/movie/?mcd=abc"),
        ("fapbox.com", "/videos/12/title"),
        ("freeviewmovies.com", "/video/12/title"),
        ("frprn.com", "/embed/12/"),
        ("fullporner.com", "/watch/1234567890abcdef12345678"),
        ("hqporner.com", "/hdporn/12-title.html"),
        ("hqpornerpro.com", "/title"),
        ("kamababax.com", "/some-title/"),
        ("nudespree.com", "/videos/12/title/"),
        ("pornado.co", "/video?id=phabc"),
        ("tubesafari.com", "/video?id=phabc"),
        ("pornozavr.net", "/video-12-title.html"),
        ("pornvideost.com", "/video/title"),
        ("pornzog.com", "/video/12"),
        ("privaterecords.life", "/videos/12-title.html"),
        ("rasha-porno.cc", "/video/12/"),
        ("rule34collection.com", "/some-title/"),
        ("sex.com", "/video/12"),
        ("sex.com", "/en/shorts/creator/user/video/my-title"),
        ("smutr.com", "/v/12/"),
        ("pornrabbit.com", "/video/title-12.html"),
        ("stileproject.com", "/video/title-12.html"),
        ("pornsteep.com", "/video/title-12.html"),
        ("vidxporn.com", "/video/title-12.html"),
        ("pornziz.com", "/video/title-12.html"),
        ("xnhub.com", "/video/title-12.html"),
        ("watchfree.com", "/video/title-12.html"),
        ("wild-pornstars.com", "/videos/12/title/"),
        ("xxxbunker.com", "/some_title"),
    ];
    assert_eq!(ALL_DOMAINS.len(), 184);
    let mut seen = std::collections::HashSet::new();
    for domain in ALL_DOMAINS {
        assert!(seen.insert(domain));
        let host = primary(domain).ok_or(Error::InvalidUrl)?;
        for (_, path) in cases.iter().filter(|(s, _)| *s == host) {
            let url = Url::parse(&format!("https://{domain}{path}"))?;
            assert_eq!(site_host(&url), Some(host), "{url}");
            assert!(link_id(&url).is_some());
            assert!(!is_container(&url.join("/")?));
        }
    }
    Ok(())
}

fn replay(input: &str, routes: &[(&str, u16, &str)]) -> Result<Output, Error> {
    use std::fmt::Write;
    let dir = tempfile::tempdir().map_err(|_| Error::Io)?;
    let mut table = String::new();
    for (i, (path, status, body)) in routes.iter().enumerate() {
        let file = if body.starts_with("redirect:") {
            (*body).to_owned()
        } else {
            let key = format!("page{i}");
            std::fs::write(dir.path().join(&key), body).map_err(|_| Error::Io)?;
            key
        };
        let mime = if body.starts_with("#EXTM3U") {
            "application/vnd.apple.mpegurl"
        } else {
            "text/html"
        };
        writeln!(table, "GET {path} -> {status} {mime} {file}").map_err(|_| Error::Io)?;
    }
    std::fs::write(dir.path().join("routes.txt"), table).map_err(|_| Error::Io)?;
    let fixture = crate::hostweb::fixture::Fixture::new(dir.path().to_owned());
    run(
        &Url::parse(input).map_err(|_| Error::InvalidUrl)?,
        &Options::default(),
        &CancelToken::default(),
        &fixture,
    )
}

#[test]
fn boundaries_and_dead_domains() -> Check {
    for raw in [
        "https://camwhores.tv.example/videos/1/a/",
        "https://user@sex.com/pin/1/",
        "https://kamababa.com/categories/",
        "https://xxxbunker.com/player",
        "http://rule34collection.com/actor",
        "https://camseek.tv:8443/videos/1/test",
        "https://sex.com/shorts/user",
    ] {
        assert!(!is_container(&Url::parse(raw)?), "{raw}");
    }
    for (input, host) in [
        ("camelstyle.net/video/test", "burningcamel.com"),
        ("camwhores.org/videos/12/test/", "camwhores.tv"),
        ("webcamvau.com/videos/12-test.html", "privaterecords.life"),
    ] {
        let url =
            canonical(&Url::parse(&format!("http://{input}#abc"))?).ok_or(Error::InvalidUrl)?;
        assert_eq!(url.host_str(), Some(host));
        assert_eq!(url.scheme(), "https");
        assert!(url.fragment().is_none());
    }
    Ok(())
}

#[test]
fn embeds_before_sources_and_self_links() -> Check {
    let input = "https://caminspector.net/videos/12/title/";
    let result = replay(
        input,
        &[(
            "/videos/12/title/",
            200,
            r#"<a href="/videos/13/other/">Related</a><iframe src="//www.pornhub.com/embed/ph1234"></iframe><embed src="https://www.pornhub.com/embed/ph1234"><script>player_url:"https:\/\/www.xvideos.com\/embedframe\/234"</script><source src="https://cdn.example/no.mp4">"#,
        )],
    )?;
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].url.path(), "/embed/ph1234");
    assert_eq!(result.items[1].url.path(), "/embedframe/234");
    assert_eq!(result.items[0].referer, Some(Url::parse(input)?));
    let direct = replay(
        input,
        &[(
            "/videos/12/title/",
            200,
            "<source src='/files/a.mp4?x=1&amp;y=2'>",
        )],
    )?;
    assert_eq!(direct.items[0].url.query(), Some("x=1&y=2"));
    assert_eq!(direct.items[0].name.as_deref(), Some("title.mp4"));
    Ok(())
}

#[test]
fn offline_empty_and_selfhosted() -> Check {
    for (host, path, status, body, expected) in [
        ("boobinspector.com", "/videos/1", 410, "", Error::NotFound),
        ("sex.com", "/pin/1/", 502, "", Error::NotFound),
        (
            "camwhores.tv",
            "/videos/1/test/",
            200,
            "> 404 / Page not found",
            Error::NotFound,
        ),
        ("kamababa.com", "/test/", 200, "", Error::NotFound),
        ("crazyporn.xxx", "/videos/1/test/", 200, "", Error::NotFound),
        (
            "smutr.com",
            "/v/1/",
            200,
            ">This video has been removed",
            Error::NotFound,
        ),
        ("pornzog.com", "/video/1", 200, "", Error::Empty),
        (
            "watchfree.com",
            "/video/test-1.html",
            404,
            "",
            Error::NotFound,
        ),
    ] {
        assert_eq!(
            replay(&format!("https://{host}{path}"), &[(path, status, body)]),
            Err(expected),
            "{host}"
        );
    }
    for (host, path, body, name) in [
        (
            "camwhores.tv",
            "/videos/private/test/",
            ">This video is a private video uploaded video_title: 'A &amp; B'",
            "A & B.mp4",
        ),
        (
            "definebabes.com",
            "/video/abc/my-title/",
            "video_id=1 <div id=\"sp\"><b>Title</b><iframe src='//xvideos.com/embedframe/123'>",
            "Title.mp4",
        ),
        (
            "pornrabbit.com",
            "/video/my-title-12.html",
            "<iframe src='/embed/12'>",
            "my title.mp4",
        ),
        ("camvideos.org", "/videos/12/my-title/", "", "my-title.mp4"),
    ] {
        let result = replay(&format!("https://{host}{path}"), &[(path, 200, body)])?;
        assert_eq!(result.items[0].name.as_deref(), Some(name));
        assert_eq!(result.items[0].url.path(), path);
    }
    Ok(())
}

#[test]
fn redirects_and_special_links() -> Check {
    let moved = replay(
        "https://amateurmasturbations.com/1/demo/",
        &[("/1/demo/", 302, "redirect:https://external.example/video")],
    )?;
    assert_eq!(moved.items[0].url.host_str(), Some("external.example"));
    let quick = replay("https://pornado.co/video?id=phab12", &[])?;
    assert_eq!(
        quick.items[0].url.as_str(),
        "https://www.pornhub.com/embed/phab12"
    );
    let source = replay(
        "https://badjojo.com/1/demo/",
        &[(
            "/1/demo/",
            200,
            r#"<h4>Source</h4><a href="/out?url=https%3A%2F%2Fexample.com%2Fmovie">"#,
        )],
    )?;
    assert_eq!(source.items[0].url.as_str(), "https://example.com/movie");
    let premium = replay(
        "https://smutr.com/v/1/",
        &[(
            "/v/1/",
            200,
            "<iframe src='//xvideos.com/embedframe/12'> https://embed.clips4sale.com/clip/12",
        )],
    )?;
    assert_eq!(premium.items.len(), 1);
    assert_eq!(premium.items[0].url.path(), "/clip/12");
    Ok(())
}

#[test]
fn nested_players_and_quality() -> Check {
    let hq = replay(
        "https://hqporner.com/hdporn/12-abc.html",
        &[
            (
                "/hdporn/12-abc.html",
                200,
                r#"<a href="/actress/test">A</a><h1 class="main-h1">Title</h1><iframe src="/player/video.php?id=abc">"#,
            ),
            (
                "/player/video.php q:id=abc",
                200,
                "<source data-fluid-hd src='https://cdn.example/1080.mp4'><source data-fluid-hd src='https://cdn.example/720.mp4'>",
            ),
        ],
    )?;
    assert_eq!(hq.items[0].name.as_deref(), Some("A - Title.mp4"));
    assert_eq!(hq.items[0].url.path(), "/1080.mp4");
    let ero = replay(
        "https://ero-video.net/movie/?mcd=abc",
        &[
            (
                "/movie/",
                200,
                "<title>Watch Test</title>window.NMA.video.url = '/movie/hls/test';",
            ),
            (
                "/movie/hls/test",
                200,
                "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=300\nhigh.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=100\nlow.m3u8",
            ),
        ],
    )?;
    assert_eq!(ero.items[0].url.path(), "/movie/hls/high.m3u8");
    assert_eq!(ero.items[0].name.as_deref(), Some("Test.mp4"));
    Ok(())
}

#[test]
fn shorts_and_pins() -> Check {
    let input = "https://sex.com/en/shorts/creator/demo/video/a-b";
    let path = "/en/shorts/creator/demo/video/a-b";
    let api = "/api/media/getMedia q:relativeUrl=demo/video/a-b";
    let result = replay(
        input,
        &[
            (path, 200, ""),
            (
                api,
                200,
                r#"{"media":{"sources":[{"fullPath":"https://cdn.example/blurred.mp4"},{"fullPath":"https://cdn.example/full.mp4"}]}}"#,
            ),
        ],
    )?;
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].name.as_deref(), Some("a b.mp4"));
    assert_eq!(result.items[0].referer, Some(Url::parse(input)?));
    assert_eq!(
        replay(
            input,
            &[
                (path, 200, ""),
                (api, 200, r#"{"media":{"subscriptionRequired":true}}"#)
            ]
        ),
        Err(Error::AccountRequired)
    );
    let pins = replay(
        "https://sex.com/user/demo/album/",
        &[
            (
                "/user/demo/album/ q:page=2",
                200,
                "<a href='/pin/1/'><a href='/en/pics/2'>",
            ),
            (
                "/user/demo/album/",
                200,
                "<a href='/pin/1/'><a rel='next' href='?page=2'>",
            ),
        ],
    )?;
    assert_eq!(pins.items.len(), 2);
    let image = replay(
        "https://sex.com/pin/1/",
        &[(
            "/pin/1/",
            200,
            "<title>Test | Sex Videos and Pictures | Sex.com</title><img class='pin-carousel-image' src='https://cdn.example/file.jpg'>",
        )],
    )?;
    assert_eq!(image.items[0].name.as_deref(), Some("Test.jpg"));
    let movie = replay(
        "https://sex.com/video/1",
        &[
            ("/video/1", 200, "<iframe src='/video/embed/1'>"),
            (
                "/video/embed/1",
                200,
                "<title>Test | Sex.com</title>file: '/video/stream/1'",
            ),
        ],
    )?;
    assert_eq!(movie.items[0].name.as_deref(), Some("Test.mp4"));
    Ok(())
}

#[test]
fn limits_and_cancel() -> Check {
    let input = Url::parse("https://sex.com/user/test/photos/")?;
    let temp = tempfile::tempdir()?;
    std::fs::write(
        temp.path().join("routes.txt"),
        "GET /user/test/photos/ -> 200 text/html page",
    )?;
    std::fs::write(
        temp.path().join("page"),
        "<a href='/pin/1/'><a href='/pin/2/'><a rel='next' href='?page=2'>",
    )?;
    let fixture = crate::hostweb::fixture::Fixture::new(temp.path().to_owned());
    let options = Options {
        max_pages: 1,
        max_items: 1,
        ..Options::default()
    };
    let cancel = CancelToken::default();
    let output = run(&input, &options, &cancel, &fixture)?;
    assert_eq!(output.items.len(), 1);
    cancel.cancel();
    assert_eq!(
        run(&input, &options, &cancel, &fixture),
        Err(Error::Cancelled)
    );
    assert_eq!(fixture.log.lock().map_err(|_| Error::Io)?.len(), 1);
    Ok(())
}
