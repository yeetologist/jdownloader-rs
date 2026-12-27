use super::*;
use crate::hostweb::fixture::Fixture;
use std::fs;

fn replay(raw: &str, routes: &str, bodies: &[&str], options: &Options) -> Result<Output> {
    let dir = tempfile::tempdir().map_err(|_| Error::Io)?;
    fs::write(dir.path().join("routes.txt"), routes).map_err(|_| Error::Io)?;
    for (i, body) in bodies.iter().enumerate() {
        fs::write(dir.path().join(i.to_string()), body).map_err(|_| Error::Io)?;
    }
    run(
        &absolute(raw)?,
        options,
        &CancelToken::default(),
        &Fixture::new(dir.path().to_owned()),
    )
}
fn single(raw: &str, b: &str) -> Result<Output> {
    let url = canonical(&absolute(raw)?).ok_or(Error::InvalidUrl)?;
    replay(
        raw,
        &format!("GET {} -> 200 text/html 0", url.path()),
        &[b],
        &Options::default(),
    )
}

#[test]
fn java_routes() -> Result<()> {
    let samples = [
        "https://ponselharian.com/abc-2",
        "https://besargaji.com/abc-2",
        "https://bahasteknologi.com/abc-2",
        "https://ukdevilz.com/watch/-1_2",
        "https://novids.com/watch/-1_2",
        "https://mat6tube.com/watch/-1_2",
        "https://noodlemagazine.com/watch/-1_2",
        "https://exporntoons.net/watch/-1_2",
        "https://blog.jav4you.com/2020/09/test/",
        "https://blogger.com/video.g?token=abc",
        "https://bluemediafiles.com/url-generator.php?url=abc",
        "https://boards.4chan.org/g/thread/123",
        "https://boards.4channel.org/g/thread/123",
        "https://burningseries.ac/serie/Test/1/2",
        "https://bs.to/serie/Test/1/2",
        "https://burningseries.co/serie/Test/1/2",
        "https://burningseries.sx/serie/Test/1/2",
        "https://burningseries.vc/serie/Test/1/2",
        "https://burningseries.cx/serie/Test/1/2",
        "https://burningseries.nz/serie/Test/1/2",
        "https://burningseries.se/serie/Test/1/2",
        "https://burning-series.io/serie/Test/1/2",
        "https://burningseries.tw/serie/Test/1/2",
        "https://bs.cine.to/serie/Test/1/2",
        "https://burning-series.fun/serie/Test/1/2",
        "https://bs-to.fun/serie/Test/1/2",
        "https://btcut.io/Ab3",
        "https://psa.btcut.io/Ab3",
        "https://byte.to/?id=1",
        "http://jdownloader.org/cnl/YWJj/",
        "https://ecard.cadooz.com/frontend/barcode.do?hndshk=01234567890123456789",
        "https://camhub.cc/videos/1/test/",
        "https://camshowdownload.com/en/video/test",
        "https://camvault.xyz/download/test-1.html",
        "https://camvault.to/download/test-1.html",
        "https://catcut.net/s/abc",
        "https://cclx.win/s/abc",
        "https://cd-vs.com/embed/ab-c",
        "https://ceskatelevize.cz/porady/a",
        "https://chauthanh.info/anime/view/test.html",
        "https://chip.de/bildergalerie/test_1.html",
        "https://chip.eu/bildergalerie/test_1.html",
        "https://chip.asia/bildergalerie/test_1.html",
        "https://civitai.com/models/1",
        "https://civitai.red/models/1",
        "https://classiccinemaonline.com/index.php/movie",
        "https://clicka.cc/abc",
        "https://clictune.com/Ab1",
        "https://mylinks.xyz/Ab1",
        "https://dlink4.com/Ab1",
        "https://dlink8.com/Ab1",
        "https://canna-power.to/cpuser/links.php?action=test&kat_id=1&fileid=2",
        "https://canna.to/cpuser/links.php?action=test&kat_id=1&fileid=2",
        "https://comunidadmontepinar.es/episodios/1x02",
        "https://container.cool/d/abc",
    ];
    assert_eq!(ALL_DOMAINS.len(), 55);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 55);
    for (host, raw) in ALL_DOMAINS.iter().zip(samples) {
        let u = absolute(raw)?;
        assert!(u.host_str().is_some_and(|h| on_domain(h, host)));
        assert!(is_container(&u), "{raw}");
        assert!(link_id(&u).is_some());
    }
    for raw in [
        "https://clicka.cc.evil.test/a",
        "https://blogger.com/video.g",
        "https://www.civitai.com/images/5",
        "https://camhub.cc/videos/x/slug/",
        "https://container.cool/d/abc/de",
        "https://chauthanh.info.bad.test/anime/view/a.html",
        "https://boards.4chan.org/g/thread/abc",
    ] {
        assert!(!is_container(&absolute(raw)?));
    }
    Ok(())
}

