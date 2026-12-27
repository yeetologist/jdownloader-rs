use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "http://otaku-attitude.net/launch-download-2-5-ddl-1.html",
    "https://otaku-attitude.net/my-show.html",
    "https://forum.otaku-attitude.net/video/view/my-show/?vid=1",
    "https://otrkeyfinder.com/de/go-to-mirror?otrkey=test",
    "https://parisanime.com/video/Ab",
    "https://joinpeertube.org/c/test/videos",
    "https://pietsmiet.de/videos/17",
    "https://playeur.com/v/one",
    "https://www.pluralsight.com/library/courses/demo",
    "https://pony.fm/albums/3-music",
    "https://porn3dx.com/post/11/test",
    "https://xxx-blog.to/article",
    "https://porn.com/videos/embed/demo-123",
    "https://porncomix.info/gallery/demo/",
    "https://ilikecomix.io/comic/book/part/",
    "https://porncomixone.net/comic/book",
    "https://pornroleplay.org/1-test.html",
    "https://porncomixinfo.com/chapter/book/part/",
    "https://site-ma.touchmywife.com/gallery/12",
    "https://prettynubiles.com/galleries/my-set.html",
    "https://primewire.tf/links/gos/demo",
    "https://prialepaste.com/f.php#abc+/=",
    "https://prnt.sc/abc",
    "https://xml.maases.com/audio/1.json",
    "https://sat1.at/show",
];

#[test]
fn java_patterns() -> Result<()> {
    let aliases = [
        "https://porn4k.to/article",
        "https://bestporncomix.com/gallery/demo/",
        "https://porncomix.online/gallery/demo/",
        "https://comixzilla.com/comic/book/part/",
        "https://porncomix.online/comic/book/part/",
        "https://gedecomix.com/chapter/book/part/",
        "https://binalbro.com/chapter/book/part/",
        "https://porncomixinfo.net/chapter/book/part/",
        "https://anonymizer.link/f.php#abc+/=",
        "https://primewire.mov/links/gos/demo",
        "https://primewire.nexus/links/gos/demo",
        "https://primewire.zip/links/gos/demo",
        "https://primewire.si/links/gos/demo",
    ];
    for raw in CASES.iter().chain(&aliases) {
        let u = url(raw)?;
        assert!(is_container(&u), "{raw}");
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(v.scheme(), "https");
        assert_eq!(canonical(&v).as_ref(), Some(&v));
        assert_eq!(link_id(&u), Some(v.to_string()));
        assert_eq!(u.fragment(), v.fragment());
    }
    for (i, domain) in [
        (11, "porn4k.to"),
        (13, "bestporncomix.com"),
        (14, "porncomix.online"),
        (17, "gedecomix.com"),
    ] {
        assert_eq!(
            canonical(&url(CASES[i])?)
                .and_then(|u| u.host_str().map(String::from))
                .as_deref(),
            Some(domain)
        );
    }
    for raw in [
        "https://prnt.sc/gallery2",
        "https://prnt.sc/manifest",
        "https://prnt.sc/mailto",
        "https://prnt.sc.fake/abc",
        "https://fake.prnt.sc/abc",
        "https://prnt.sc:9999/abc",
        "https://user@prnt.sc/abc",
        "ftp://prnt.sc/abc",
        "https://porn4k.to/wp-content",
        "https://example.com/a/me/videos",
        "https://joinpeertube.org/w/abc",
        "https://porncomix.info/comic/foo/bar",
        "https://site-ma.brazzers.com/video/9",
        "https://pluralsight.com/courses/demo",
        "https://promodj.com/top100",
        "https://prialepaste.com/f.php",
        "https://7tvdecrypted.de/1",
    ] {
        let u = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
        assert_eq!(site_host(&u), None, "{raw}");
        assert_eq!(link_id(&u), None);
    }
    Ok(())
}

