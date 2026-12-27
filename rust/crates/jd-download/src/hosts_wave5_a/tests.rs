use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str, Option<Error>)] = &[
    (
        "http://bestfile.io/en/A/file",
        "bestfile.io",
        "bestfile.io://A",
        "one.bin",
        None,
    ),
    (
        "https://zippyshare.day/A/file",
        "zippyshare.day",
        "zippyshare.day://A",
        "one.bin",
        None,
    ),
    (
        "https://edisk.sk/sk/stiahni/23/item.html",
        "edisk.cz",
        "edisk.cz://23",
        "item.bin",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://n-tv.de/mediathek/videos/a/b.html",
        "n-tv.de",
        "n-tv.de://a/b",
        "2024-02-01__n-tv_News.mp4",
        None,
    ),
    (
        "https://dropnshare.me/?d=ABCDEFGHIJ",
        "dropnshare.me",
        "dropnshare.me://ABCDEFGHIJ",
        "safe_file",
        None,
    ),
    (
        "https://watch.gxplayer.xyz/watch?v=12345678",
        "gxplayer.xyz",
        "gxplayer.xyz://12345678",
        "Title",
        Some(Error::Unsupported),
    ),
    (
        "https://tf1.fr/show/videos/test.html",
        "tf1.fr",
        "https://tf1.fr/show/videos/test.html",
        "Show.mp4",
        None,
    ),
    (
        "https://www.sugarsync.com/pf/D1_2",
        "sugarsync.com",
        "sugarsync.com://D1_2",
        "shared.bin",
        None,
    ),
    (
        "https://emuparadise.me/rom/Game/8-download-5",
        "emuparadise.me",
        "emuparadise.me://rom/8/file/5",
        "Game.zip",
        None,
    ),
    (
        "https://old-games.com/getfree/33",
        "old-games.com",
        "old-games.com://33",
        "33_Game",
        None,
    ),
    (
        "https://picdrop.com/user/album?file=0123456789abcdef0123456789abcdef",
        "picdrop.com",
        "picdrop.com://album_0123456789abcdef0123456789abcdef",
        "photo.jpg",
        None,
    ),
    (
        "https://vexfile.com/download/v123",
        "vexfile.com",
        "vexfile.com://v123",
        "video.mp4",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://opensubtitles.org/de/subtitles/55/a-b",
        "opensubtitles.org",
        "opensubtitles.org://55",
        "55_Test.zip",
        None,
    ),
    (
        "https://filehippo.com/de/download_app/",
        "filehippo.com",
        "filehippo.com://app",
        "app.exe 3",
        None,
    ),
    (
        "https://recurbate.xyz/play.php?video=77",
        "recu.me",
        "recu.me://77",
        "2023-05-04_Test_77.mp4",
        None,
    ),
    (
        "https://webshare.cz/#/file/abc/file-bin",
        "webshare.cz",
        "webshare.cz://abc",
        "file.bin",
        None,
    ),
];