#[test]
fn java_cnl_vector() -> Result<()> {
    let jk = STANDARD.encode("function f(){return '00112233445566778899aabbccddeeff';}");
    let data = STANDARD.encode("bO8edOBzEfN/xCBOre0rIzNxfjYdBXSHIA1wXXSOCBi1xGz+60+0FhVJ8heqLpi5");
    let params = STANDARD.encode(format!("jk={jk}\r\ncrypted={data}"));
    for base in ["cnl://jdownloader.org/", "http://jdownloader.org/cnl/"] {
        let url = Url::parse(&format!("{base}{params}/")).map_err(|_| Error::InvalidUrl)?;
        let out = crawl(&url, &Options::default(), &CancelToken::default())?;
        assert_eq!(
            out.items.iter().map(|v| v.url.as_str()).collect::<Vec<_>>(),
            ["https://files.test/one", "https://files.test/two"]
        );
    }
    Ok(())
}

#[test]
fn api_models_and_pagination() -> Result<()> {
    let out = replay(
        "https://civitai.red/models/2/title?modelVersionId=7",
        "GET /api/v1/models/2 -> 200 application/json 0",
        &[
            r#"{"name":"Test","modelVersions":[{"id":1,"name":"old","files":[{}]},{"id":7,"name":"new","files":[{"name":"model.bin?token=test","sizeKB":2.5,"downloadUrl":"https://files.test/m"}],"images":[{"url":"https://files.test/42.jpg"}]}]}"#,
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("model.bin"));
    assert_eq!(out.items[0].size, Some(2048));
    assert_eq!(out.items[0].subdir.as_deref(), Some("Test - new"));
    assert_eq!(out.items[1].url.as_str(), "https://civitai.com/images/42");
    let out = replay(
        "https://civitai.com/user/test",
        "GET /api/v1/images q:username=test q:nsfw=X q:limit=50 -> 200 application/json 0\nGET /api/v1/images q:cursor=A -> 200 application/json 1",
        &[
            r#"{"items":[{"id":1,"url":"https://files.test/a.png"}],"metadata":{"nextPage":"/api/v1/images?cursor=A"}}"#,
            r#"{"items":[{"id":1,"url":"https://files.test/a.png"},{"id":2,"url":"https://files.test/b.mp4"}]}"#,
        ],
        &Options {
            max_pages: 2,
            ..Options::default()
        },
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].name.as_deref(), Some("b.mp4"));
    Ok(())
}

