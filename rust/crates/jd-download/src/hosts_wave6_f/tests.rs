use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "http://sexbot.com/embed/1/",
        "sexbot.com",
        "sexbot.com://1",
        "my clip.mp4",
    ),
    (
        "https://www.efukt.com/22_Movie.html",
        "efukt.com",
        "efukt.com://22",
        "A & B.mp4",
    ),
    (
        "https://bundestag.de/mediathek?ids=3",
        "bundestag.de",
        "bundestag.de://3",
        "Day - Speech.mp4",
    ),
    (
        "https://pornhd.com/video/embed/4",
        "pornhd.com",
        "pornhd.com://4",
        "Hi.mp4",
    ),
    (
        "https://sexyandfunny.com/image_gallery/pic_5_12.html",
        "sexyandfunny.com",
        "sexyandfunny.com://5",
        "Picture.jpeg",
    ),
    (
        "https://trannytube.tv/de/embed/6",
        "trannytube.tv",
        "trannytube.tv://6",
        "Title.mp4",
    ),
    (
        "https://9gag.com/gag/X7",
        "9gag.com",
        "9gag.com://X7",
        "Post.mp4",
    ),
    (
        "http://files.dnbshare.com/download/song.mp3.html",
        "dnbshare.com",
        "http://files.dnbshare.com/download/song.mp3.html",
        "Song.mp3",
    ),
    (
        "https://flyflv.com/movies/player/9",
        "flyflv.com",
        "flyflv.com://9",
        "Fly.mp4",
    ),
    (
        "https://animegalleries.net/img/10",
        "animegalleries.net",
        "animegalleries.net://10",
        "Frame.png",
    ),
    (
        "https://bigholestube.com/a-title/",
        "bigholestube.com",
        "bigholestube.com://a-title",
        "Video.mp4",
    ),
    (
        "https://sexfilmer.nu/videos/a-title-12.html",
        "porn.se",
        "porn.se://12",
        "a title.mp4",
    ),
    (
        "https://fondsfinanz.de/film/v13",
        "fondsfinanz.de",
        "fondsfinanz.de://13",
        "2020-01-02_fondsfinanz_Show.mp4",
    ),
    (
        "https://hoodamateurs.com/14/Foo/bar",
        "hoodamateurs.com",
        "hoodamateurs.com://14",
        "Test.mp4",
    ),
    (
        "https://mangatown.com/manga/book/c2/15.html",
        "mangatown.com",
        "mangatown.com://book/c2/15",
        "15.jpg",
    ),
    (
        "https://ti1ca.com/abc-foo.zip.html",
        "ti1ca.com",
        "https://ti1ca.com/abc-foo.zip.html",
        "My file.zip",
    ),
    (
        "https://efukt.com/view.gif.php?id=23",
        "efukt.com",
        "efukt.com://23",
        "23.gif",
    ),
    (
        "https://sexyandfunny.com/watch_video/a-video_55.html",
        "sexyandfunny.com",
        "sexyandfunny.com://55",
        "a video.mp4",
    ),
    (
        "https://9gag.com/gag/Still",
        "9gag.com",
        "9gag.com://Still",
        "Still.jpg",
    ),
];
#[test]
fn urls() -> Test {
    let cancel = CancelToken::default();
    cancel.cancel();
    for &(raw, site, key, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, key);
        let expected = match site {
            "flyflv.com" => "https://www.flyflv.com/movies/9".to_owned(),
            "trannytube.tv" => "https://www.trannytube.tv/movies/6/dummy-slug".to_owned(),
            _ => raw.replace("http://", "https://"),
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(check(&Url::parse(raw)?, &cancel), Err(Error::Cancelled));
        assert!(!is_file(&format!("https://{site}/")));
    }
    for bad in [
        "http://badsexbot.com/embed/1",
        "https://porn.se/videos/foo.html",
        "https://user@9gag.com/gag/id",
        "https://flyflv.com:4433/movies/1",
        "https://dnbshare.com/download/a.mp3?foo",
        "https://efukt.com/view.gif.php?id=x",
        "https://hoodamateurs.com/14/foo",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    let out = "http://efukt.com/out.php?id=12";
    assert_eq!(link_id(out)?, out);
    assert_eq!(
        link_id("https://bundestag.de/mediathek#id=52")?,
        "bundestag.de://52"
    );
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/35_placeholder.html" => r#"<source src="/placeholder" type="video/mp4">"#,
        "/embed/1/" => r#"<a href="/video/1/my-clip">"#,
        "/video/1/my-clip" => r#"{"contentUrl":"https://v.sexbot.com/data"}"#,
        "/22_Movie.html" => {
            r#"<h1 class="title">A &amp; B</h1><source src="/data" type="video/mp4">"#
        }
        "/view.gif.php?id=23" => {
            r#"<a href="https://efukt.com/file.gif" class="image_anchor anchored_item">"#
        }
        "/mediathek?ids=3" => {
            r#"<h2><span class="datum">Day</span><br />Speech</h2><input name="data-downloadUrl" value="https://bundestag.de/data">"#
        }
        "/video/embed/4" => {
            r#"<title>Hi on PornHD - HD porn video | PornHD</title>{"240p":"/missing","1080p":"/data"}"#
        }
        "/image_gallery/pic_5_12.html" => {
            r#"<div class="content_title_main">Picture</div><div class="content-photo"><img src="/data"></div>"#
        }
        "/watch_video/a-video_55.html" | "/videos/a-title-12.html" => {
            r#"<source src="/data" type="video/mp4">"#
        }
        "/movies/6/dummy-slug" => {
            "<title>Title at Tranny Tube TV</title>'file': 'https://trannytube.tv/data'"
        }
        "/gag/X7" => {
            r#"<script>window._config = JSON.parse("{\"data\":{\"posts\":[{\"id\":\"X\"},{\"id\":\"X7\",\"title\":\"Post\",\"images\":{\"image460sv\":{\"url\":\"https://img.9cache.com/data\"}}}]}}");</script>"#
        }
        "/gag/Still" => r#"<link rel="image_src" href="/data">"#,
        "/download/song.mp3.html" => {
            r#"<input name="file" value="Song.mp3"><em>Filesize</em>: 4 bytes</li><form method="POST" action="/submit" id="dlform"><input name="dlform-token" value="a+b"></form>var c = 0;"#
        }
        "/movies/9" => r#"<h1 itemprop="name">Fly</h1>var fileUrl = "/data""#,
        "/img/10" => {
            r#"<div id="photoholder"><img src="https://media.animegalleries.net/albums/Frame.png"></div>"#
        }
        "/a-title/" => {
            r#"<meta property="og:title" content="Video"><source type="video/mp4" src="/data">"#
        }
        "/film/v13" => "<title>Show</title>",
        "/2020-01-02/index.php" => "index",
        "/14/Foo/bar" => r#"<h1 class="title">Test</h1>"#,
        "/misc/nuevo/config.php?id=14" => "<file><![CDATA[http://hoodamateurs.com/data]]></file>",
        "/manga/book/c2/15.html" => r#"<img src="//cdn.mangatown.com/15.jpg" id="image">"#,
        "/abc-foo.zip.html" => {
            r#"<a title="Téléchargez My-file.zip" href="https://ti1ca.com/get/item"><span title="4 octets">4 octets</span>"#
        }
        "/placeholder"
        | "/data"
        | "/file.gif"
        | "/albums/Frame.png"
        | "/15.jpg"
        | "/2020-01-02/video.mp4"
        | "/get/item"
        | "/data?play=0" => "data",
        "/movies/30" => r#"<source src="/a.m3u8">"#,
        "/movies/31" => r#"<source src="/jump">"#,
        "/movies/32" => r#"<source src="/html">"#,
        "/movies/33" => r#"<source src="https://bad.example/data">"#,
        "/html" => "<html>wrong file</html>",
        _ => "",
    }
}
fn serve(mut socket: TcpStream, offline: bool) -> io::Result<()> {
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let path = line.split_whitespace().nth(1).unwrap_or_default();
    let mut headers = String::new();
    let mut length = 0;
    let mut partial = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        headers.push_str(&h.to_lowercase());
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes)?;
    let payload = String::from_utf8_lossy(&bytes);
    if path == "/submit" {
        assert_eq!(payload, "token=a%2Bb");
    }
    if path == "/a-title/" {
        assert!(headers.contains("agecookieremember=1"));
    }
    let body = fixture(path);
    let code = if offline {
        "404 Missing"
    } else {
        match path {
            "/placeholder" => "200 OK\r\nETag: \"637be5da-11d2b\"",
            "/submit" => "302 Found\r\nLocation: /data?play=1",
            "/film/redirect/index?popup=1" => {
                "302 Found\r\nLocation: https://film.s3.amazonaws.com/2020-01-02/index.php"
            }
            "/jump" => "302 Found\r\nLocation: https://9gag.com/data",
            "/movies/34" => "429 Busy\r\nRetry-After: 33",
            _ if body.is_empty() => "404 Missing",
            _ if partial && body == "data" => "206 Partial Content\r\nContent-Range: bytes 1-2/4",
            _ => "200 OK",
        }
    };
    let (mime, body) = if body == "data" {
        (
            "application/octet-stream",
            if partial { "at" } else { body },
        )
    } else {
        ("text/html", body)
    };
    write!(
        socket,
        "HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
#[test]
fn loopback() -> Test {
    let tmp = tempfile::tempdir()?;
    for mode in ["online", "offline"] {
        let server = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = server.local_addr()?;
        let worker = std::thread::spawn(move || {
            for socket in server.incoming().flatten() {
                if serve(socket, mode == "offline").is_err() {
                    break;
                }
            }
        });
        let output = Command::new(std::env::current_exe()?)
            .args(["--exact", "hosts_wave6_f::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W6F_TEST", mode)
            .output()?;
        let shutdown = TcpStream::connect(addr)?;
        shutdown.shutdown(std::net::Shutdown::Both)?;
        worker.join().map_err(|_| "server")?;
        assert!(
            output.status.success(),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

#[test]
fn exercise() -> Test {
    let Ok(mode) = std::env::var("JD_W6F_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, key, name) in CASES {
        let url = Url::parse(raw)?;
        let result = check(&url, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{raw}");
            continue;
        }
        assert!(result.is_ok(), "{raw} {result:?}");
        let info = result?;
        assert_eq!(info.name, name, "{raw}");
        assert_eq!(info.site, site);
        if site != "pornhd.com" {
            assert_eq!(info.size, Some(4), "{raw}");
        }
        let file = File::resolve(&url, &cancel)?;
        assert_eq!(file.id(), key);
        assert_eq!(file.name(), name);
        assert_eq!(file.max_chunks(50), info.max_chunks);
        assert_eq!(
            file.resumable(),
            !matches!(site, "9gag.com" | "mangatown.com")
        );
        let mut buf = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut buf)?;
        assert_eq!(buf, b"data");
        buf.clear();
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        file.get(&Client::new()?, &h)?
            .into_body()
            .read_to_end(&mut buf)?;
        let expected: &[u8] = if file.resumable() { b"at" } else { b"data" };
        assert_eq!(buf, expected);
    }
    if mode == "online" {
        assert_eq!(
            check(
                &Url::parse("https://efukt.com/35_placeholder.html")?,
                &cancel
            ),
            Err(Error::NotFound)
        );
        for (id, error) in [
            (30, Error::Unsupported),
            (31, Error::InvalidUrl),
            (32, Error::Protocol),
            (33, Error::InvalidUrl),
            (34, wait(33)),
        ] {
            assert_eq!(
                check(
                    &Url::parse(&format!("https://flyflv.com/movies/{id}"))?,
                    &cancel
                ),
                Err(error)
            );
        }
    }
    Ok(())
}
#[test]
fn restrictions() {
    for site in ALL_DOMAINS {
        for (body, error) in [
            ("premium only", Error::AccountRequired),
            ("captcha required", Error::CaptchaRequired),
            ("access denied", Error::Restricted),
            ("please wait 7 seconds", wait(7)),
        ] {
            assert_eq!(pages::errors(site, body), Err(error));
        }
    }
}
#[test]
fn offline_markers() {
    for (site, body) in [
        ("pornhd.com", r#"<div class="player-container no-video">"#),
        ("bundestag.de", r#"<div class="error">"#),
        (
            "animegalleries.net",
            "> The selected album/picture does not exist",
        ),
        ("dnbshare.com", "was deleted due to low activity"),
        ("sexyandfunny.com", "> Invalid video"),
        ("ti1ca.com", "> Le fichier a été supprimé"),
        ("fondsfinanz.de", "> Fehlercode 404"),
    ] {
        assert_eq!(pages::errors(site, body), Err(Error::NotFound));
    }
}
