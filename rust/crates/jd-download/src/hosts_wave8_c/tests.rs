use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
type Case = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<u64>,
    usize,
);
const CASES: &[Case] = &[
    (
        "http://filehorst.de/d/A",
        "filehorst.de",
        "A",
        "A & B.zip",
        Some(4),
        1,
    ),
    (
        "https://5mod-file.ru/download/file/2.php",
        "5mod-file.ru",
        "2",
        "mod.zip",
        Some(1500),
        1,
    ),
    (
        "https://poopeegirls.com/v-3-name.html",
        "poopeegirls.com",
        "",
        "Clip.flv",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://xpornium.net/embed/a4",
        "xpornium.net",
        "a4",
        "a4.mp4",
        None,
        1,
    ),
    (
        "https://fuqer.com/nuevo/player/embed.php?key=5",
        "fuqer.com",
        "5",
        "my clip.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://moviefap.com/videos/abc/test.html",
        "moviefap.com",
        "",
        "Movie.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "decryptedforFEmbedHosterPlugin://fembed.com/v/A_7#label=720p",
        "fembed.com",
        "A_7/720p/null",
        "Film-720p.mp4",
        Some(4),
        1,
    ),
    (
        "https://pstream.net/v/AB",
        "pstream.net",
        "AB",
        "Live.mp4",
        Some(4000),
        MAX_CHUNKS,
    ),
    (
        "https://freefuckvidz.com/free-porn/9",
        "freefuckvidz.com",
        "9",
        "Nine.mp4",
        None,
        MAX_CHUNKS,
    ),
    (
        "http://gloriadecrypted.tv/10",
        "gloria.tv",
        "",
        "Ten.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://trainbit.com/files/11/a.zip",
        "trainbit.com",
        "11",
        "a.zip",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://webmshare.com/B12",
        "webmshare.com",
        "B12",
        "Twelve.webm",
        Some(4),
        1,
    ),
    (
        "https://ancensored.com/clip/Some-Title/An-Actor/abcdefabcdefabcdefabcdef",
        "ancensored.com",
        "abcdefabcdefabcdefabcdef",
        "An Actor - Some Title.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://bajafiles.com/f/A-14",
        "espafiles.com",
        "A-14",
        "Archive.zip",
        Some(4),
        2,
    ),
    (
        "https://pornziz.com/video/demo-15.html",
        "pornziz.com",
        "15",
        "Demo.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://my-files.ru/A16",
        "my-files.su",
        "A16",
        "File.bin",
        Some(1_500_000),
        10,
    ),
    (
        "https://trainbit.com/files/17/raw",
        "trainbit.com",
        "17",
        "payload.zip",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://xnhub.com/embed/18",
        "xnhub.com",
        "18",
        "18.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://moviefap.com/embedding_player/embedding_feed.php?viewkey=feed",
        "moviefap.com",
        "",
        "feed.flv",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://fembed.net/f/quality#label=1080p",
        "fembed.net",
        "quality/1080p/null",
        "quality-1080p.mp4",
        Some(4),
        1,
    ),
];
#[test]
fn urls() -> Test {
    let cancel = CancelToken::default();
    cancel.cancel();
    for &(raw, site, id, _, _, _) in CASES {
        let expected = match site {
            "filehorst.de" => "https://filehorst.de/download.php?file=A",
            "xpornium.net" => "https://xpornium.net/watch/a4",
            "fembed.com" => "https://fembed.com/v/A_7#label=720p",
            "pstream.net" => "https://www.pstream.net/e/AB",
            "espafiles.com" => "https://espafiles.com/f/A-14",
            "my-files.su" => "https://my-files.su/A16",
            _ => raw,
        };
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
        assert_eq!(
            link_id(raw)?,
            if id.is_empty() {
                expected.to_owned()
            } else {
                format!("{site}://{id}")
            }
        );
        assert_eq!(info(&Url::parse(raw)?, &cancel), Err(Error::Cancelled));
    }
    assert_eq!(
        link_id("https://www.fuqer.com/videos/my-clip-5.html")?,
        "fuqer.com://5"
    );
    for &domain in ALL_DOMAINS.iter().filter(|d| links::is_fembed(d)) {
        let raw = format!("decryptedforFEmbedHosterPlugin://{domain}/f/abc#label=720p");
        assert_eq!(site_host(&raw), Some(domain));
        assert_eq!(link_id(&raw)?, format!("{domain}://abc/720p/null"));
    }
    for bad in [
        "https://filehorst.de.evil.org/d/a",
        "https://user@xnhub.com/embed/1",
        "https://my-files.ru:8080/a",
        "https://pornziz.com/embed/1",
        "https://5mod-file.ru/download/file/a.php",
        "https://ancensored.com/clip/a/b/abc",
        "https://gloria.tv/10",
        "https://fembed.com/v/test",
        "https://xnhub.com/video/a.html",
        "https://foo.webmshare.com/1",
        "decryptedforFEmbedHosterPlugin://trainbit.com/files/2/a",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/download.php?file=A" => {
            r#"<td>Dateiname:</td><td>A &amp; B.zip</td><td>Dateigröße:</td><td>4 B</td><td>MD5:</td><td>8d777f385d3dfec8815d20f7496026dc</td><script>downloadWait(0, "test")</script>"#
        }
        "/downloadQueue.php?file=A&fhuid=test" => r#""downloadNow.php?id=1&amp;x=2""#,
        "/download/file/2.php" => {
            r#"<a href='dir/mod.zip' class='download'>Скачать 1.50 KB</a><form action="/trap"></form><form action="/index.php" method="post"><input name="key" value="a+b"></form>"#
        }
        "/v-3-name.html" => {
            "<title>Clip - Pooping and pissing girls, scat porn videos. PooPeeGirls.Com</title>'video': 'https://cdn.poopeegirls.com/data.flv'"
        }
        "/watch/a4" => "available",
        "/embed/a4" => "XPSYS('aHR0cHM6Ly94cG9ybml1bS5uZXQvZGF0YQ==')",
        "/nuevo/player/embed.php?key=5" => {
            r#"/videos/my-clip-5.html <source src="https://fuqer.com/data" type="video/mp4">"#
        }
        "/videos/abc/test.html" => {
            r#"<div id="view_title"><h1>Movie</h1>flashvars.config = escape("https://moviefap.com/config");"#
        }
        "/config" => {
            "<res>240p</res><videoLink>//moviefap.com/trap</videoLink><res>1080p</res><videoLink>//moviefap.com/data.mp4</videoLink>"
        }
        "/v/A_7" => "<title>Player</title>",
        "/f/A_7" => "<title>Film - Free download</title>",
        "/api/source/A_7" => {
            r#"{"success":true,"data":[{"label":"360p","file":"/trap"},{"label":"720p","file":"/data","type":"mp4"}]}"#
        }
        "/e/AB" => {
            r#"<meta name="og:title" content="Live">File Size:<br> 4 KB<video src="/m/master.m3u8">"#
        }
        "/free-porn/9" => {
            r#"<title>Nine</title>"low":"https://freefuckvidz.com/trap","720p",url:"https://freefuckvidz.com/data""#
        }
        "/main" => "ready",
        "/files/11/a.zip" => {
            r#"<span class="badge badge-success mb-3">4 B</span><form action="/trap"></form><form id="form1" method="post" action="/confirm"><input name="key" value="a+b"></form>"#
        }
        "/confirm" => r#"<a href="https://trainbit.com/data" id="downloadlink">"#,
        "/B12" => {
            r#"<form id="is_adult" action="/adult" method="post"><input name="key" value="a+b"></form>"#
        }
        "/adult" => r#"<meta property="og:title" content="Twelve — webmshare"> /play/B12"#,
        "/clip/Some-Title/An-Actor/abcdefabcdefabcdefabcdef" => {
            r#"<source type="video/mp4" src="/trap"> data: {hash: 'abc'}"#
        }
        "/video/get-link" => r#"{"src":"https:\/\/ancensored.com\/data"}"#,
        "/f/A-14" => "<span>Nombre :</span>Archive.zip<li><span>Size :</span>4 B</li>",
        "/video/demo-15.html" => r#"<iframe src="https://xnhub.com/embed/15"></iframe>"#,
        "/embed/15" => {
            r#"<meta property="og:title" content="Demo"><iframe src="/inner" allowfullscreen></iframe>"#
        }
        "/inner" | "/embed/18" => r#"<source src="https://xnhub.com/data">"#,
        "/A16" => {
            r#"FileProperties<h2 itemprop="name" class="breakword">File.bin</h2>Размер файла: 1,50 Мбайт<br>Контрольная сумма файла: 8d777f385d3dfec8815d20f7496026dc "https://my-files.su/Save/data""#
        }
        "/embedding_player/embedding_feed.php?viewkey=feed" => {
            "<file>http://moviefap.com/clip.fid</file>"
        }
        "/f/quality" => r#"<source src="/data" type="video/mp4" title="1080p">"#,
        "/data"
        | "/data.mp4"
        | "/data.flv"
        | "/downloadNow.php?id=1&x=2"
        | "/index.php"
        | "/files/17/raw"
        | "/download-webm/B12"
        | "/get/A-14"
        | "/Save/data"
        | "/clip.fid" => "data",
        _ => failure(path),
    }
}
fn failure(path: &str) -> &'static str {
    match path {
        "/download.php?file=bad" => "Fehler: Die angegebene Datei wurde nicht gefunden",
        "/download/file/404.php" => ">Файл не найден",
        "/v-4-gone.html" => "404.html",
        "/watch/bad" => r#"<div class="error">"#,
        "/videos/test/private.html" => "This video is set to private",
        "/free-porn/410" => ">Removed from Free Fuck",
        "/files/12/deleted" => "Desired folder owner account is disabled",
        "/embed/22" => "Invalid Video ID",
        "/deleted" => "FileProperties Файл был удалён",
        "/f/captcha" => "<div class='g-recaptcha'>",
        "/f/busy" => "busy",
        "/f/blocked" => "Access denied",
        "/f/bad" => "ok",
        "/gone" | "/get/bad" => "missing",
        "/video/bad-1.html" => r#"<source src="https://evil.invalid/file">"#,
        "/video/hls-2.html" => r#"<source src="https://xnhub.com/m.m3u8">"#,
        "/free-porn/8" => r#"<title>Eight</title>"720p":"https://freefuckvidz.com/limited""#,
        "/limited" => "denied",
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
    match path {
        "/download-webm/B12" => assert!(headers.contains("cookie: confirmed=yes")),
        "/index.php" | "/confirm" | "/adult" => {
            assert!(line.starts_with("POST "));
            assert_eq!(payload, "key=a%2Bb");
        }
        "/video/get-link" => {
            assert_eq!(payload, "hash=abc");
            assert!(headers.contains("x-requested-with: xmlhttprequest"));
        }
        "/api/source/A_7" => assert!(line.starts_with("POST ")),
        _ => {}
    }
    let body = fixture(path);
    let code = if offline {
        "404 Missing"
    } else {
        match path {
            "/adult" => "200 OK\r\nSet-Cookie: confirmed=yes; Path=/; Secure",
            "/limited" => "401 Unauthorized",
            "/get/bad" => "404 Missing",
            "/files/17/raw" if !partial => {
                "200 OK\r\nContent-Disposition: attachment; filename=payload.zip"
            }
            "/f/busy" => "429 Busy\r\nRetry-After: 33",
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
            .args(["--exact", "hosts_wave8_c::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W8C_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W8C_TEST") else {
        return Ok(());
    };
    let cancel = CancelToken::default();
    for &(raw, site, _, name, count, chunks) in CASES {
        eprintln!("{raw}");
        let url = Url::parse(raw)?;
        let file = if site == "gloria.tv" {
            assert_eq!(check(&url, &cancel), Err(Error::Unsupported));
            let f = File::gloria(
                &url,
                &Url::parse("https://gloria.tv/main")?,
                &Url::parse("https://gloria.tv/data")?,
                name,
                count,
                &cancel,
            );
            if mode == "offline" {
                assert_eq!(f.err(), Some(Error::NotFound));
                continue;
            }
            let file = f?;
            let mut full = Vec::new();
            file.download(&Net::new(scope()).map_err(Error::from)?, &HeaderMap::new())?
                .body_mut()
                .read_to_end(&mut full)?;
            assert_eq!(full, b"data");
            file
        } else {
            let meta = info(&url, &cancel);
            if mode == "offline" {
                assert_eq!(meta, Err(Error::NotFound));
                continue;
            }
            let meta = meta?;
            assert_eq!(meta.name, name);
            assert_eq!(meta.size, count);
            if matches!(site, "filehorst.de" | "my-files.su") {
                assert_eq!(
                    meta.md5.as_deref(),
                    Some("8d777f385d3dfec8815d20f7496026dc")
                );
            }
            if site == "pstream.net" {
                assert_eq!(open(&url, &cancel).err(), Some(Error::Unsupported));
                continue;
            }
            let mut full = Vec::new();
            download(&url, &cancel)?.body_mut().read_to_end(&mut full)?;
            assert_eq!(full, b"data");
            open(&url, &cancel)?
        };
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), link_id(raw)?);
        assert_eq!(file.max_chunks(30), chunks);
        assert!(file.resumable());
        let mut range = open_range(&file, 1, 2)?;
        assert_eq!(range.status(), 206);
        let mut bytes = Vec::new();
        range.body_mut().read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"at");
    }
    if mode == "online" {
        restrictions()?;
    }
    Ok(())
}
fn restrictions() -> Test {
    for (path, error) in [
        ("filehorst.de/d/bad", Error::NotFound),
        ("5mod-file.ru/download/file/404.php", Error::NotFound),
        ("poopeegirls.com/v-4-gone.html", Error::NotFound),
        ("xpornium.net/embed/bad", Error::NotFound),
        (
            "moviefap.com/videos/test/private.html",
            Error::AccountRequired,
        ),
        ("freefuckvidz.com/free-porn/410", Error::NotFound),
        ("trainbit.com/files/12/deleted", Error::NotFound),
        ("webmshare.com/gone", Error::NotFound),
        ("xnhub.com/embed/22", Error::NotFound),
        ("my-files.su/deleted", Error::NotFound),
        ("espafiles.com/f/captcha", Error::CaptchaRequired),
        ("espafiles.com/f/busy", wait(33)),
        ("espafiles.com/f/blocked", Error::Restricted),
        ("espafiles.com/f/bad", wait(3600)),
        ("xnhub.com/video/bad-1.html", Error::InvalidUrl),
        ("xnhub.com/video/hls-2.html", Error::Unsupported),
        ("freefuckvidz.com/free-porn/8", Error::RateLimited(None)),
    ] {
        assert_eq!(
            download(
                &Url::parse(&format!("https://{path}"))?,
                &CancelToken::default()
            )
            .err(),
            Some(error),
            "{path}"
        );
    }
    Ok(())
}
