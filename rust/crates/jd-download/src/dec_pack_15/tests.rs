use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "http://thinfi.com/abc",
    "https://www.thingiverse.com/thing:12",
    "http://13dl.net/wp/link/?url=one",
    "https://13dl.link/wp/zip/?url=two",
    "https://13dl.to/wp/link/?url=three",
    "https://www.3cat.cat/a/video/2/",
    "https://playout.3qsdn.com/embed/abcd-ef?x=a",
    "https://thumbzilla.com/video/ph12/test",
    "https://ti1ca.com/Album-123",
    "https://tiny.cc/Ab1",
    "https://abc.tistory.com/123",
    "https://tmn.tm-exchange.com/?action=trackshow&id=25",
    "https://topdocumentaryfilms.com/test/",
    "https://topky.sk/cl/12/34/news-item",
    "https://abc.zoznam.sk/c/2/title",
    "https://tg-c.cc/a",
    "https://tr.link/short",
    "https://ay.link/one",
    "https://aylink.co/two",
    "http://trntbl.me/dj",
    "https://trinimixzone.com/forum/post",
    "https://tube.perverzija.com/slug/",
    "https://pervtube.net/film",
    "https://video.tv.adobe.com/v/a",
    "https://tvshows.club/series",
    "https://tvshows.show/series/s1",
    "https://tvshows.me/series",
    "https://tvshows.ac/series",
    "https://tvnow.de/serien/show-12",
    "https://tvnow.at/shows/abc-1",
    "https://tvnow.ch/filme/movie-2",
    "https://members.21members.com/en/video/title-123",
    "https://www.two.re/link/2",
    "https://ub.uni-koeln.de/cdm/ref/collection/abc/id/2",
    "https://www.udemy.com/course/demo",
];
fn check(raw: &str) -> Result<Output> {
    crawl(&url(raw)?, &Options::default(), &CancelToken::default())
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
    let mut authorized = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        authorized |= line
            .trim()
            .eq_ignore_ascii_case("authorization: Bearer 0123456789abcdef0123456789abcdef");
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().map_err(io::Error::other)?;
        }
    }
    assert_eq!(
        authorized,
        matches!(path, "/api/things/12" | "/api/copies/9"),
        "{path}"
    );
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let dynamic;
    let (status, body) = if path == "/Album-123" {
        dynamic = format!(
            r#"{}<td align="bottom"><a href="https://ti1ca.com/ab-name.html">"#,
            " ".repeat(500)
        );
        (200, dynamic.as_str())
    } else if path.starts_with("/v3/movies?")
        && path.contains("FormatId%22:40%7D")
        && path.ends_with("page=1")
    {
        let items: Vec<_> = (1..=100)
            .map(|id| serde_json::json!({"id":id,"season":1,"episode":id,"seoUrl":"sample"}))
            .collect();
        dynamic = serde_json::json!({"total":101,"items":items}).to_string();
        (200, dynamic.as_str())
    } else {
        fixture(path, &String::from_utf8_lossy(&data))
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
    if std::env::var_os("JD_PACK_15_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        links()?;
        pages()?;
        pagination()?;
        media()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_15::tests::loopback"])
        .env("JD_PACK_15_TEST_CHILD", "1")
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

#[test]
fn java_patterns() -> Result<()> {
    let mut domains = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        assert!(is_container(&u), "{raw}");
        assert!(domains.insert(site_host(&u).ok_or(Error::InvalidUrl)?));
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(v.scheme(), "https");
        assert_eq!(link_id(&u), link_id(&v));
        assert_eq!(canonical(&v), Some(v));
    }
    assert!(domains.insert("tortugacloud.com"));
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    assert_eq!(domains.len(), 36);
    for raw in [
        "https://tr.link/dmca1",
        "https://aylink.co/webroot",
        "https://tistory.com/123",
        "https://www.ti1ca.com/Album-2",
        "https://two.re/watch/x",
        "https://tiny.cc.example.org/1",
        "http://members.21members.com/en/video/x1",
        "https://tortugacloud.com/abc",
        "https://user@tiny.cc/1",
        "https://tiny.cc:123/1",
        "ftp://thinfi.com/abc",
        "https://www.pervtube.net/test",
        "https://thingiverse.com/thing:abc",
        "https://ub.uni-koeln.de/cdm/ref/collection/x/id/no",
    ] {
        assert!(
            !is_container(&Url::parse(raw).map_err(|_| Error::Protocol)?),
            "{raw}"
        );
    }
    assert_eq!(
        link_id(&url("http://tiny.cc/A#top")?).as_deref(),
        Some("https://tiny.cc/A")
    );
    Ok(())
}

#[test]
fn local_routes() -> Result<()> {
    assert_eq!(
        check("https://thumbzilla.com/video/ph12/test")?.items[0]
            .url
            .as_str(),
        "https://de.pornhub.com/view_video.php?viewkey=ph12"
    );
    assert_eq!(
        check("https://tmn.tm-exchange.com/?action=trackshow&id=25")?.items[0]
            .url
            .as_str(),
        "https://tmn.tm-exchange.com/get.aspx?action=trackgbx&id=25"
    );
    for raw in [
        "https://members.21members.com/en/video/title-123",
        "https://udemy.com/share/test",
        "https://udemy.com/course/demo",
    ] {
        assert_eq!(check(raw), Err(Error::AccountRequired));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&url("https://tiny.cc/abc")?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    assert_eq!(
        check("https://link.tvnow.de/?f=1&e=2"),
        Err(Error::Unsupported)
    );
    Ok(())
}

fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/abc" => (
            200,
            r#"<META HTTP-EQUIV="Refresh" CONTENT="1;URL=https://files.test/x">"#,
        ),
        "/locked" if body == "submit=submit&password=a%26b" => (302, "https://files.test/x"),
        "/locked" => (200, r#"<input name="password">"#),
        "/wp/link/?url=one" => (302, "https://13dl.link/wp/zip/?url=two"),
        "/wp/zip/?url=two" | "/Ab1" | "/out" => (302, "https://files.test/x"),
        "/api/v1/shorter/a" => (200, r#"{"url":"https://files.test/x"}"#),
        "/short" => (200, "app['csrf'] = 'c'; app['token'] = 't';"),
        p if p.starts_with("/links/go2?alias=short&csrf=c&token=t&_=") => {
            (200, r#"{"url":"https://tr.link/out"}"#)
        }
        "/cap" => (200, r#"<form id="turnstile-form">"#),
        "/link/2" => (
            200,
            r#"<a href="https://files.test/x" class="download-link">"#,
        ),
        "/gone" => (410, ""),
        "/" => (200, r#"<script src="/_next/static/chunks/webpack-ab.js">"#),
        "/_next/static/chunks/webpack-ab.js" => (200, r#"4024:"0123456789abcdef""#),
        "/_next/static/chunks/4024.0123456789abcdef.js" => {
            (200, r#""".concat("0123456789abcdef0123456789abcdef")"#)
        }
        "/api/things/12" => (
            200,
            r#"{"name":"Box","zip_data":{"files":[{"name":"part.stl","url":"https://files.test/part"}],"images":[{"name":"box.jpg","url":"https://files.test/img"}]}}"#,
        ),
        "/api/copies/9" => (
            200,
            r#"{"thing":{"public_url":"https://www.thingiverse.com/thing:12"}}"#,
        ),
        "/user/designs" => (200, r#"{"data":{"source":"/search","page":2}}"#),
        "/search" if body.contains("page=1&per_page=999999999") => {
            (200, r#"<a href="/thing:12" class="card-img-holder">"#)
        }
        "/123" => (
            200,
            r#"<title>Blog :: A &amp; B</title><div class="imageblock"><img src="https://files.test/img"></div>"#,
        ),
        "/test/" => (
            200,
            r#"<title>Doc - Top Documentary Films</title><meta itemprop="embedUrl" content="https://files.test/x">"#,
        ),
        "/forum/post" => (
            200,
            r#"<title>Mix</title><a href="/forum/index"><a href="https://files.test/x">"#,
        ),
        "/series" => (
            200,
            r#"<script defer src="data:text/javascript;base64,YXJyWyJlIl09IllVaFNNR05JVFRaTWVUbHRZVmQ0YkdONU5UQmFXRTR3VERKV2QyRllUblphUjFVOSI="></script><div itemprop="containsSeason"><div class="card"><a href="/series/s1">"#,
        ),
        "/slug/" => (
            200,
            r#"<meta property="og:title" content="Watch FREE Test | tube.perverzija.com"><iframe src="https://ignored.test/ad"><iframe src="https://s.xtremestream.co/player/index.php?data=0123456789abcdef0123456789abcdef">"#,
        ),
        "/cdm/ref/collection/abc/id/2" => (
            200,
            r#"<b id="metadata_object_rechte">freier Zugang</b><b id="metadata_object_title">Book</b><a class="co-page-link" id="pageTitle-1" item_id="32" item_file="p.jp2">Page</a>"#,
        ),
        "/cdm/ref/collection/abc/id/3" => (200, "restricted"),
        _ => media_fixture(path),
    }
}

fn media_fixture(path: &str) -> (u16, &'static str) {
    match path {
        "/cl/12/34/news-item" => (
            200,
            r#"<iframe src="https://www.youtube.com/embed/id"><source src="https://files.test/video"><div class="box-audio-content">"#,
        ),
        "/pvideo/media.jsp?media=video&version=0s&idint=2" => (
            200,
            r#"{"informacio":{"programa":"A","titol":"B"},"media":{"url":[{"file":"https://files.test/a","label":"HD"}]},"subtitols":[{"format":"vtt","iso":"ca","url":"https://files.test/b"}],"imatges":{"url":"https://files.test/c.jpg"}}"#,
        ),
        "/config/abcd-ef?x=a" => (
            200,
            r#"{"streamContent":"vod","upload_date":"2020-01-02T12","title":"Example","sources":{"progressive":[{"height":0,"type":"audio/aac","src":"https://files.test/audio"},{"height":720,"src":"https://files.test/movie.mp4"}]}}"#,
        ),
        "/config/abc" => (200, r#"{"streamContent":"live"}"#),
        "/watch/a/b" => (
            200,
            r#"/player/player.swf "https://tv.adobe.com/embed/a/b""#,
        ),
        "/embed/a/b" => (
            200,
            r#"var bridge = {"title":"Film","sources":[{"bitrate":800,"fsrc":"https://files.test/a.mp4"}]};"#,
        ),
        p if p.starts_with(
            "/api/read/json?callback=Request.JSONP.request_map.request_0&type=audio&start=0&num=50",
        ) =>
        {
            (
                200,
                r#"callback({"posts":[{"audio-player":"?audio_file=https://files.test/file\"","id3-artist":"A","id3-album":"B","id3-title":"C"}]});"#,
            )
        }
        p if p.starts_with("/v3/movies?fields=*&filter=%7B%22FormatId%22:12%7D") => (
            200,
            r#"{"total":2,"items":[{"seoUrl":"pilot","id":22,"season":1,"episode":2},{"seoUrl":"second","id":23,"season":2020,"episode":"3","broadcastStartDate":"2020-01-03"}]}"#,
        ),
        _ => (404, ""),
    }
}
fn links() -> Result<()> {
    for raw in [
        "http://thinfi.com/abc",
        "https://tiny.cc/Ab1",
        "https://13dl.net/wp/link/?url=one",
        "https://tr.link/short",
        "https://tg-c.cc/a",
        "https://two.re/link/2",
        "https://trinimixzone.com/forum/post",
        "https://topdocumentaryfilms.com/test/",
    ] {
        let out = check(raw)?;
        assert_eq!(out.items.len(), 1, "{raw}");
        assert_eq!(out.items[0].url.as_str(), "https://files.test/x", "{raw}");
    }
    for (raw, error) in [
        ("https://thinfi.com/locked", Error::PasswordRequired),
        ("https://tr.link/cap", Error::CaptchaRequired),
        ("https://tiny.cc/help", Error::NotFound),
        ("https://tiny.cc/gone", Error::NotFound),
        (
            "https://ub.uni-koeln.de/cdm/ref/collection/abc/id/3",
            Error::Restricted,
        ),
    ] {
        assert_eq!(check(raw), Err(error), "{raw}");
    }
    let options = Options {
        password: Some("a&b".to_owned()),
        ..Options::default()
    };
    assert_eq!(
        crawl(
            &url("https://thinfi.com/locked")?,
            &options,
            &CancelToken::default()
        )?
        .items[0]
            .url
            .as_str(),
        "https://files.test/x"
    );
    Ok(())
}

fn pagination() -> Result<()> {
    let raw = "https://tvnow.de/serien/sample-40";
    let out = check(raw)?;
    assert_eq!(out.items.len(), 100);
    assert_eq!(out.partial, Some(Error::NotFound));
    let options = Options {
        max_pages: 1,
        ..Options::default()
    };
    let out = crawl(&url(raw)?, &options, &CancelToken::default())?;
    assert_eq!(out.items.len(), 100);
    assert_eq!(out.partial, None);
    let options = Options {
        max_items: 2,
        ..Options::default()
    };
    let out = crawl(&url(raw)?, &options, &CancelToken::default())?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.partial, None);
    Ok(())
}
fn pages() -> Result<()> {
    let album = check("https://ti1ca.com/Album-123")?;
    assert_eq!(album.items[0].url.path(), "/ab-name.html");
    assert_eq!(album.package.as_deref(), Some("Album-123"));
    let thing = check("https://www.thingiverse.com/thing:12")?;
    assert_eq!(thing.items.len(), 2);
    assert_eq!(thing.items[0].name.as_deref(), Some("part.stl"));
    assert_eq!(thing.items[1].package.as_deref(), Some("Box"));
    for path in ["make:9", "user/designs"] {
        assert_eq!(
            check(&format!("https://www.thingiverse.com/{path}"))?.items[0]
                .url
                .path(),
            "/thing:12"
        );
    }
    assert_eq!(
        check("https://abc.tistory.com/123")?.package.as_deref(),
        Some("A & B")
    );
    let shows = check("https://tvshows.club/series")?;
    assert_eq!(shows.items[0].url.as_str(), "https://files.test/episode");
    assert_eq!(shows.items[1].url.path(), "/series/s1");
    let scans = check("https://ub.uni-koeln.de/cdm/ref/collection/abc/id/2")?;
    assert_eq!(scans.items[0].name.as_deref(), Some("Seite_1.jpg"));
    assert!(scans.items[0].url.path().contains("/show/32/"));
    let tube = check("https://tube.perverzija.com/slug/")?;
    assert_eq!(tube.items.len(), 1);
    assert_eq!(tube.package.as_deref(), Some("Test"));
    assert!(tube.items[0].referer.is_some());
    Ok(())
}
fn media() -> Result<()> {
    let cat = check("https://3cat.cat/a/video/2/")?;
    assert_eq!(cat.items[1].name.as_deref(), Some("A - B_HD.ca.vtt"));
    assert_eq!(cat.items[2].name.as_deref(), Some("A - B_HD.jpg"));
    let q = check("https://playout.3qsdn.com/embed/abcd-ef?x=a")?;
    assert_eq!(q.items.len(), 1);
    assert_eq!(
        q.items[0].name.as_deref(),
        Some("2020-01-02_Example_720p.mp4")
    );
    assert_eq!(
        check("https://playout.3qsdn.com/abc"),
        Err(Error::Unsupported)
    );
    assert_eq!(
        check("https://tv.adobe.com/watch/a/b")?.items[0]
            .name
            .as_deref(),
        Some("Film - 800.mp4")
    );
    assert_eq!(
        check("http://trntbl.me/dj")?.items[0].name.as_deref(),
        Some("A - B - C.mp3")
    );
    assert_eq!(
        check("https://topky.sk/cl/12/34/news-item")?.items[2]
            .url
            .path(),
        "/audio/34.mp3"
    );
    let series = check("https://tvnow.de/serien/show-12")?;
    assert_eq!(
        series.items[0].url.path(),
        "/serien/show-12/staffel-1/episode-2-pilot-22"
    );
    assert_eq!(
        series.items[1].url.path(),
        "/serien/show-12/2020-01/episode-3-second-23"
    );
    Ok(())
}
