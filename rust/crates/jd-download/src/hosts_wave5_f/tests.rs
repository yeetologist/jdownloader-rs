use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://animegg.org/demo-episode-1",
        "animegg.org",
        "https://animegg.org/demo-episode-1",
        "Film.mp4",
    ),
    (
        "http://dlsharefile.com/Download/file/B2",
        "dlupload.com",
        "dlupload.com://B2",
        "file.bin",
    ),
    (
        "https://www.epubbooks.com/downloads/3",
        "epubbooks.com",
        "epubbooks.com://3",
        "Book.epub",
    ),
    (
        "http://francetelevisionsdecrypted/4@null",
        "francetelevisions.fr",
        "http://francetelevisionsdecrypted/4@null",
        "2025-02-01_TV_Show_S1 - Intro.mp4",
    ),
    (
        "https://wikifortio.com/5/",
        "wikifortio.com",
        "https://wikifortio.com/5/",
        "A B.zip",
    ),
    (
        "https://imgbank.cz/image/a6",
        "imgbank.cz",
        "imgbank.cz://a6",
        "image.jpg",
    ),
    (
        "https://anon.services/download/ABCDEF0123456789abcdef0123456789?file_pw=demo",
        "anon.services",
        "anon.services://abcdef0123456789abcdef0123456789",
        "a_b.zip",
    ),
    (
        "https://team-us.zoom.com/rec/share/8.abc",
        "zoom.us",
        "zoom.us://8.abc",
        "Talk - Slides.mp4",
    ),
    (
        "https://realgfporn.com/videos/item-9.html",
        "realgfporn.com",
        "realgfporn.com://9",
        "Item.mp4",
    ),
    (
        "https://teenpornocity.com/video/a10/",
        "teenpornocity.com",
        "teenpornocity.com://a10",
        "Video.mp4",
    ),
    (
        "https://en.literotica.com/s/story",
        "literotica.com",
        "literotica.com://story",
        "Author - Book.html",
    ),
    (
        "https://whatboyswant.com/car/show/12",
        "whatboyswant.com",
        "whatboyswant.com://12",
        "Car.jpg",
    ),
    (
        "https://yourfilestore.com/download/13/test.html",
        "yourfilestore.com",
        "yourfilestore.com://13",
        "test.bin",
    ),
    (
        "https://vgembed.com/e/Ab14",
        "vidguard.to",
        "vidguard.to://Ab14",
        "Clip.mp4",
    ),
    (
        "https://xfree.com/video?id=15&title=Demo",
        "xfree.com",
        "xfree.com://15",
        "Demo.mp4",
    ),
    (
        "https://rutube.ru/video/0123456789abcdef0123456789abcdef/",
        "rutube.ru",
        "rutube.ru://0123456789abcdef0123456789abcdef",
        "Sample_720p.mp4",
    ),
];