#[test]
fn thread_and_board() -> Result<()> {
    let board = replay(
        "https://boards.4chan.org/g/",
        "GET /g/threads.json -> 200 application/json 0",
        &[r#"[{"page":1,"threads":[{"no":5}]},{"page":2,"threads":[{"no":6}]}]"#],
        &Options::default(),
    )?;
    assert_eq!(board.items.len(), 1);
    assert_eq!(
        board.items[0].url.as_str(),
        "https://boards.4channel.org/g/thread/5"
    );
    let thread = replay(
        board.items[0].url.as_str(),
        "GET /boards.json -> 200 application/json 0\nGET /g/thread/5.json -> 200 application/json 1",
        &[
            r#"{"boards":[{"board":"g","title":"Tech"}]}"#,
            r#"{"posts":[{},{"md5":"test","tim":123,"ext":".jpg","filename":"pic","fsize":234}]}"#,
        ],
        &Options::default(),
    )?;
    assert_eq!(thread.package.as_deref(), Some("4chan.org - Tech - 5"));
    assert_eq!(thread.items[0].name.as_deref(), Some("pic.jpg"));
    assert_eq!(thread.items[0].size, Some(234));
    assert_eq!(thread.items[0].url.as_str(), "https://i.4cdn.org/g/123.jpg");
    Ok(())
}

#[test]
fn gallery_and_embeds() -> Result<()> {
    let out = single(
        "https://chip.de/bildergalerie/a_9.html",
        r#"<script type="application/ld+json">{"@type":"NewsArticle","headline":"Bildergalerie: A &amp; B","image":[{"url":"https://files.test/a.png?x=1"},{"url":"https://files.test/a.png?x=2"},{"url":"https://files.test/b"}]}</script>"#,
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].name.as_deref(), Some("A & B_002.jpg"));
    let out = single(
        "https://blogger.com/video.g?token=abc",
        r#"var VIDEO_CONFIG = {"iframe_id":"clip","streams":[{"format_id":18,"play_url":"https://files.test/play?a=1\u0026b=2"},{"format_id":"22","play_url":"https://files.test/b"}]};"#,
    )?;
    assert_eq!(out.items[0].url.query(), Some("a=1&b=2"));
    assert_eq!(out.items[1].name.as_deref(), Some("clip_22.mp4"));
    let url = "https://emb.cd-vs.com/embed/aa-bb";
    let out = replay(
        url,
        "GET /api/get-video q:id=aa-bb q:counter=0 -> 200 application/json 0",
        &[r#"{"urls":["https://files.test/a.m3u8"],"url":"https://files.test/b"}"#],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].referer.as_ref().map(Url::as_str), Some(url));
    assert_eq!(out.items[1].referer, None);
    Ok(())
}

#[test]
fn html_pages() -> Result<()> {
    for (raw, body, expected) in [
        (
            "https://container.cool/d/abc",
            r#"<form action="https://files.test/post"><input name="op" value="download1"><input value="abc123456789" name="id"></form>"#,
            "https://files.test/abc123456789",
        ),
        (
            "https://byte.to/?id=9",
            "/widgets/button.php?abc%3D",
            "https://byte.to/go.php?hash=abc=",
        ),
        (
            "https://camhub.cc/videos/7/clip/",
            "https://camhub.world/embed/23",
            "https://camhub.world/embed/23",
        ),
        (
            "https://camshowdownload.com/video/a",
            r#"<a href="/dl/12">"#,
            "https://camshowdownload.com/dl/12",
        ),
        (
            "https://camvault.to/download/show-1.html",
            r#"<input name="videoToken" type="hidden" value="abc">"#,
            "https://camvault.to/download/show-1.html",
        ),
        (
            "https://catcut.net/s/abc",
            r#"<span id="noCaptchaBlock"><a href="https://files.test/x">"#,
            "https://files.test/x",
        ),
        (
            "https://dlink4.com/abc",
            r#"<a href="/redirect/?url=https://files.test/x">"#,
            "https://files.test/x",
        ),
        (
            "https://chauthanh.info/anime/view/clip.html",
            r#"<tr><td><a href="/download/1/a.mp4.html">"#,
            "https://chauthanh.info/download/eri/1/a.mp4.html",
        ),
        (
            "https://classiccinemaonline.com/index.php/test",
            r#"<iframe src="//files.test/a">"#,
            "https://files.test/a",
        ),
        (
            "https://blog.jav4you.com/2020/01/test/",
            r#"<br><a href="http://files.test/item">"#,
            "http://files.test/item",
        ),
        (
            "https://bs.to/serie/a/2/test",
            r#"<table class="episodes"><a href="serie/a/2/test/de/host"></table>"#,
            "https://burningseries.ac/serie/a/2/test/de/host",
        ),
        (
            "https://canna.to/links.php?action=test&kat_id=1&fileid=2",
            r#"<a target="_blank" href="https://files.test/x">"#,
            "https://files.test/x",
        ),
        (
            "https://ecard.cadooz.com/frontend/barcode.do?hndshk=01234567890123456789",
            r#"<div class="ecard-item"><h3 class="ecard-header-title">Shop</h3><span>Wert:</span> 10,00<a href="https://files.test/pdf" title="Hier PDF anzeigen">--></div>"#,
            "https://files.test/pdf",
        ),
    ] {
        let out = single(raw, body)?;
        assert_eq!(out.items[0].url.as_str(), expected, "{raw}");
    }
    Ok(())
}

#[test]
fn restrictions_and_bounds() -> Result<()> {
    for (b, error) in [
        ("Rate limit reached", Error::RateLimited(None)),
        ("login required", Error::AccountRequired),
        ("g-recaptcha", Error::CaptchaRequired),
        ("password required", Error::PasswordRequired),
        (">The link has been removed", Error::NotFound),
    ] {
        assert_eq!(single("https://clictune.com/123", b), Err(error));
    }
    let out = replay(
        "https://camshowdownload.com/video/test",
        "GET /video/test -> 200 text/html 0",
        &[r#""/dl/1" "/dl/2""#],
        &Options {
            max_items: 1,
            ..Options::default()
        },
    )?;
    assert_eq!(out.items.len(), 1);
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(
            &absolute("https://clicka.cc/test")?,
            &Options::default(),
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn redirects_and_forms() -> Result<()> {
    for (url, routes, bodies) in [
        (
            "https://clicka.cc/a",
            "GET /a -> 302 text/html redirect:https://files.test/f",
            vec![],
        ),
        (
            "https://bluemediafiles.com/url-generator.php?url=a",
            "GET /url-generator.php -> 200 text/html 0\nGET /get-url.php q:url=10 -> 302 text/html redirect:https://files.test/f",
            vec![r#"Goroi_n_Create_Button("012345678901")"#],
        ),
        (
            "https://btcut.io/A",
            "GET /A -> 200 text/html 0\nPOST /go q:code=A -> 200 application/json 1",
            vec![
                r#"<form id="go-link" method="post" action="/go"><input name="code" value="A"></form>"#,
                r#"{"url":"https://files.test/f"}"#,
            ],
        ),
        (
            "https://besargaji.com/A",
            "GET /A -> 200 text/html 0\nPOST /api/v1/session -> 200 application/json 1\nPOST /api/v1/verify -> 200 application/json 2\nPOST /api/v1/go -> 200 application/json 3",
            vec![
                "",
                r#"{"step":1,"captcha":false}"#,
                r#"{"message":"ok"}"#,
                r#"{"url":"https://files.test/f"}"#,
            ],
        ),
    ] {
        let out = replay(url, routes, &bodies, &Options::default())?;
        assert_eq!(out.items[0].url.as_str(), "https://files.test/f");
    }
    Ok(())
}

#[test]
fn broadcast_and_playlist() -> Result<()> {
    let out = replay(
        "https://www.ceskatelevize.cz/porady/clip/123456789012/",
        "GET /video/v1/playlist-vod/v1/stream-data/media/external/123456789012 q:canPlayDrm=false -> 200 application/json 0\nGET /master.m3u8 -> 200 text/plain 1",
        &[
            r#"{"title":"Part:1","streams":[{"url":"https://cdn.ceskatelevize.cz/master.m3u8","subtitles":[{"files":[{"format":"vtt","url":"https://files.test/sub.vtt"}]}]}]}"#,
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=900000\nlow.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=6272000\nhigh.m3u8",
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("Part-1.cs.vtt"));
    assert_eq!(out.items[1].name.as_deref(), Some("Part-1_hls_1080p.mp4"));
    let out = replay(
        "https://comunidadmontepinar.es/episodios/1x02",
        "GET /episodios/1x02 -> 200 text/html 0\nGET /m3u8/t1/a/nuevo.html -> 200 text/html 1",
        &[
            "https://comunidadmontepinar.es/m3u8/t1/a/nuevo.html",
            r#"<source src="https://files.test/a" type='video/mp4' label='720p'/><track kind="captions" src="a.vtt" srclang="es">"#,
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].url.path(), "/m3u8/t1/a/a.vtt");
    let out = replay(
        "https://mat6tube.com/watch/-1_2",
        "GET /watch/-1_2 -> 200 text/html 0\nGET /player/abc -> 200 application/json 1",
        &[
            "<title>Clip</title>https://mat6tube.com/player/abc?m=aa",
            r#"{"sources":[{"type":"mp4","file":"https://files.test/720p.mp4"}]}"#,
        ],
        &Options::default(),
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("Clip_720.mp4"));
    Ok(())
}
