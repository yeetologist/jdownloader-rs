use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "http://urlcut.com/abc",
    "https://v2.rapidmoviez.me/release/film",
    "https://rokfin.com/post/7",
    "https://romhustler.org/rom/console/game",
    "https://radio.rozhlas.cz/show-3",
    "http://hoerbuch.in/wp/goto/Download/42",
    "https://rtl.be/news/video/4.aspx",
    "https://rutube.ru/play/embed/123?p=key",
    "https://rumble.com/clip.html",
    "https://safego.cc/safe.php?url=abcd",
    "https://en.satdl.com/decrypt/abc",
    "https://save.tv/STV/M/obj/archive/HorizontalVideoArchive.cfm",
    "https://scnlog.eu/music/album/",
    "https://seedr.cc/files/3",
    "http://sex3.com/go?vx=abc",
    "https://shorts.sex.com/u/video/abc",
    "https://sextb.net/abc-1",
    "https://shahid.mbc.net/ar/episode/123/foo",
    "https://shooshtime.com/videos/1/a_b/",
    "https://shotzon.com/full/?api=f&url=aHR0cHM6Ly9jZG4udGVzdC9h",
    "https://sketchfab.com/3d-models/item-0123456789abcdef0123456789abcdef",
    "http://wallpaper.skins.be/abc/1/800x600/",
    "https://slideslive.com/42/test-title",
    "https://slushe.com/galleries/test-name-8.html",
    "https://rapidmoviez.com/release/film",
    "https://rapidmoviez.cr/release/film",
    "https://rapidmoviez.lat/release/film",
    "https://rmz.watch/release/film",
    "https://rmz.cr/release/film",
    "https://rapidmoviez.click/release/film",
    "https://rapidmoviez.website/release/film",
    "https://rapidmoviez.online/release/film",
    "https://rmz.lat/release/film",
    "https://romhustler.net/rom/console/game/part",
    "https://hoerbuch.us/protection/folder_1.html",
    "https://video.rutube.ru/123",
    "https://scnlog.me/music/album/",
    "https://scnlog.life/music/album/",
    "https://bluefishtv.com/Store/Test/2/clip",
    "https://enagato.com/ab",
];
#[test]
fn java_patterns() -> Result<()> {
    let mut sites = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        assert!(is_container(&u), "{u}");
        assert!(sites.insert(site_host(&u).ok_or(Error::InvalidUrl)?));
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(canonical(&v), Some(v.clone()));
        assert_eq!(link_id(&u), Some(v.to_string()));
        assert_eq!(
            v.scheme(),
            if u.host_str() == Some("wallpaper.skins.be") {
                "http"
            } else {
                "https"
            }
        );
    }
    assert_eq!(sites.len(), ALL_DOMAINS.len());
    for (i, host) in [(1, "rapidmoviez.me"), (5, "hoerbuch.us"), (12, "scnlog.me")] {
        assert_eq!(
            canonical(&url(CASES[i])?)
                .and_then(|u| u.host_str().map(str::to_owned))
                .as_deref(),
            Some(host)
        );
    }
    for raw in [
        "https://rokfin.com/stream/8",
        "https://rumble.com/embedJS/abc",
        "https://rutube.ru/tracks/8.html",
        "https://rutube.ru/video/0123456789abcdef0123456789abcdef",
        "https://seedr.cc/files",
        "https://sketchfab.com/models/0123456789abcdef0123456789abcdef/embed",
        "https://hoerbuch.us/protection/a/b.html",
        "https://shahid.mbc.net/media/video/11",
    ] {
        assert!(is_container(&url(raw)?), "{raw}");
    }
    for raw in [
        "https://urlcut.com.evil/abc",
        "https://evilurlcut.com/abc",
        "https://rokfin.com/post/x",
        "https://www.shorts.sex.com/u/video/x",
        "https://wallpaper.skins.be/abc/1/800x600/",
        "https://rumble.com:9000/test.html",
        "https://a@seedr.cc/files",
        "https://seedr.cc/files/4/a",
        "https://www.romhustler.org/rom/a",
        "ftp://urlcut.com/a",
        "https://satdl.com/decrypt",
    ] {
        assert!(
            canonical(&Url::parse(raw).map_err(|_| Error::Protocol)?).is_none(),
            "{raw}"
        );
    }
    Ok(())
}
fn check(raw: &str) -> Result<Output> {
    crawl(&url(raw)?, &Options::default(), &CancelToken::default())
}
#[test]
fn local() -> Result<()> {
    for i in [11, 13] {
        assert_eq!(check(CASES[i]), Err(Error::AccountRequired));
    }
    assert_eq!(
        check(CASES[15])?.items[0].url.as_str(),
        "https://www.sex.com/en/shorts/u/video/abc"
    );
    assert_eq!(
        check(CASES[19])?.items[0].url.as_str(),
        "https://cdn.test/a"
    );
    assert_eq!(check(CASES[39]), Err(Error::Unsupported));
    assert_eq!(
        check("https://shotzon.com/full/?api=aa&url=bad%"),
        Err(Error::Protocol)
    );
    let t = CancelToken::default();
    let u = url(CASES[1])?;
    assert_eq!(
        crawl(
            &u,
            &Options {
                max_pages: 0,
                ..Options::default()
            },
            &t
        ),
        Err(Error::Empty)
    );
    t.cancel();
    assert_eq!(crawl(&u, &Options::default(), &t), Err(Error::Cancelled));
    Ok(())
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
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().map_err(io::Error::other)?;
        }
    }
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let (status, body) = fixture(path, &String::from_utf8_lossy(&data));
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
    if std::env::var_os("JD_PACK_13_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        albums()?;
        links()?;
        media()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_13::tests::loopback"])
        .env("JD_PACK_13_TEST_CHILD", "1")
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

fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/abc" => (302, "https://urlcut.com/next"),
        "/next" | "/go?vx=abc" | "/protection/a/b.html" => (302, "https://cdn.test/a"),
        "/pw" => (302, "https://urlcut.com/password.html"),
        "/release/film" => (
            200,
            r"<title>RapidMoviez - A &amp; B</title><!--sse-->https://cdn.test/a<!--/sse-->",
        ),
        "/post/7"
        | "/stream/8"
        | "/news/video/4.aspx"
        | "/wp/"
        | "/videos/1/a_b/"
        | "/ar/episode/123/foo" => (200, ""),
        "/api/v2/public/post/7" => (
            200,
            r#"{"content":{"contentTitle":"T","contentType":"video","contentUrl":"https://cdn.test/v.mp4"}}"#,
        ),
        "/api/v2/public/stream/8" => (200, r#"{"title":"T","premium":true}"#),
        "/rom/console/game" => (
            200,
            r#"<h1 itemprop="name">Game</h1><a href="/roms/file/game/a">Part</a>"#,
        ),
        "/roms/file/game/a" => (
            200,
            r#"<a href="https://dl.test/files/guest/1">Disc - (2 KB)</a>"#,
        ),
        "/show-3" => (
            200,
            r#"https://prehravac.rozhlas.cz/audio/44 data-player='{"data":{"playlist":[{"title":"Track","audioLinks":[{"url":"https://cdn.test/q.mpd"},{"url":"https://cdn.test/q.m3u8"}]}]}}'"#,
        ),
        "/wp/goto/Download/42" => (302, "https://hoerbuch.us/protection/folder_1.html"),
        "/protection/folder_1.html" => (
            200,
            r#"on.png <a href="https://hoerbuch.us/protection/a/b.html">"#,
        ),
        "/videos/vpo_video.asmx?action=getinfos&id=4" => (
            200,
            "<Title>RTL</Title><URL_MP4>https://cdn.test/video.mp4</URL_MP4><URL_UNICORN>https://cdn.test/master.m3u8</URL_UNICORN>",
        ),
        s if s.starts_with("/api/play/options/123/?") && s.ends_with("&p=key") => (
            200,
            r#"{"effective_video":"hash","video_balancer":{"m3u8":"https://cdn.test/hls.m3u8"}}"#,
        ),
        "/clip.html" => (200, r#"{"video":"v42"}"#),
        s if s.starts_with("/embedJS/u3/?request=video&ver=2&v=v42&") => (
            200,
            r#"{"title":"Clip","pubDate":"2025-01-01T01","author":{"name":"A"},"ua":{"mp4":{"720":{"meta":{"h":720,"size":42},"url":"https://cdn.test/v.mp4"}},"webm":[{"url":"https://cdn.test/b.webm","meta":{"h":480}}]}}"#,
        ),
        _ => link_fixture(path, body),
    }
}
fn link_fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/safe.php?url=abcd" => (
            200,
            r#"<a href="https://cdn.test/a"><button>Proceed to video</button>"#,
        ),
        "/safe.php?url=x" => (200, r#"<input name="captch4">"#),
        "/decrypt/abc" => (200, r#"location.replace("https://satdl.com/step")"#),
        "/step" => (200, r#"<a href="/download/3">"#),
        "/download/3" => (200, r#"window.location.href = "https://cdn.test/a""#),
        "/music/album/" => (
            200,
            r#"<html><head><title>Music archive</title></head><body><header>Music releases</header><main><article><strong>Release:</strong> Album<br/><div class="download"><a href="https://cdn.test/a">Download</a></div></article></main></body></html>"#,
        ),
        "/abc-1" => (
            200,
            r#"filmId = 2; window.__pt = "token"; window.__pk = "K"; data-id="4" data-id="4" data-id="5""#,
        ),
        "/ajax/player" if body == "episode=4&filmId=2&pt=token" => (
            200,
            r#"{"player_enc":"dyItOSomLms4OSh2aSM/Pzs4cWRkKC8lZT8uOD9kKml1","next_pt":"more","next_pk":"L"}"#,
        ),
        "/ajax/player" if body == "episode=5&filmId=2&pt=more" => {
            (200, r#"{"player":"https://cdn.test/b"}"#)
        }
        "/Store/Test/2/clip" => (200, r#"id="buyButton1""#),
        s if s.starts_with("/models/0123456789abcdef0123456789abcdef/embed?autostart=1&") => (
            200,
            r#"<div class="model-name__label">Model</div>"https://cdn.test/file.osgjs.gz"<div id="js-dom-data-prefetched-data"><!--["https://cdn.test/t.png","https://cdn.test/no.exe"]--></div>"#,
        ),
        "/abc/1/800x600/" => (
            200,
            r#"<meta property="og:title" content="ABC Wallpaper"/>"http://wallpaper.skins.be/abc/1/800x600/""#,
        ),
        "/42/test-title" => (
            200,
            r#"data-player-token="token" slideslive_on_the_fly_resized_slides_host":"img.test""#,
        ),
        "/player/42?player_token=token" => (
            200,
            "#EXT-SL-VOD-VIDEO-SERVICE-NAME:youtube\n#EXT-SL-VOD-VIDEO-ID:abc\n#EXT-SL-VOD-SLIDES-XML-URL:https://slideslive.com/slides.xml\n#EXT-SL-VOD-SLIDES-JSON-URL:https://slideslive.com/slides.json",
        ),
        "/slides.xml" => (200, "<empty/>"),
        "/slides.json" => (
            200,
            r#"{"slides":[{"video":{}},{"image":{"name":"first"}}]}"#,
        ),
        "/galleries/test-name-8.html" => (
            200,
            r#"<a class="download-img-btn" data-url="https://cdn.test/1"><a class="download-img-btn" data-url="https://cdn.test/1">"#,
        ),
        _ => (404, ""),
    }
}
fn links() -> Result<()> {
    for i in [0, 1, 5, 9, 10, 12, 14, 16] {
        let out = check(CASES[i])?;
        assert_eq!(out.items[0].url.as_str(), "https://cdn.test/a", "{i}");
        assert_eq!(out.partial, None);
    }
    assert_eq!(check(CASES[1])?.package.as_deref(), Some("A & B"));
    assert_eq!(check(CASES[16])?.items.len(), 2);
    assert_eq!(check(CASES[18])?.items[0].url.path(), "/videos/1/a-b/");
    assert_eq!(check(CASES[17]), Err(Error::AccountRequired));
    assert_eq!(check(CASES[38]), Err(Error::AccountRequired));
    assert_eq!(check("https://urlcut.com/pw"), Err(Error::PasswordRequired));
    assert_eq!(
        check("https://safego.cc/safe.php?url=x"),
        Err(Error::CaptchaRequired)
    );
    assert_eq!(check("https://urlcut.com/gone"), Err(Error::NotFound));
    Ok(())
}
fn media() -> Result<()> {
    assert_eq!(check(CASES[2])?.items[0].name.as_deref(), Some("T.mp4"));
    assert_eq!(
        check("https://rokfin.com/stream/8"),
        Err(Error::AccountRequired)
    );
    let radio = check(CASES[4])?;
    assert_eq!(radio.items.len(), 2);
    assert_eq!(radio.items[1].name.as_deref(), Some("Track.m4a"));
    assert_eq!(check(CASES[6])?.items.len(), 2);
    assert_eq!(check(CASES[7])?.items[0].url.path(), "/hls.m3u8");
    let rumble = check(CASES[8])?;
    assert_eq!(rumble.items.len(), 1);
    assert_eq!(rumble.items[0].size, Some(42));
    assert_eq!(
        rumble.items[0].name.as_deref(),
        Some("2025-01-01_A - Clip_720.mp4")
    );
    Ok(())
}
fn albums() -> Result<()> {
    let rom = check(CASES[3])?;
    assert_eq!(rom.items[0].name.as_deref(), Some("Game_1_Disc"));
    assert!(rom.items[0].size.is_some());
    assert_eq!(check(CASES[20])?.items.len(), 3);
    assert_eq!(
        check(CASES[21])?.items[0].url.path(),
        "/abc/abc-800x600-1.jpg"
    );
    let slides = check(CASES[22])?;
    assert_eq!(
        slides.items[1].url.as_str(),
        "https://img.test/42/slides/original/first.png?class=432"
    );
    assert_eq!(check(CASES[23])?.items.len(), 1);
    Ok(())
}