#[test]
fn links_and_aliases() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        27
    );
    for &(raw, site, key, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(link_id(raw)?, key);
        assert_eq!(site_host(raw), Some(site));
        let expected = match site {
            "dlupload.com" => "https://dlupload.com/FileDetail/B2",
            "anon.services" => {
                "https://anon.services/file/abcdef0123456789abcdef0123456789?file_pw=demo"
            }
            "vidguard.to" => "https://vidguard.to/e/Ab14",
            "rutube.ru" => raw.trim_end_matches('/'),
            _ => raw,
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
        assert!(!is_file(&format!("https://{site}/bad")));
    }
    for d in ALL_DOMAINS {
        let site = match *d {
            "khabarbabal.online" | "dlsharefile.com" => "dlupload.com",
            "zoom.com" => "zoom.us",
            _ if !CASES.iter().any(|(_, s, _, _)| s == d) => "vidguard.to",
            _ => continue,
        };
        let p = match site {
            "dlupload.com" => "/file/a",
            "zoom.us" => "/rec/play/x",
            _ => "/v/F",
        };
        assert_eq!(site_host(&format!("https://{d}{p}")), Some(site));
    }
    for bad in [
        "https://zoom.us.evil.org/rec/play/1",
        "https://foo.bar.zoom.us/rec/play/1",
        "https://user@imgbank.cz/image/id",
        "https://epubbooks.com:9000/downloads/1",
        "https://francetelevisionsdecrypted/a@b",
        "https://anon.services/file/abc",
        "https://xfree.com/video?other=id=2",
        "https://wikifortio.com/3",
        "https://rutube.ru/video/1",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}

fn fixture(path: &str) -> &'static str {
    match path {
        "/demo-episode-1" => r#"<iframe src="/embed/1"><iframe src="/embed/2">"#,
        "/embed/1" => "videoSources = [];",
        "/embed/2" => {
            r#"<meta property="og:title" content="Film">videoSources=[{"label":"2160p","file":"/wrong"},{"label":"1080p","file":"/data"}];"#
        }
        "/FileDetail/B2" => "<title>DLUpload - file.bin</title><td>File Size</td><td>4 B</td>",
        "/FilePage2/B2" => r#"<form action="/Download/start"><input name="key" value="x"></form>"#,
        "/downloads/3" => "<title>Book</title><li>EPUB /downloads/3</li>",
        "/downloads" => r#"{"id":333}"#,
        "/videos/4?country_code=FR&catalogue=&device_type=desktop&browser=chrome" => {
            r#"{"meta":{"title":"Show","broadcasted_at":"2025-02-01T10:20","additional_title":"Intro"},"markers":{"npaw":{"channel":"TV"},"estat":{"newLevel4":"S1"}},"video":{"format":"mp4-dp","url":"https://video.francetv.fr/data"}}"#
        }
        "/5/" => "<strong>File name: <strong>A B.zip</strong><td>Size:</td> <td>4 B&nbsp;</td>",
        "/image/a6" => r#"<link rel="image_src" href="https://i.imgbank.cz/image.jpg">"#,
        "/api/files/abcdef0123456789abcdef0123456789" => r#"{"filename":"a/b.zip","size":4}"#,
        "/rec/share/8.abc" => "meetingID: 'mid'",
        "/nws/recording/1.0/play/share-info/mid" => {
            r#"{"result":{"canPlayFromShare":true,"redirectUrl":"/rec/play/8"}}"#
        }
        "/rec/play/8" => "fileId: 'fid'",
        p if p.starts_with("/nws/recording/1.0/play/info/fid?canPlayFromShare=true&") => {
            r#"{"result":{"meet":{"topic":"Talk"},"recording":{"displayFileName":"Slides","fileSizeInMB":"4 B"},"viewMp4Url":"https://cdn.zoom.us/data"}}"#
        }
        "/videos/item-9.html" => r#"<h3 class="video_title">Item</h3><source src='/data'>"#,
        "/video/a10/" => r#"<meta property="og:title" content="Video">/video/a10/stream"#,
        "/s/story" => r#"<a href="/c/name">Author</a><span>Book</span>favorite_count:0,id:11"#,
        "/api/3/stories/11?params=%7B%22contentPage%22%3A1%7D" => {
            r#"{"meta":{"pages_count":2},"pageText":"One\r\nTwo"}"#
        }
        "/api/3/stories/11?params=%7B%22contentPage%22%3A2%7D" => r#"{"pageText":"Three"}"#,
        "/car/show/12" => r#"<title>Car - WhatBoysWant</title><img src="/data" class="img-fluid">"#,
        "/download/13/test.html" => r"have requested <strong>te\st.bin</strong>",
        "/e/Ab14" => r#"<meta name="twitter:title" content="Clip">Download<br />4 B"#,
        "/d/Ab14" => r#"<a href="/wrong">480p</a><a href="/data">720p</a>"#,
        "/video?id=15&title=Demo" => r#"<meta property="og:video" content="/data">"#,
        p if p.starts_with("/api/play/options/0123456789abcdef0123456789abcdef/?no_404=true&") => {
            r#"{"title":"Sample","height":720,"video_balancer":{"mp4":"https://cdn.rutube.ru/data"}}"#
        }
        "/data"
        | "/video/a10/stream"
        | "/get/file"
        | "/download/abcdef0123456789abcdef0123456789?file_pw=demo"
        | "/image.jpg"
        | "/downloads/333/file"
        | "/Download/start" => "data",
        "/embed/44" => "No  videos exist for this episode",
        "/FileDetail/Gone" => "<h4>File Information</h4>",
        "/downloads/44" => "You have reached your 24-hour download limit",
        "/videos/test-44.html" => ">Join today to watch the full length video",
        "/video/f44/" => "captcha_required",
        "/s/blocked" => "login required",
        "/download/44/name.html" => "<h1>Sorry!</h1>",
        "/image/bad" => r#"<link rel="image_src" href="/bad.mp4">"#,
        "/image/jump" => r#"<link rel="image_src" href="/jump.mp4">"#,
        "/bad.mp4" | "/jump.mp4" => "<html>error",
        "/video?id=16" => r#"mimeType:"audio/mp4""#,
        "/video?id=17" => r#"property="og:video" content="/master.m3u8""#,
        "/movies/show/1" => "<title>Sign up now to watch this video</title>",
        "/d/Captcha" => "<title>Download</title>",
        "/rec/play/private" => "fileId: 'private'",
        p if p.starts_with("/nws/recording/1.0/play/info/private?") => {
            r#"{"result":{"hasValidToken":false}}"#
        }
        "/6/" => ">Enter password",
        "/image/wait" => "limit",
        "/image/unsafe" => r#"rel="image_src" href="https://zoom.us/file.jpg""#,
        "/api/files/00000000000000000000000000000000" => r#"{"deleted":true}"#,
        p if p.starts_with("/api/play/options/ffffffff") => {
            r#"{"video_balancer":{"m3u8":"/master.m3u8"}}"#
        }
        p if p.starts_with("/videos/locked?") => r#"{"video":{"drm":true}}"#,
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
    let mut cookies = String::new();
    let mut length = 0;
    let mut partial = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        if h.to_lowercase().starts_with("cookie:") {
            cookies.clone_from(&h);
        }
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    let mut post = vec![0; length];
    reader.read_exact(&mut post)?;
    if !offline {
        match path {
            "/downloads" => assert_eq!(post, br#"{"id": 3}"#),
            "/5/" if !post.is_empty() => assert_eq!(post, b"act=download&fid=5&fileName=A+B.zip"),
            "/FilePage2/B2" => assert!(cookies.contains("RedirectCookies=FilePage2")),
            "/Download/start" => {
                assert!(cookies.contains("RedirectCookies=FilePage3"));
                assert_eq!(
                    post,
                    b"key=x&ContinentName=&CountryName=&CityName=&g-recaptcha-response=fixture"
                );
            }
            "/image/a6" => assert!(cookies.contains("USER_SELECTED_LANG=en")),
            "/get/file" => assert!(cookies.contains("sid=test")),
            _ => {}
        }
    }
    let body = if path == "/5/" && !post.is_empty() {
        "data"
    } else {
        fixture(path)
    };
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/download/13/test.html" {
        "200 OK\r\nSet-Cookie: sid=test; Path=/"
    } else if path == "/jump.mp4" {
        "302 Found\r\nLocation: https://jamendo.com/data"
    } else if path == "/image/wait" {
        "429 Too Many Requests\r\nRetry-After: 17"
    } else if body.is_empty() {
        "404 Missing"
    } else {
        "200 OK"
    };
    let mime = if body == "data" || path == "/bad.mp4" {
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
        "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}",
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
            .args(["--exact", "hosts_wave5_f::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env("JD_DLUPLOAD_CAPTCHA", "fixture")
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W5F_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W5F_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, key, name) in CASES {
        let url = Url::parse(raw)?;
        if mode == "offline" {
            assert_eq!(
                File::resolve(&url, &cancel).err(),
                Some(Error::NotFound),
                "{site}"
            );
            continue;
        }
        let result = check(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let info = result?;
        assert_eq!(info.name, name, "{raw}");
        assert_eq!(info.id, key);
        if matches!(
            site,
            "animegg.org"
                | "dlupload.com"
                | "wikifortio.com"
                | "anon.services"
                | "zoom.us"
                | "realgfporn.com"
                | "teenpornocity.com"
                | "vidguard.to"
                | "xfree.com"
        ) {
            assert_eq!(info.size, Some(4), "{site}");
        }
        let file = File::resolve(&url, &cancel)?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), key);
        assert_eq!(file.max_chunks(100), info.max_chunks);
        assert_eq!(
            file.resumable(),
            !matches!(
                site,
                "whatboyswant.com"
                    | "literotica.com"
                    | "yourfilestore.com"
                    | "dlupload.com"
                    | "epubbooks.com"
            )
        );
        let mut data = String::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut data)?;
        let expected = if site == "literotica.com" {
            "<br  />***** Page 1 *****<br  />One<br  />Two<br  />***** Page 2 *****<br  />Three"
        } else {
            "data"
        };
        assert_eq!(data, expected, "{site}");
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        data.clear();
        file.get(&Client::new()?, &h)?
            .into_body()
            .read_to_string(&mut data)?;
        assert_eq!(
            data,
            if file.resumable() { "at" } else { expected },
            "{site}"
        );
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}
fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (path, err) in [
        ("https://animegg.org/embed/44", Error::NotFound),
        ("https://dlupload.com/file/Gone", Error::NotFound),
        ("https://epubbooks.com/downloads/44", wait(300)),
        (
            "https://realgfporn.com/videos/test-44.html",
            Error::AccountRequired,
        ),
        (
            "https://teenpornocity.com/video/f44/",
            Error::CaptchaRequired,
        ),
        ("https://literotica.com/s/blocked", Error::AccountRequired),
        (
            "https://yourfilestore.com/download/44/name.html",
            Error::NotFound,
        ),
        ("https://xfree.com/video?id=16", Error::Unsupported),
        ("https://xfree.com/video?id=17", Error::Unsupported),
        (
            "https://whatboyswant.com/movies/show/1",
            Error::AccountRequired,
        ),
        ("https://vidguard.to/d/Captcha", Error::CaptchaRequired),
        ("https://zoom.us/rec/play/private", Error::AccountRequired),
        ("https://wikifortio.com/6/", Error::Restricted),
        ("https://imgbank.cz/image/unsafe", Error::InvalidUrl),
        ("https://imgbank.cz/image/wait", wait(17)),
        (
            "https://anon.services/file/00000000000000000000000000000000",
            Error::NotFound,
        ),
        (
            "https://rutube.ru/video/ffffffffffffffffffffffffffffffff",
            Error::Unsupported,
        ),
        (
            "http://francetelevisionsdecrypted/locked@null",
            Error::Restricted,
        ),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(path)?, cancel).err(),
            Some(err),
            "{path}"
        );
    }
    for (p, e) in [("bad", Error::Protocol), ("jump", Error::InvalidUrl)] {
        let f = File::resolve(
            &Url::parse(&format!("https://imgbank.cz/image/{p}"))?,
            cancel,
        )?;
        assert_eq!(f.download(net, &HeaderMap::new()).err(), Some(e));
    }
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