#[test]
fn identities() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 23);
    for &(raw, site, id, _, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, id);
        let expected = match site {
            "edisk.cz" => "https://www.edisk.cz/download/23/item.html",
            "old-games.com" => "https://www.old-games.com/getfile/33",
            "opensubtitles.org" => "https://www.opensubtitles.org/en/subtitles/55",
            "recu.me" => "https://recu.me/video/77/play",
            "webshare.cz" => "https://webshare.cz/file/abc/",
            "bestfile.io" => "https://bestfile.io/en/A/file",
            _ => raw,
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
    }
    for d in ["recurbate.me", "recurbate.com", "recurbate.cc", "recu.me"] {
        assert_eq!(
            link_id(&format!("https://{d}/user/video/77"))?,
            "recu.me://77"
        );
    }
    for raw in [
        "https://webshare.cz/?fhash=1234567890",
        "https://a.webshare.cz/1234567890",
    ] {
        assert_eq!(link_id(raw)?, "webshare.cz://1234567890");
    }
    assert_eq!(
        link_id("https://edisk.eu/stahni/22/a.html")?,
        "edisk.cz://22"
    );
    assert_eq!(
        link_id("https://emuparadise.me/rom/Game/8-download")?,
        "emuparadise.me://rom/8"
    );
    for invalid in [
        "https://bdsmlr.com/post/123",
        "https://gxplayer.xyz/watch?v=12345678",
        "https://bestfile.io.evil.invalid/A/file",
        "https://user@bestfile.io/A/file",
        "https://recu.me:3000/video/123",
        "https://webshare.cz/file/",
        "https://picdrop.com/user/key?file=abc",
        "https://dropnshare.me/?d=SHORT",
    ] {
        assert!(!is_file(invalid));
        assert_eq!(canonical(invalid), Err(Error::InvalidUrl));
        assert_eq!(link_id(invalid), Err(Error::InvalidUrl));
        assert_eq!(site_host(invalid), None);
    }
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/en/A/file" | "/A/file" => {
            r#"<h1 class="filebox-title mb-1">one.bin</h1>File size:</strong>4 B<pre name="csrf-token" content="secret">"#
        }
        "/A/download/create" => r#"{"download_link":"/data"}"#,
        "/download/23/item.html" => "<h1>item.bin (4 B)</h1>data.filesId = 23;",
        "/mediathek/videos/a/b.html" => {
            r#"{"publishedAt":"2024-02-01","headline":"News","web-prog":"https://video.n-tv.de/data?filter=q"}"#
        }
        "/?d=ABCDEFGHIJ" => {
            r#"Dateiname<br /><strong>safe/file</strong>Dateigröße:<br />4<a href="https://dropnshare.me/data">DOWNLOAD</a>"#
        }
        "/watch?v=12345678" => "<title>Title</title>",
        "/show/videos/test.html" => r#"<meta name="name" content="Show"><div data-watid="123456">"#,
        "/get/webhtml/123456" => r#"{"hls":"https://tf1.fr/data"}"#,
        "/pf/D1_2" => r#"<input id="someValuesId" value="g">"#,
        "/dwr/call/plaincall/publicLinkPage.landingPagePublicLink.dwr" => {
            r#"{"jsonPublicFileName":"shared.bin","publicFileSize":"4","token":"test"}"#
        }
        p if p.starts_with("/pf/D1_2?_=0.") && p.ends_with("&token=test&customData=test") => "data",
        "/rom/Game/8-download-5" => {
            r#"<a href="/roms/get-download.php?gid=8">Download Game</a><font color="x"> - File Size: 1MB</font>"#
        }
        "/getfile/33" => "<title>Game (Download, 1 MB)</title>",
        "/getfree/33" => r#"<a href="https://dl.old-games.com/data">DOWNLOAD</a>var count = 0;"#,
        "/api/download/user:album" => {
            r#"{"status":"ready","downloadUrl":"https://picdrop.com/data?response-content-disposition=attachment%3B%20filename%3Dphoto.jpg"}"#
        }
        "/download/v123" => {
            r#"<div class="card-dt"><h4>video.mp4</h4><a href="/go" class="generate-link blocked">"#
        }
        "/" => "start",
        "/subtitles/55/a-b" => {
            r#"<a href="/en/download/sub/55"><span itemprop="name">Test</span>4 Bytes"#
        }
        "/de/download_app/" => {
            r#"Filename</dt><dd>app.exe</dd><p data-qa="program-version">3</p>(4 bytes)<a href="/download_app/download/" data-meta="download-free-version">"#
        }
        "/download_app/download/" => "/download_app/post_download/?dt=internalDownload",
        "/download_app/post_download/?dt=internalDownload" => {
            r#"data-dw-type="internalDownload" data-dw-token="secret""#
        }
        "/video/77/play" => {
            r#"show on 2023-05-04 20:31<a class="performer" href="/performer/Test" data-video-id="77" data-token="tok">"#
        }
        "/api/video/77?token=tok" => r#"<source src="https://recu.me/data" type="video/mp4" />"#,
        "/api/file_info/" => "<status>OK</status><name>file.bin</name><size>4</size>",
        "/api/file_link/" => "<link>https://webshare.cz/data</link>",
        "/roms/get-download.php?gid=8"
        | "/data"
        | "/download-launch/?token=secret"
        | "/en/download/sub/55"
        | "/data?response-content-disposition=attachment%3B%20filename%3Dphoto.jpg" => "data",
        "/bad.mp4" => "<html>blocked</html>",
        "/jump.mp4" => "jump",
        "/playlist" => "#EXTM3U",
        "/denied/file" => "premium only",
        "/challenge/file" => "g-recaptcha-response",
        "/mediathek/videos/a/hls.html" => r#"videoM3u8: "/apple/index.m3u8""#,
        "/video/11/play" => "shall_subscribe",
        "/download_paid/" => r#"data-dw-type="buyDownload""#,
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
        "/api/download/user:album" => {
            assert!(line.starts_with("PUT "));
            assert!(payload.contains("0123456789abcdef0123456789abcdef"));
        }
        "/A/download/create" => {
            assert!(line.starts_with("POST "));
            assert!(headers.contains("x-csrf-token: secret"));
            assert!(headers.contains("cookie: jsessionid=abc"));
        }
        "/api/file_info/" | "/api/file_link/" => assert_eq!(payload, "ident=abc&wst="),
        "/subtitles/55/a-b" => assert!(headers.contains("weblang=en")),
        "/dwr/call/plaincall/publicLinkPage.landingPagePublicLink.dwr" => {
            assert!(payload.contains("httpSessionId=abc"));
        }
        _ => {}
    }
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/jump.mp4" {
        "302 Found\r\nLocation: https://webshare.cz/data"
    } else if body.is_empty() {
        "404 Missing"
    } else {
        "200 OK"
    };
    let mime = if body == "data" || matches!(path, "/bad.mp4" | "/playlist") {
        "application/octet-stream"
    } else {
        "text/html"
    };
    let body = if partial && body == "data" {
        "at"
    } else {
        body
    };
    write!(
        socket,
        "HTTP/1.1 {code}\r\nSet-Cookie: JSESSIONID=abc; Path=/\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}",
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
            .args(["--exact", "hosts_wave5_a::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W5A_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W5A_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name, error) in CASES {
        let u = Url::parse(raw)?;
        let result = check(&u, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{raw}");
            continue;
        }
        assert!(result.is_ok(), "{raw} {result:?}");
        let info = result?;
        assert_eq!(info.site, site);
        assert_eq!(info.name, name, "{raw}");
        if matches!(
            site,
            "bestfile.io"
                | "zippyshare.day"
                | "dropnshare.me"
                | "edisk.cz"
                | "opensubtitles.org"
                | "sugarsync.com"
                | "filehippo.com"
                | "webshare.cz"
        ) {
            assert_eq!(info.size, Some(4), "{raw}");
        }
        assert_eq!(
            info.resumable,
            !matches!(site, "webshare.cz" | "sugarsync.com" | "opensubtitles.org")
        );
        let resolved = File::resolve(&u, &cancel);
        if let Some(e) = error {
            assert_eq!(resolved.err(), Some(e), "{raw}");
            continue;
        }
        let file = resolved?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), info.id);
        let mut data = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{raw}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        data.clear();
        file.get(&Client::new()?, &headers)?
            .into_body()
            .read_to_end(&mut data)?;
        let expected: &[u8] = if file.resumable() { b"at" } else { b"data" };
        assert_eq!(data, expected, "{raw}");
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (raw, error) in [
        ("https://bestfile.io/denied/file", Error::AccountRequired),
        ("https://bestfile.io/challenge/file", Error::CaptchaRequired),
        (
            "https://n-tv.de/mediathek/videos/a/hls.html",
            Error::Unsupported,
        ),
        ("https://recu.me/video/11", wait(600)),
        ("https://filehippo.com/download_paid/", Error::Restricted),
        ("https://bdsmlr.com/post/1", Error::InvalidUrl),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(raw)?, cancel).err(),
            Some(error),
            "{raw}"
        );
    }
    let mut f = File::resolve(&Url::parse(CASES[0].0)?, cancel)?;
    for (path, e) in [
        ("/jump.mp4", Error::InvalidUrl),
        ("/bad.mp4", Error::Protocol),
        ("/playlist", Error::Unsupported),
    ] {
        f.media = f.referer.join(path)?;
        assert_eq!(f.download(net, &HeaderMap::new()).err(), Some(e));
    }
    Ok(())
}