#[test]
fn domain_lists() -> Result<()> {
    assert_eq!(ALL_DOMAINS.len(), 2157);
    assert_eq!(
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len(),
        ALL_DOMAINS.len()
    );
    for &d in ALL_DOMAINS {
        assert_eq!(routes::domain(d), Some(d));
        let path = if PEER.binary_search(&d).is_ok() {
            "/a/example/videos"
        } else if PORTAL.contains(&d) {
            "/scene/1"
        } else if TV.contains(&d) {
            "/show"
        } else if d.starts_with("xml.") {
            "/audio/1.json"
        } else if d == "pdj.cc" {
            "/abc"
        } else if DJ.contains(&d) {
            "/tracks/123"
        } else if d.starts_with("primewire.") {
            "/links/gos/1"
        } else {
            continue;
        };
        assert_eq!(site_host(&url(&format!("https://{d}{path}"))?), Some(d));
    }
    Ok(())
}

fn check(raw: &str) -> Result<Output> {
    let result = crawl(&url(raw)?, &Options::default(), &CancelToken::default());
    if let Err(e) = result {
        eprintln!("{raw} returned {e}");
    }
    result
}

#[test]
fn local() -> Result<()> {
    let u = url(CASES[0])?;
    let cancel = CancelToken::default();
    assert_eq!(
        crawl(
            &u,
            &Options {
                max_items: 0,
                ..Options::default()
            },
            &cancel
        ),
        Err(Error::Empty)
    );
    cancel.cancel();
    assert_eq!(
        crawl(&u, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    assert_eq!(check(CASES[18]), Err(Error::AccountRequired));
    assert_eq!(
        check("https://brazzers.com/scene/1"),
        Err(Error::Unsupported)
    );
    let raw = STANDARD.encode("https://cdn.test/demo");
    assert_eq!(
        check(&format!("https://porn.com/out/a/go/{raw}/"))?.items[0]
            .url
            .as_str(),
        "https://cdn.test/demo"
    );
    assert_eq!(
        check("https://promodj.com/source/1/a.wav")?.items[0]
            .url
            .path(),
        "/source/1/a.wav"
    );
    Ok(())
}

fn fixture(path: &str, body: &str, headers: &str) -> (u16, &'static str) {
    match path {
        "/my-show.html" => (
            200,
            r#"<span class="fiche_id">5</span><h1 itemprop="name">Series<a><tr class="download cell_impaire bonus" id="9"><td class="cell cell_bonus">Sub_9.srt</td><td class="cell cell_bonus">2 Mo</td></tr><tr class="download" id="1"><td class="cell">1280×720px</td></tr>"#,
        ),
        "/video/view/my-show/?vid=1" => (
            200,
            r#"<a href="?vid=2"><a href="?vid=1"><source src="https://cdn.test/a.mp4">"#,
        ),
        "/video/view/my-show/?vid=3" => (200, r#"<a href="?vid=4"><source src="/c.mp4">"#),
        "/video/view/my-show/?vid=2" => (200, r#"<source src="/b.mp4">"#),
        "/de/go-to-mirror?otrkey=test" => (302, "https://cdn.test/file"),
        "/en/go-to-mirror?otrkey=file" => (
            200,
            r#"<a id="mirror-link" href="https://cdn.test/mirror">"#,
        ),
        "/video/Ab"
            if headers.contains("x-requested-with: xmlhttprequest")
                && headers.contains("referer: https://parisanime.com/video/ab") =>
        {
            (200, "data-url='//cdn.test/episode'")
        }
        "/api/v1/video-channels/test" => (200, "{}"),
        "/api/v1/video-channels/test/videos?start=0&count=0&sort=-publishedAt" => {
            (200, r#"{"total":26}"#)
        }
        "/api/v1/video-channels/test/videos?start=25&count=25&sort=-publishedAt&skipCount=true&nsfw=both" => {
            (
                200,
                r#"{"data":[{"embedPath":"/videos/embed/end","name":"Last","createdAt":"2025-01-01","account":{"name":"Guest"}}]}"#,
            )
        }
        "/videos/17" => (200, r#"{"v":"dGVzdA=="}"#),
        "/api/v1/videos/17?include[]=playlist" if headers.contains("x-origin-integrity: test") => {
            (200, r#"{"video":{"slug":"demo"}}"#)
        }
        "/api/v1/utility/player?video=17&preset=quality"
            if headers.contains("x-origin-integrity: test") =>
        {
            (
                200,
                r#"{"options":{"tracks":[{"full_title":"Demo","sources":{"hls":{"src":"https://cdn.test/video.m3u8"}}}]}}"#,
            )
        }
        "/v1/videos/one" => (
            402,
            r#"{"object":"video","video_status":"done","title":"Test","cover_image_url":"https://cdn.test/c.jpg","preview_image_url":"https://cdn.test/p.jpg","rental":{"tier":1}}"#,
        ),
        "/v1/videos/two" => (
            200,
            r#"{"object":"video","video_status":"done","title":"Free","videos":{"hd":"https://cdn.test/a.mp4"},"audio":{"a":"https://cdn.test/a.mp3"}}"#,
        ),
        "/ilx/course-builder/api/graphql"
            if body.contains("videoCourse(courseId:\\\"demo\\\")") =>
        {
            (
                200,
                r#"{"data":{"videoCourse":{"title":"Course","modules":[{"title":"Module","clips":[{"type":"clip","clipId":"aa","title":"Video"},{"type":"link","url":"https://cdn.test/f.pdf"}]}]}}}"#,
            )
        }
        "/api/web/albums/3" => (
            200,
            r#"{"album":{"title":"Album","track_count":1,"tracks":[{"title":"Song","streams":{"mp3":"https://cdn.test/s.mp3"},"covers":{"original":"https://cdn.test/s.jpg"}}],"covers":{"original":"https://cdn.test/a.png"}}}"#,
        ),
        "/api/web/playlists/1" => (200, r#"{"track_count":0}"#),
        "/api/web/tracks/2?log=true" => (
            200,
            r#"{"track":{"title":"Solo","streams":{"mp3":"https://cdn.test/solo.mp3"}}}"#,
        ),
        _ => html(path),
    }
}
fn html(path: &str) -> (u16, &'static str) {
    match path {
        "/post/11/test" => (
            200,
            r#"/post/11/test <script type="application/ld+json">{"hasPart":[{"contentUrl":"https://cdn.test/a.webp"}]}</script>"#,
        ),
        "/post/12" => (
            200,
            r#"<iframe src="https://iframe.mediadelivery.net/embed/1/test"></iframe>"#,
        ),
        "/article" => (
            200,
            r#"<title>Test - Porn4k.to</title><div class="entry"><a href="http://xxx-blog.to/download/?https://cdn.test/archive"></article>"#,
        ),
        "/videos/demo-123" => (
            200,
            r#"<title>Demo - PORN.COM</title> "hd",url:"https://cdn.test/demo.mp4""#,
        ),
        "/gallery/demo/" => (
            200,
            r#"<title>Gallery - | 18+ Porn Comics</title><a data-pswp-src="https://cdn.test/g.jpg">"#,
        ),
        "/comic/book/part/" => (200, r#"<img id="image-1" src="https://cdn.test/part.jpg">"#),
        "/comic/book" => (200, r#"<img src="/gallery/i.jpg">"#),
        "/1-test.html" => (200, "var dle_skin = 'demo'"),
        "/chapter/book/part/" => (
            200,
            r#"<title>Part - Porn Comics</title><img id="image-1" src="https://cdn.test/01.jpg"><img id="image-1" data-src="https://cdn.test/page---(1).jpg"><img src="/cover.webp">"#,
        ),
        "/porncomic/book/" => (
            200,
            r#"<a href="/chapter/book/part/"><a href="/chapter/other/part/">"#,
        ),
        "/galleries/my-set.html" => (200, r#"<div class="item" data-src="/pics/1.jpg">"#),
        "/links/gos/demo" => (302, "https://cdn.test/watch"),
        "/links/gos/blocked" => (200, "challenge"),
        "/f.php" => (
            200,
            r#"var url_redir = "https://prialepaste.com/redirect?q=""#,
        ),
        "/redirect?q=abc%2B%2F%3D" => (302, "https://cdn.test/paste"),
        "/p/ABCDEFGH" => (
            200,
            r#"<table><a href="https://cdn.test/1"><a href="https://cdn.test/1"></table>"#,
        ),
        "/abc" => (
            200,
            r#"<meta name="twitter:image:src" content="https://cdn.test/pic.png">"#,
        ),
        "/gone" => (200, "/img/0_173a7b_211be8ff.png"),
        "/audio/1.json" => (
            200,
            r#"{"playlist":{"item":[{"play":{"@download_url":"https://cdn.test/song.mp3"}}]}}"#,
        ),
        "/foto/1" => (
            200,
            "{ fotoID: 7, originalURL: 'https://cdn.test/labeled/pic.jpg', title: 'Album', }",
        ),
        "/tracks/2" => (
            200,
            r#"<a id="download_flasher" href="https://promodj.com/download/2/a.mp3"><a href="https://promodj.com/source/2/a.wav">"#,
        ),
        "/show" => (
            200,
            r#"og:published_time var contentResources = [{"contentType":"full","id":1,"title":"Title"}];"#,
        ),
        "/denied" => (403, ""),
        "/locked" => (200, "password_required"),
        "/slow" => (429, ""),
        _ => (404, ""),
    }
}
fn respond(stream: &mut TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(&mut *stream);
    let mut req = String::new();
    reader.read_line(&mut req)?;
    let path = req
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| io::Error::other("path"))?;
    let mut len = 0;
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        headers.push_str(&line.to_ascii_lowercase());
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().map_err(io::Error::other)?;
        }
    }
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let (status, body) = fixture(path, &String::from_utf8_lossy(&data), &headers);
    let first_page;
    let (status, body) = if path
        == "/api/v1/video-channels/test/videos?start=0&count=25&sort=-publishedAt&skipCount=true&nsfw=both"
    {
        let data: Vec<_> = (0..25)
            .map(|i| serde_json::json!({"url":format!("https://joinpeertube.org/w/{i}")}))
            .collect();
        first_page = serde_json::json!({"data":data}).to_string();
        (200, first_page.as_str())
    } else {
        (status, body)
    };
    let location = if status == 302 {
        format!("Location: {body}\r\n")
    } else {
        String::new()
    };
    write!(
        stream,
        "HTTP/1.1 {status} Test\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn loopback() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("JD_PACK_11_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        api_cases()?;
        html_cases()?;
        errors();
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_11::tests::loopback"])
        .env("JD_PACK_11_TEST_CHILD", "1")
        .env(LOOPBACK_VAR, listener.local_addr()?.port().to_string())
        .spawn()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if let Some(status) = child.try_wait()? {
            assert!(status.success());
            return Ok(());
        }
        match listener.accept() {
            Ok((mut stream, _)) => respond(&mut stream)?,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => return Err(e.into()),
        }
    }
    child.kill()?;
    child.wait()?;
    Err(io::Error::other("loopback timed out").into())
}

fn api_cases() -> Result<()> {
    let peer = check(CASES[5])?;
    assert_eq!(peer.items.len(), 26);
    assert_eq!(
        peer.items[25].name.as_deref(),
        Some("2025-01-01_joinpeertube_org_Guest_Last.mp4")
    );
    let limited = crawl(
        &url(CASES[5])?,
        &Options {
            max_pages: 1,
            ..Options::default()
        },
        &CancelToken::default(),
    )?;
    assert_eq!(limited.items.len(), 25);
    assert_eq!(check(CASES[6]), Err(Error::Unsupported));
    assert_eq!(check(CASES[7])?.items.len(), 2);
    assert_eq!(check("https://playeur.com/v/two")?.items.len(), 2);
    let course = check(CASES[8])?;
    assert_eq!(
        course.items[0].name.as_deref(),
        Some("01-01 - Module -- Video.mp4")
    );
    assert_eq!(course.items[1].url.path(), "/f.pdf");
    let album = check(CASES[9])?;
    assert_eq!(album.items.len(), 3);
    assert_eq!(album.items[2].name.as_deref(), Some("Album_cover.png"));
    assert_eq!(
        check("https://pony.fm/tracks/2")?.items[0].name.as_deref(),
        Some("Solo.mp3")
    );
    assert_eq!(check("https://pony.fm/playlist/1"), Err(Error::NotFound));
    Ok(())
}
fn html_cases() -> Result<()> {
    let series = check(CASES[1])?;
    assert_eq!(series.items[0].size, Some(2_097_152));
    assert_eq!(
        series.items[1].name.as_deref(),
        Some("Sub_Series_-_1_[HD].mp4")
    );
    assert_eq!(
        series.items[1].url.path(),
        "/launch-download-1-5-ddl-1.html"
    );
    assert_eq!(check(CASES[2])?.items.len(), 2);
    let partial = check("https://forum.otaku-attitude.net/video/view/my-show/?vid=3")?;
    assert_eq!(partial.items.len(), 1);
    assert_eq!(partial.partial, Some(Error::NotFound));
    for (i, path) in [
        (3, "/file"),
        (4, "/episode"),
        (10, "/a.webp"),
        (11, "/archive"),
        (12, "/demo.mp4"),
        (13, "/g.jpg"),
        (14, "/part.jpg"),
        (15, "/gallery/i.jpg"),
        (17, "/01.jpg"),
        (19, "/pics/1.jpg"),
        (20, "/watch"),
        (21, "/paste"),
        (22, "/pic.png"),
        (23, "/song.mp3"),
    ] {
        let out = check(CASES[i]);
        assert!(out.is_ok(), "{} {out:?}", CASES[i]);
        assert_eq!(out?.items[0].url.path(), path);
    }
    assert_eq!(check(CASES[17])?.items.len(), 2);
    assert_eq!(
        check("https://porn3dx.com/post/12")?.items[0].referer,
        Some(url("https://porn3dx.com/post/12")?)
    );
    for (raw, path) in [
        (
            "https://otrkeyfinder.com/en/go-to-mirror?otrkey=file",
            "/mirror",
        ),
        ("https://anonymizer.link/p/ABCDEFGH", "/1"),
        (
            "https://gedecomix.com/porncomic/book/",
            "/chapter/book/part/",
        ),
        ("https://promodj.com/foto/1#foto7", "/pic.jpg"),
        ("https://promodj.com/tracks/2", "/source/2/a.wav"),
    ] {
        let out = check(raw)?;
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].url.path(), path);
    }
    Ok(())
}
fn errors() {
    for (raw, e) in [
        (CASES[16], Error::CaptchaRequired),
        (CASES[24], Error::Unsupported),
        (
            "https://primewire.tf/links/gos/blocked",
            Error::CaptchaRequired,
        ),
        ("https://prnt.sc/gone", Error::NotFound),
        ("https://prnt.sc/missing", Error::NotFound),
        ("https://prnt.sc/slow", Error::RateLimited(None)),
        ("https://prnt.sc/denied", Error::Restricted),
        ("https://prnt.sc/locked", Error::PasswordRequired),
    ] {
        assert_eq!(check(raw), Err(e), "{raw}");
    }
}

struct IntegrityApi;

impl Api for IntegrityApi {
    fn get(
        &self,
        u: &Url,
        h: &HeaderMap,
        _cookie: Option<HeaderValue>,
    ) -> io::Result<crate::probe::Response> {
        let path = &u[url::Position::BeforePath..];
        let headers = if path.starts_with("/api/") {
            assert_eq!(h["x-origin-integrity"], "test");
            assert_eq!(h["x-requested-with"], "XMLHttpRequest");
            "x-origin-integrity: test"
        } else {
            ""
        };
        let (status, b) = fixture(path, "", headers);
        http::Response::builder()
            .status(status)
            .body(Box::new(io::Cursor::new(b)) as crate::probe::Body)
            .map_err(io::Error::other)
    }
    fn post(
        &self,
        _u: &Url,
        _h: &HeaderMap,
        _body: String,
        _cookie: Option<HeaderValue>,
    ) -> io::Result<crate::probe::Response> {
        Err(io::Error::other("unexpected POST"))
    }
}

#[test]
fn pietsmiet_api_contract() -> Result<()> {
    let mut c = Crawler {
        site: "pietsmiet.de",
        api: &IntegrityApi,
        options: &Options::default(),
        cancel: &CancelToken::default(),
        cookies: CookieJar::default(),
        items: Vec::new(),
        seen: HashSet::new(),
        title: None,
    };
    c.dispatch(&url(CASES[6])?)?;
    assert_eq!(c.title.as_deref(), Some("17-demo"));
    assert_eq!(c.items[0].url.path(), "/video.m3u8");
    Ok(())
}
