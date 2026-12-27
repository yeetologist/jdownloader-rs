use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str)] = &[
    (
        "https://pbs.twimg.com/media/photo.jpg",
        "x.com",
        "photo.jpg",
    ),
    (
        "https://udemy.com/demo?dtcode=A1",
        "udemy.com",
        "Lesson.mp4",
    ),
    (
        "https://pornsteep.com/video/title-3.html",
        "pornsteep.com",
        "Film.mp4",
    ),
    (
        "https://up2img.com/album/ABC123/name/viewimage/a/b/c/d.html",
        "up2img.com",
        "00001.pic.jpg",
    ),
    ("https://vk.com/doc-12_34", "vk.ru", "notes.pdf"),
    ("https://pornxs.com/123", "pornxs.com", "Clip.mp4"),
    ("https://videowood.tv/embed/a7", "videowood.tv", "Wood.mp4"),
    (
        "https://mtv.com/mgid:arc:video:mtv.com:8",
        "mtv.com",
        "Show.mp4",
    ),
    ("https://image.vsco.co/pic.jpg", "vsco.co", "pic.jpg"),
    ("https://w-si.link/AbC/DeF", "wesendit.com", "Transfer.bin"),
    (
        "https://worldstar.com/videos/A12/title",
        "worldstarhiphop.com",
        "News.mp4",
    ),
    (
        "https://en.xchina.co/video/id-a1.html",
        "xchina.co",
        "Stream.mp4",
    ),
    (
        "https://xhamster.com/videos/slug-X1",
        "xhamster.com",
        "Quality.mp4",
    ),
    (
        "https://xxxbunker.com/test-video",
        "xxxbunker.com",
        "Movie.mp4",
    ),
    ("https://nrodl.zdf.de/movie.mp4", "zdf.de", "movie.mp4"),
    (
        "https://video.twimg.com/amplify_video/vmap/123.vmap",
        "x.com",
        "123.mp4",
    ),
    ("https://vk.com/video-1_2#quality=720p", "vk.ru", "-1_2.mp4"),
    (
        "https://vsco.co/user/media/1234567890abcdef12345678",
        "vsco.co",
        "user_1234567890abcdef12345678.jpg",
    ),
    (
        "https://pbs.twimg.com/media/fallback.jpg",
        "x.com",
        "fallback.jpg",
    ),
];
#[test]
fn routes() -> Test {
    let unique = ALL_DOMAINS.iter().collect::<std::collections::HashSet<_>>();
    assert_eq!(unique.len(), ALL_DOMAINS.len());
    for d in ALL_DOMAINS {
        assert_eq!(*d, d.to_lowercase());
        assert!(!d.contains("decrypted") && d.contains('.'));
    }
    for &(raw, site, _) in CASES {
        assert_eq!(site_host(raw), Some(site), "{raw}");
        assert_eq!(canonical(raw)?, raw);
        assert!(!is_file(&raw.replace("://", "://user@")));
    }
    for (input, expected) in [
        (
            "http://21members.com/dummy/file/1",
            "https://21members.com/dummy/file/1",
        ),
        (
            "http://x-artdecrypted.com/members/videos/test",
            "https://x-art.com/members/videos/test",
        ),
        ("http://videowood.tv/video/a7?ref=x", CASES[6].0),
        ("http://viacommgid/mgid:arc:video:mtv.com:8", CASES[7].0),
        ("http://udemydecrypted.com/demo?dtcode=A1", CASES[1].0),
        ("http://pornxsdecrypted.com/123", CASES[5].0),
        ("decryptedmediathek://nrodl.zdf.de/movie.mp4", CASES[14].0),
        (
            "http://vkontaktedecrypted.ru/picturelink/-1_2",
            "https://vk.ru/photo-1_2",
        ),
        (
            "https://de.airportxh.life/embed/123",
            "https://xhamster.com/videos/123",
        ),
    ] {
        assert_eq!(canonical(input)?, expected);
    }
    assert_eq!(link_id(CASES[4].0)?, "vkontakte://-12_34");
    assert_eq!(link_id(CASES[16].0)?, "vkontakte://-1_2_720p");
    assert_eq!(link_id(CASES[3].0)?, "up2img.com://b_d");
    assert_eq!(link_id(CASES[12].0)?, "xhamster.com://X1");
    for raw in [
        "https://xxxbunker.com/search",
        "https://x.com/login",
        "https://w-si.link/login",
        "https://vk.com/videos",
        "https://videowood.tv:81/video/id",
        "https://xchina.co.evil.test/video/id-a.html",
        "https://up2img.com/album/abc",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/media/fallback.jpg"
        | "/media/photo.jpg:orig"
        | "/movie.mp4"
        | "/pic.jpg"
        | "/MDAwMDE.pic.jpg"
        | "/asset"
        | "/720.mp4" => "data",
        "/demo?dtcode=A1" => {
            r#"<meta property="og:title" content="Lesson"><iframe src="https://udemy.com/embed/video/1">"#
        }
        "/embed/video/1" => r#"{"file":"https://udemy.com/asset","label":"720p"}"#,
        "/video/title-3.html" => {
            "<title>Film - pornsteep.com</title>clip: {url: 'https://pornsteep.com/asset'},"
        }
        "/album/ABC123/name/viewimage/a/b/c/d.html" => {
            r#"<img src="/MDAwMDE.pic.jpg" style="max-width:100%; height:auto;">"#
        }
        "/doc-12_34" => {
            r#"<title>notes.pdf</title>Docs.initDoc({"docUrl":"https://vk.com/asset"});"#
        }
        "/123" => r#"<meta property="og:title" content="Clip"><div config-final-url="/asset">"#,
        "/embed/a7" => "title: 'Wood.mp4', file: '/asset'",
        "/player/embed/AS3/rss/?uri=mgid:arc:video:mtv.com:8&ref=None" => "<title>Show</title>",
        "/meta/context/mediaGen?uri=mgid:arc:video:mtv.com:8" => "<src>https://mtv.com/asset</src>",
        "/web2/api/files/transfers/public/details" if h.contains("AbC") => {
            r#"{"files":[{"id":42,"size":4,"name":"Transfer.bin"}]}"#
        }
        s if s.starts_with("/?timestamp=") => {
            return ("200 OK\r\nCloudfront-Viewer-Address: 192.0.2.1:443", "ok");
        }
        "/web2/api/files/transfers/download"
            if h.contains("192.0.2.1") && h.contains("DeF") && h.contains("42") =>
        {
            r#"{"downloadUrl":"https://wesendit.com/asset"}"#
        }
        "/videos/A12/title" => {
            r#"<title>News</title>addVariable("file","https://worldstarhiphop.com/asset")"#
        }
        "/video/id-a1.html" => {
            r#"<meta property="og:title" content="Stream">var hlsUrl = "/stream.m3u8";"#
        }
        "/videos/slug-X1" => {
            r#"<script>window.initials = {"videoEntity":{"title":"Quality"},"videoModel":{"sources":{"mp4":{"240p":"/bad","720p":"/720.mp4"}}}};</script>"#
        }
        "/test-video" => r#"<meta property="og:title" content="Movie"><iframe src="/embed/44">"#,
        "/player/44" => r#"<source src="/asset" type="video/mp4">"#,
        "/amplify_video/vmap/123.vmap" => {
            "<MediaFile><![CDATA[https://video.twimg.com/movie.mp4]]></MediaFile>"
        }
        "/video-1_2" => r#"{"url1080":"/bad","url720":"/720.mp4"}"#,
        "/user/media/1234567890abcdef12345678" => {
            r#"<script>window.__PRELOADED_STATE__ = {"medias":{"byId":{"other":{"media":{"responsiveUrl":"image.vsco.co/bad.jpg"}},"1234567890abcdef12345678":{"media":{"responsiveUrl":"image.vsco.co/pic.jpg"}}}}}</script>"#
        }
        "/embed/captcha" => "g-recaptcha",
        "/embed/deleted" => ">Was deleted by user",
        "/embed/wait" => "This video is not ready yet",
        "/embed/evil" => "file: 'https://evil.test/file.mp4'",
        "/embed/private" => "access denied",
        "/embed/stream" => "file: '/index.m3u8'",
        "/embed/busy" => return ("429 Too Many Requests", ""),
        _ => return ("404 Missing", ""),
    };
    ("200 OK", body)
}
fn serve(mut socket: TcpStream, offline: bool) -> io::Result<()> {
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let path = line.split_whitespace().nth(1).unwrap_or_default();
    let mut h = String::new();
    loop {
        let mut row = String::new();
        if reader.read_line(&mut row)? == 0 || row == "\r\n" {
            break;
        }
        h.push_str(&row.to_ascii_lowercase());
    }
    if line.starts_with("POST ") {
        let n = first(rx!(r"content-length: ([0-9]+)"), &h)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut bytes = vec![0; n];
        reader.read_exact(&mut bytes)?;
        h.push_str(&String::from_utf8_lossy(&bytes));
    }
    let (mut code, mut body) = if offline {
        ("404 Missing", "")
    } else {
        fixture(path, &h)
    };
    if body == "data" && h.contains("range: bytes=1-2") {
        code = "206 Partial Content\r\nContent-Range: bytes 1-2/4";
        body = "at";
    }
    let mime = if matches!(body, "data" | "at") {
        "application/octet-stream"
    } else {
        "text/html"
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
            .args(["--exact", "hosts_wave9_f::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W9F_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W9F_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name) in CASES {
        let url = Url::parse(raw)?;
        if mode == "offline" {
            assert_eq!(check(&url, &cancel), Err(Error::NotFound), "{site}");
            assert_eq!(open(&url, &cancel).err(), Some(Error::NotFound), "{site}");
            continue;
        }
        let result = info(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{site}");
        assert_eq!(meta.site, site);
        assert_eq!(meta.id, link_id(raw)?);
        assert_eq!(meta.canonical, raw);
        if site == "xchina.co" {
            assert_eq!(open(&url, &cancel).err(), Some(Error::Unsupported));
            continue;
        }
        let file = open(&url, &cancel)?;
        assert_eq!(file.name(), name);
        assert_eq!(file.size(), Some(4));
        let resume = site != "up2img.com" && !url.path().starts_with("/doc");
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(999),
            if !resume || matches!(site, "x.com" | "xxxbunker.com") {
                1
            } else {
                MAX_CHUNKS
            }
        );
        let mut data = Vec::new();
        download(&url, &cancel)?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{site}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let response = open_range(&file, &headers)?;
        assert_eq!(response.status().as_u16(), if resume { 206 } else { 200 });
        data.clear();
        response.into_body().read_to_end(&mut data)?;
        assert_eq!(data, if resume { &b"at"[..] } else { &b"data"[..] });
    }
    if mode == "online" {
        for (path, error) in [
            ("captcha", Error::CaptchaRequired),
            ("deleted", Error::NotFound),
            ("wait", wait(1800)),
            ("evil", Error::InvalidUrl),
            ("private", Error::Restricted),
            ("stream", Error::Unsupported),
            ("busy", Error::RateLimited(None)),
        ] {
            assert_eq!(
                open(
                    &Url::parse(&format!("https://videowood.tv/embed/{path}"))?,
                    &cancel
                )
                .err(),
                Some(error),
                "{path}"
            );
        }
    }
    Ok(())
}
#[test]
fn accounts() -> Test {
    for raw in [
        "https://21members.com/dummy/file/1",
        "https://x-art.com/videos/test",
        "https://udemy.com/lecture_id/1",
        "https://faphouse.com/videos/abc",
    ] {
        assert_eq!(
            check(&Url::parse(raw)?, &CancelToken::default()),
            Err(Error::AccountRequired)
        );
    }
    Ok(())
}
#[test]
fn placeholder_and_cancellation() -> Test {
    let mut bytes = vec![0; 106_684];
    bytes[..11].copy_from_slice(&[255, 216, 255, 192, 0, 17, 8, 1, 131, 2, 72]);
    assert!(media::placeholder(&bytes));
    bytes.push(0);
    assert!(!media::placeholder(&bytes));
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