#[test]
fn restrictions() -> Test {
    for (site, msg, e) in [
        (
            "webshare.cz",
            "<code>FILE_INFO_FATAL_1</code>",
            Error::NotFound,
        ),
        ("webshare.cz", "<password>1</password>", Error::Restricted),
        ("webshare.cz", "<code>FILE_LINK_FATAL_5</code>", wait(180)),
        (
            "dropnshare.me",
            "Leider sind aktuell keine freien Downloadslots",
            wait(300),
        ),
        ("dropnshare.me", "Datei gesperrt", Error::NotFound),
        ("edisk.cz", "This file does not exist", Error::NotFound),
        ("sugarsync.com", "error_no_public\"", Error::NotFound),
        ("gxplayer.xyz", "Video is not found", Error::NotFound),
        (
            "emuparadise.me",
            "Unforunately this file has been removed",
            Error::NotFound,
        ),
        (
            "old-games.com",
            "Download limit exceeded",
            Error::RateLimited(None),
        ),
        (
            "opensubtitles.org",
            "<form name=\"recaptcha2\">",
            Error::CaptchaRequired,
        ),
        ("filehippo.com", "<h1>404 Error</h1>", Error::NotFound),
        ("recu.me", "RecuSec Access Forbidden", wait(300)),
    ] {
        assert_eq!(network::errors(site, msg), Err(e));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
