use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, usize)] = &[
    ("chomikuj.pl/u/book,11.pdf", "chomikuj.pl", "book.pdf", 0),
    ("ctfile.com/f/1-2-ab", "ctfile.com", "Archive.zip", 1),
    (
        "cdn.cum.st/media/abc/item.mp4",
        "cum.st",
        "item.mp4",
        MAX_CHUNKS,
    ),
    ("cyberdrop.cr/f/A3", "cyberdrop.cr", "Art.png", 1),
    (
        "www.facebook.com/watch/?v=45",
        "facebook.com",
        "Video_45.mp4",
        MAX_CHUNKS,
    ),
    (
        "facebook.com/photo.php?fbid=46",
        "facebook.com",
        "Sun_46.jpg",
        1,
    ),
    (
        "fastdownloader.42web.io/download.php?h=abc/One.zip",
        "fastdownloader.42web.io",
        "One.zip",
        4,
    ),
    (
        "fileconvoy.com/gf.php?id=abcd",
        "fileconvoy.com",
        "File.txt",
        0,
    ),
    (
        "freeviewmovies.com/embed/5/",
        "freeviewmovies.com",
        "good film.mp4",
        MAX_CHUNKS,
    ),
    (
        "cdn.cloudfront.net/FunimationStoreFront/7/Japanese/ep.srt?sig=ABC",
        "funimation.com",
        "ep.srt",
        1,
    ),
    ("gopro.com/downloadfree/X/source", "gopro.com", "G01.MP4", 5),
    (
        "mirror.workers.dev/0:/Books/test%20file.pdf",
        "workers.dev",
        "test file.pdf",
        MAX_CHUNKS,
    ),
    (
        "hentaidude.com/test-episode-9/",
        "hentaidude.com",
        "Sample.mp4",
        20,
    ),
    (
        "www.hentai-foundry.com/pictures/user/test/55/Field",
        "hentai-foundry.com",
        "Field_55.png",
        0,
    ),
    (
        "www.hentai-foundry.com/stories/user/test/56/Story.pdf",
        "hentai-foundry.com",
        "56_Story.pdf",
        0,
    ),
    (
        "imagefap.com/video.php?vid=20",
        "imagefap.com",
        "Test.mp4",
        MAX_CHUNKS,
    ),
    ("imagefap.com/photo/21/", "imagefap.com", "A.jpg", 0),
    ("imagenetz.de/AbC", "imagenetz.de", "Example.txt", 0),
    (
        "imageshack.com/i/AB12",
        "imageshack.com",
        "Artist - Set_Frame.png",
        1,
    ),
];
#[test]
fn routing() -> Test {
    for &(raw, site, _, _) in CASES {
        let url = format!("https://{raw}");
        assert_eq!(site_host(&url), Some(site), "{url}");
        assert_eq!(canonical(&format!("http://{raw}#unchecked"))?, url);
    }
    for (raw, expected) in [
        ("ctdisk.com/fs/1-2", "ctfile.com:///user/1/file/2"),
        ("n802.com/file/1-2", "ctfile.com:///user/1/file/2"),
        ("imageshack.us/f/abc", "imageshackcom://image/abc"),
        ("cyberdrop.me/e/a", "cyberdrop://e/a"),
        ("facebook.com/u/videos/33/", "facebook.com://33/video"),
        ("facebook.com/u/photos/a.1/33", "facebook.com://33/photo"),
        (
            "gopro.com/downloadpremium/abc/source/3",
            "gopro.com://abc/source/3",
        ),
        (
            "imagenetz.de/vor-download.php?shortkey=123",
            "imagenetz.de://vor-download.php?shortkey=123",
        ),
        ("8tracks.com/artist/mix", "https://8tracks.com/artist/mix"),
        (
            "czechav.com/members/gallery/test/",
            "https://czechav.com/members/gallery/test/",
        ),
        (
            "cum.st/creators/a/1/dm/a-b",
            "https://cum.st/creators/a/1/dm/a-b",
        ),
    ] {
        assert_eq!(link_id(&format!("https://{raw}"))?, expected);
    }
    assert_eq!(
        canonical("http://cyberdrop.to/f/X")?,
        "https://cyberdrop.cr/f/X"
    );
    assert_eq!(
        canonical("http://imageshack.us/i/ABC")?,
        "https://imageshack.com/i/ABC"
    );
    for bad in [
        "https://imageshack.us.example/i/abc",
        "https://cyberdrop.me/a/a1",
        "https://user@ctfile.com/f/1-2",
        "https://ctfile.com:9999/f/1-2",
        "ftp://imagenetz.de/ab",
        "https://fileconvoy.com/dfl.php?id=a",
        "https://8tracksdecrypted.com/123",
        "https://example.workers.dev/folder/",
        "https://test.cloudfront.net/unrelated.mp4",
        "https://imagefap.com/gallery/21",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    let unique: std::collections::HashSet<_> = ALL_DOMAINS.iter().collect();
    assert_eq!(unique.len(), ALL_DOMAINS.len());
    assert!(
        ALL_DOMAINS
            .iter()
            .all(|s| s.to_ascii_lowercase() == *s && !s.contains("decrypted"))
    );
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/u/book,11.pdf" => r#"<meta property="og:title" content="book.pdf"><p class="fileSize">4 B</p><input name="__RequestVerificationToken" type="hidden" value="test">11"#,
        "/action/License/DownloadContext" if h.contains("FileId=11&__RequestVerificationToken=test") => r#"{"Content":"<form action='/action/License/Download'>"}"#,
        "/action/License/Download" => r#"{"redirectUrl":"https://chomikuj.pl/data"}"#,
        s if s.starts_with("/getfile.php?path=f&f=1-2-ab&ref=") => r#"{"code":200,"file":{"file_name":"Archive.zip","file_size":"4 B","file_chk":"a","start_time":1,"wait_seconds":0}}"#,
        s if s.starts_with("/get_file_url.php?uid=1&fid=2&folder_id=0&share_id=&file_chk=a&start_time=1&wait_seconds=0&") => r#"{"downurl":"https://dl.ctfile.com/data"}"#,
        "/api/file/info/A3" => r#"{"name":"Art.png","size":4,"auth_url":"/auth"}"#,
        "/auth" => r#"{"url":"https://fs-01.cyberdrop.cr/data"}"#,
        "/watch/?v=45" => r#"<meta property="og:title" content="Video">{"browser_native_sd_url":"https://fbcdn.net/bad","browser_native_hd_url":"https:\/\/cdn.fbcdn.net\/data"}"#,
        "/photo.php?fbid=46" => r#"<meta property="og:title" content="Sun"><meta property="og:image" content="https://cdn.fbcdn.net/data">"#,
        "/gf.php?id=abcd" => return ("200 OK\r\nContent-Disposition: attachment; filename=\"File.txt\"","data"),
        "/embed/5/" => r#"<a href="/videos/5/good-film">"#,
        "/videos/5/good-film" => r#"<source src="https://cdn.freeviewmovies.com/data" type="video/mp4">"#,
        "/media/X" => r#"{"filename":"G01.MP4"}"#,
        "/media/X/download" => r#"{"_embedded":{"variations":[{"label":"source","url":"https://media.gopro.com/data"}]}}"#,
        "/test-episode-9/" => "<title>Sample - Hentaidude.com</title>action: 'msv-get-sources', id: '9', nonce: 'abc'",
        "/wp-admin/admin-ajax.php" if h.contains("action=msv-get-sources&id=9&nonce=abc")&&h.contains("x-requested-with: xmlhttprequest") => r#"{"src":"https://cdn1.hentaidude.com/index9"}"#,
        "/pictures/user/test/55/Field?enterAgree=1&size=0" => r#"<img src="//pictures.hentai-foundry.com//test.png">"#,
        "/video.php?vid=20" => r#"<td id="vid_duration">02:10</td><td>Title:</td><td width=35%>Test</td>flashvars.config = escape("https://imagefap.com/config")"#,
        "/config" => "<videoLink>https://imagefap.com/no-360p.mp4</videoLink><videoLink>https://imagefap.com/test-720p.mp4</videoLink>",
        "/photo/21/" => r#"<title>A.jpg in gallery Sample</title><img src="https://cdn.imagefap.com/images/full/21.jpg">"#,
        "/AbC" => r#"<div class="ig-file-name">Example.txt</div><div class="ig-file-meta">4 B</div><a class="ig-gate-btn" href="/gate">"#,
        "/gate" => r#"<div id="dlCD"><span>0</span></div><a href="/files/sample">"#,
        "/v2/images/AB12?next_prev_limit=0&related_images_limit=0" => r#"{"result":{"owner":{"username":"Artist"},"album":{"title":"Set"},"filename":"Frame.png","filesize":2,"direct_link":"imagizer.imageshack.com/data"}}"#,
        "/data"|"/files/sample"|"/test-720p.mp4"|"/images/full/21.jpg"|"/stories/user/test/56/Story.pdf?enterAgree=1&size=0"|"//test.png"|"/index9"|"/media/abc/item.mp4"|"/download.php?h=abc/One.zip"|"/FunimationStoreFront/7/Japanese/ep.srt?sig=ABC"|"/0:/Books/test%20file.pdf" => "data",
        "/artist/mix" => "mix",
        "/download.php?h=abc/challenge" => "a = toNumbers(",
        "/blocked" => "pwd-protected",
        "/captcha" => "g-recaptcha",
        "/gone" => "Diese Datei existiert nicht mehr",
        "/busy" => return ("429 Busy\r\nRetry-After: 12",""),
        "/api/file/info/busy" => return ("403 Denied",""),
        "/api/file/info/evil" => r#"{"name":"File","size":2,"auth_url":"https://evil.example/token"}"#,
        "/videos/6/sponsor" => r#"<div class="sponsor">VISIT OFFICIAL SITE"#,
        "/videos/7/list" => r#"{"contentUrl":"https://freeviewmovies.com/file.m3u8"}"#,
        "/redirect" => return ("302 Found\r\nLocation: https://evil.example/file",""),
        "/manifest" => "#EXTM3U",
        _ => return ("404 Missing",""),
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
    let mime = if matches!(body, "data" | "at" | "#EXTM3U") {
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
            .args(["--exact", "hosts_wave9_b::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W9B_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W9B_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name, chunks) in CASES {
        let url = Url::parse(&format!("https://{raw}"))?;
        if mode == "offline" {
            assert_eq!(check(&url, &cancel), Err(Error::NotFound), "{raw}");
            assert_eq!(open(&url, &cancel).err(), Some(Error::NotFound), "{raw}");
            continue;
        }
        let result = info(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.site, site);
        assert_eq!(meta.name, name, "{raw}");
        assert_eq!(meta.id, link_id(url.as_str())?);
        assert_eq!(meta.canonical, url.as_str());
        assert_eq!(
            meta.size,
            match site {
                "imageshack.com" => Some(2048),
                "imagefap.com" => None,
                "hentai-foundry.com" if raw.contains("pictures") => None,
                _ => Some(4),
            },
            "{raw}"
        );
        let file = open(&url, &cancel).map_err(|e| format!("{raw} {e:?}"))?;
        assert_eq!(file.name(), name);
        assert_eq!(file.resumable(), chunks != 0);
        assert_eq!(file.max_chunks(1000), chunks.max(1));
        let mut data = Vec::new();
        download(&url, &cancel)?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{raw}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let r = open_range(&file, &headers)?;
        assert_eq!(r.status().as_u16(), if chunks == 0 { 200 } else { 206 });
        data.clear();
        r.into_body().read_to_end(&mut data)?;
        let expected: &[u8] = if chunks == 0 { b"data" } else { b"at" };
        assert_eq!(data, expected, "{raw}");
    }
    if mode == "online" {
        errors(&cancel)?;
    }
    Ok(())
}
fn errors(cancel: &CancelToken) -> Test {
    for (raw, e) in [
        ("cum.st/creators/test/1/post/2", Error::Unsupported),
        ("czechav.com/members/gallery/test/", Error::AccountRequired),
        ("8tracks.com/artist/mix", Error::Unsupported),
        ("gopro.com/downloadpremium/1/source", Error::AccountRequired),
        (
            "cdn.dlvr1.net/FunimationStoreFront/2/English/item.m3u8",
            Error::Unsupported,
        ),
        (
            "fastdownloader.42web.io/download.php?h=abc/challenge",
            Error::Restricted,
        ),
        ("imagenetz.de/blocked", Error::Restricted),
        ("imagenetz.de/captcha", Error::CaptchaRequired),
        ("imagenetz.de/gone", Error::NotFound),
        ("imagenetz.de/busy", wait(12)),
        ("cyberdrop.me/e/busy", wait(60)),
        ("cyberdrop.me/e/evil", Error::InvalidUrl),
        (
            "freeviewmovies.com/videos/6/sponsor",
            Error::AccountRequired,
        ),
        ("freeviewmovies.com/videos/7/list", Error::Unsupported),
        ("test.workers.dev/redirect", Error::InvalidUrl),
        ("test.workers.dev/manifest", Error::Unsupported),
    ] {
        assert_eq!(
            open(&Url::parse(&format!("https://{raw}"))?, cancel).err(),
            Some(e),
            "{raw}"
        );
    }
    cancel.cancel();
    assert_eq!(
        check(&Url::parse("https://imagenetz.de/AbC")?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
