use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str)] = &[
    ("www.instagram.com/p/Ab_1/", "instagram.com", "Ab_1.jpg"),
    (
        "www.iwara.tv/videos/abc",
        "iwara.tv",
        "2023-02-01_Jane Sky.mp4",
    ),
    ("iwara.ai/image/X", "iwara.tv", "X_Flower.png"),
    (
        "video.amiga-ng.org/w/X-1",
        "video.amiga-ng.org",
        "2024-06-18_video_amiga-ng_org_a_Demo.mp4",
    ),
    (
        "joinpeertube.org/videos/embed/fallback",
        "joinpeertube.org",
        "fallback.mp4",
    ),
    (
        "julesjordan.com/members/movies/one-two.html",
        "julesjordan.com",
        "one two.mp4",
    ),
    ("kamababa.com/one-two/", "kamababax.com", "one two.mp4"),
    (
        "kemono.party/test/user/12/post/99",
        "kemono.cr",
        "Cloud.jpg",
    ),
    (
        "downloads.khinsider.com/audio/song.mp3",
        "khinsider.com",
        "song.mp3",
    ),
    ("kink.com/shoot/42", "kink.com", "42_River.mp4"),
    (
        "app.koofr.net/links/abc?path=%2Fdir%2Fa.txt",
        "koofr.net",
        "a.txt",
    ),
    (
        "libgen.li/ads.php?md5=abcdef0123456789abcdef0123456789",
        "libgen.li",
        "A - Book",
    ),
    (
        "liteapks.com/download/tool-22/33",
        "liteapks.com",
        "Tool.apk",
    ),
    (
        "public.livedrive.com/portal/public-shares/test/file/*_MTIz",
        "livedrive.com",
        "File.pdf",
    ),
    (
        "majorgeeks.com/mg/getmirror/tool,1.html",
        "majorgeeks.com",
        "tool_1",
    ),
    (
        "massengeschmack.tv/dlr/a/best.mp4",
        "massengeschmack.tv",
        "best.mp4",
    ),
    ("meocloud.pt/link/abc/foo.txt", "meocloud.pt", "foo.txt"),
];
fn url(s: &str) -> Result<Url, url::ParseError> {
    Url::parse(&format!("https://{s}"))
}
#[test]
fn routing() -> Test {
    let domains = ALL_DOMAINS
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    for d in domains {
        assert!(rx!(r"^(?:[a-z0-9-]+\.)+[a-z]{2,}$").is_match(d) && d == d.to_ascii_lowercase());
    }
    for &d in &ALL_DOMAINS[domains::OTHER..] {
        assert_eq!(site_host(&format!("https://{d}/videos/watch/123")), Some(d));
    }
    for &(raw, site, _) in CASES {
        let u = url(raw)?;
        assert_eq!(site_host(u.as_str()), Some(site), "{raw}");
        assert_eq!(canonical(&format!("http://{raw}#a"))?, u.as_str());
    }
    for (raw, key) in [
        ("koofr.eu/links/abc?path=%2F%2Fx", "koofr://abc_%2Fx"),
        ("trollvids.com/video/abc", "iwara.tv://abc"),
        ("liteapks.com/download/a-1/5", "liteapks.com://1_5"),
        (
            "majorgeeks.com/mg/get/tool,4.html",
            "majorgeeks.com://tool_4",
        ),
        (
            "megacrypter.noestasinvitado.com/%21a%21b",
            "https://megacrypter.noestasinvitado.com/!a!b",
        ),
        ("kink.com/shoot/42", "kink.com://42"),
        (
            "instagram.com/p/abc?tracking=1",
            "https://instagram.com/p/abc/",
        ),
    ] {
        assert_eq!(link_id(url(raw)?.as_str())?, key);
    }
    for s in [
        "leechpub.com/file/123",
        "forum.lewdweb.net/threads/123",
        "khinsider.com/cp/add_album/4",
        "koofr.net/links/123",
        "kamababa.com/tag/",
        "libgen.li/ads.php?md5=1",
        "kink.com.evil.invalid/shoot/1",
        "user@kink.com/shoot/1",
        "kink.com:1234/shoot/1",
        "unknown.invalid/w/test",
        "instagram.com/reel/1/",
        "livedrive.com/portal/public-shares/test/file/*_MTIz",
    ] {
        assert!(!is_file(url(s)?.as_str()), "{s}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/p/Ab_1/" => r#"<meta property="og:image" content="https://cdninstagram.com/data">"#,
        "/video/abc" => {
            r#"{"title":"Sky","user":{"name":"Jane"},"createdAt":"2023-02-01T00:00:00Z","file":{"size":4},"fileUrl":"https://filesq.iwara.tv/source/abc?expires=10"}"#
        }
        "/source/abc?expires=10" if h.contains("x-version: ") => {
            r#"[{"name":"360p","src":{"view":"/bad"}},{"name":"Source","src":{"view":"//filesq.iwara.tv/data"}}]"#
        }
        "/image/X" => r#"{"title":"Flower","files":[{"name":"x.png","id":"1","size":4}]}"#,
        "/api/v1/videos/X-1" => {
            r#"{"name":"Demo","account":{"name":"a"},"createdAt":"2024-06-18","files":[{"fileDownloadUrl":"/data","size":4},{"fileDownloadUrl":"/bad"}]}"#
        }
        "/api/v1/videos/fallback" => {
            r#"{"files":[],"streamingPlaylists":[{"files":[{"fileDownloadUrl":"/data","size":4}]}]}"#
        }
        "/trial/movies/one-two.html" => {
            r#"movie["a"]["b"] = {"movie_width":800,"path":"/data"}; movie["a"]["c"] = {"movie_width":400,"path":"/bad"}"#
        }
        "/one-two/" => {
            r#"<section class="video-player"><source src="https://kamababax.com/data" type="video/mp4">"#
        }
        "/api/v1/test/user/12/post/99" => {
            r#"{"post":{"file":{"name":"Cloud.jpg","path":"/img.jpg"}}}"#
        }
        "/shoot/42" => {
            r#"<div data-setup="{&quot;title&quot;:&quot;River&quot;,&quot;trailer&quot;:{&quot;sources&quot;:[{&quot;resolution&quot;:720,&quot;url&quot;:&quot;/data&quot;}]}}">"#
        }
        "/ads.php?md5=abcdef0123456789abcdef0123456789" => {
            r#"author = {A} title = {Book} (4 B) <a href="/get.php?md5=abcdef0123456789abcdef0123456789">"#
        }
        "/download/tool-22/33" => {
            r#"<a href="https://liteapks.com/Tool.apk" download><span id="download-size-label">(4 B)</span>"#
        }
        "/portal/account/sharing/withme/test/files/123?includePublicShares=true&includePrivateShares=false" => {
            r#"{"deleted":false,"name":"File.pdf","size":4}"#
        }
        "/mg/getmirror/tool,1.html" => r#"<a href="/index.php?ct=files&action=download&id=1">"#,
        "/index.php?ct=files&action=download&id=1" => return ("302 Found\r\nLocation: /data", ""),
        "/link/abc/foo.txt" => r#"<input class="pick_file" value="/foo.txt">"#,
        "/api" if h.contains("!ab") && h.contains("application/json") => {
            r#"{"name":"notes.txt","size":"4"}"#
        }
        "/api" if h.contains("!gone") => r#"{"error":3}"#,
        "/api/v1/videos/evil" => r#"{"files":[{"fileDownloadUrl":"https://share.tube/data"}]}"#,
        "/api/v1/videos/list" => r#"{"streamingPlaylists":[{"playlistUrl":"/file.m3u8"}]}"#,
        "/video/locked" => r#"{"private":true}"#,
        "/shoot/11" => "g-recaptcha",
        "/shoot/12" => "please wait 7 seconds",
        "/link/a/secret" => r#"<input name="passwd">"#,
        "/dlr/a/best.mp4"
        | "/data"
        | "/data/img.jpg"
        | "/audio/song.mp3"
        | "/Tool.apk"
        | "/image/large/1/x.png"
        | "/content/links/abc/files/get/a.txt?path=%2Fdir%2Fa.txt"
        | "/webservice/accounts/-1/sharing/withme/test/content/file/123"
        | "/get.php?md5=abcdef0123456789abcdef0123456789"
        | "/dl/download/abc/foo.txt?public=abc&download=true" => "data",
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
            .args(["--exact", "hosts_wave9_c::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W9C_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W9C_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name) in CASES {
        let u = url(raw)?;
        if mode == "offline" {
            assert_eq!(check(&u, &cancel), Err(Error::NotFound), "{raw}");
            continue;
        }
        let meta = info(&u, &cancel);
        assert!(meta.is_ok(), "{raw}: {meta:?}");
        let meta = meta?;
        assert_eq!(meta.site, site);
        assert_eq!(meta.name, name, "{raw}");
        assert_eq!(meta.id, link_id(u.as_str())?);
        let file = open(&u, &cancel)?;
        assert_eq!(file.name(), name, "{raw}");
        assert_eq!(file.size(), Some(4), "{raw}");
        let resume = !matches!(site, "libgen.li" | "livedrive.com");
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(99),
            if !resume || matches!(site, "instagram.com" | "kemono.cr" | "massengeschmack.tv") {
                1
            } else {
                MAX_CHUNKS
            }
        );
        let mut data = Vec::new();
        download(&u, &cancel)?.into_body().read_to_end(&mut data)?;
        assert_eq!(data, b"data");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let r = open_range(&file, &headers)?;
        assert_eq!(r.status().as_u16(), if resume { 206 } else { 200 });
    }
    if mode == "online" {
        assert_eq!(
            check(&url("megacrypter.noestasinvitado.com/%21ab")?, &cancel)?.name,
            "notes.txt"
        );
        for (raw, e) in [
            ("megacrypter.noestasinvitado.com/!ab", Error::Unsupported),
            ("megacrypter.noestasinvitado.com/!gone", Error::NotFound),
            ("joinpeertube.org/w/evil", Error::InvalidUrl),
            ("joinpeertube.org/w/list", Error::Unsupported),
            ("iwara.tv/video/locked", Error::AccountRequired),
            ("kink.com/shoot/11", Error::CaptchaRequired),
            ("kink.com/shoot/12", wait(7)),
            ("meocloud.pt/link/a/secret", Error::Restricted),
            ("massengeschmack.tv/dlr/a/file.m3u8", Error::Unsupported),
        ] {
            assert_eq!(open(&url(raw)?, &cancel).err(), Some(e), "{raw}");
        }
        cancel.cancel();
        assert_eq!(check(&url(CASES[0].0)?, &cancel), Err(Error::Cancelled));
    }
    Ok(())
}
