use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://www.yimuhe.com/file-1.html",
        "yimuhe.com",
        "1",
        "a_b.bin",
    ),
    (
        "https://studfile.net/preview/2/",
        "studfiles.net",
        "2",
        "book.pdf",
    ),
    (
        "https://doodrive.com/f/abc",
        "doodrive.com",
        "abc",
        "foo.bin",
    ),
    (
        "https://up2sha.re/file?f=Ab4&token=xyz",
        "up2sha.re",
        "Ab4",
        "example.zip",
    ),
    (
        "https://naughtymachinima.com/video/5/some-title",
        "naughtymachinima.com",
        "5",
        "some title.mp4",
    ),
    (
        "https://makinamania.com/download/6",
        "makinamania.net",
        "",
        "mix.bin",
    ),
    ("https://milfzr.com/?p=7", "milfzr.com", "7", "film.mp4"),
    (
        "https://share.vidyard.com/watch/Ab_8",
        "vidyard.com",
        "Ab_8",
        "chapter.mp4",
    ),
    (
        "https://mangahome.com/manga/book/v1/c2.5/9.html",
        "fanfox.net",
        "book/v1/c2.5/9.html",
        "manga_book_v1_c2.5_9.jpg",
    ),
    (
        "https://likee.video/@example/video/10",
        "likee.video",
        "10",
        "1970-02-01_@user - test.mp4",
    ),
    (
        "https://sextvx.com/embed/11",
        "sextvx.com",
        "11",
        "sample.mp4",
    ),
    (
        "https://puls4.com/show/episode",
        "puls4.com",
        "",
        "2016_puls4_news.mp4",
    ),
    (
        "https://boysfood.com/embed/13/",
        "boysfood.com",
        "13",
        "my title.mp4",
    ),
    ("https://al4a.com/embed/14", "al4a.com", "14", "abc.mp4"),
    (
        "https://suno.ai/song/abcdef0123456789abcdef0123456789",
        "suno.com",
        "abcdef0123456789abcdef0123456789",
        "track.mp3",
    ),
    (
        "https://coub.com/view/ABC",
        "coub.com",
        "ABC",
        "2020-06-23_loop.mp4",
    ),
];
#[test]
fn identities() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        21
    );
    for &(url, site, id, _) in CASES {
        assert!(is_file(url));
        assert_eq!(site_host(url), Some(site));
        assert_eq!(canonical(&url.replace("https:", "http:"))?, url);
        let expected = if id.is_empty() {
            url.to_owned()
        } else if site == "fanfox.net" {
            id.to_owned()
        } else {
            format!("{site}://{id}")
        };
        assert_eq!(link_id(url)?, expected);
        assert!(!is_file(&url.replace("https://", "https://user@")));
    }
    assert_eq!(canonical("http://yimuhe.com/down-1.html")?, CASES[0].0);
    assert_eq!(
        link_id("https://studfiles.ru/preview/2")?,
        link_id(CASES[1].0)?
    );
    assert_eq!(
        link_id("https://likee.video/trending?postId=10&abc")?,
        link_id(CASES[9].0)?
    );
    for bad in [
        "https://l.likee.video/@x/video/1",
        "https://studfiles.net/preview/abc",
        "https://up2sha.re/file?token=no",
        "https://fake.coub.com/view/1",
        "https://a.b.vidyard.com/watch/1",
        "https://suno.com/song/abc",
        "https://fanfox.net/manga/book/c1/",
        "https://coub.com:90/view/1",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str, post: &[u8], headers: &str) -> &'static str {
    match path {
        "/file-1.html" => {
            ".AddFavorite('url','a/b.bin')文件大小：</span><span class=\"rightnone\">4 B<"
        }
        "/down-1.html" => r#""https://cdn.yimuhe.com/downfile/data""#,
        "/preview/2/" => r#"var pageTitle = "book.pdf"; Размер:</span> <div class="details ">4 B<"#,
        "/api/files.json.php?method=checkDownloadStatus&file_id=2" => {
            r#"{"download_url":"https://studfiles.net/data"}"#
        }
        "/f/abc" if headers.contains("cookieconsent=1") => {
            r#"<h1 class="uk-h4 uk-margin-small uk-text-truncate">foo.bin</h1>Download (4 B)<form method="post" action="/step"><input name="f" value="abc"></form>"#
        }
        "/step" if post == b"f=abc" => {
            r#"<form action="/verify" method="post"><input name="data" value="123"></form>"#
        }
        "/verify" if post == b"data=123" => {
            r#"<form action="/confirm" method="post"><input name="CSRFToken" value="ok"><input name="verify" disabled value="yes"></form>"#
        }
        "/confirm" if post == b"CSRFToken=ok&verify=yes" => {
            r#"<form action="/direct-downloader" method="post"><input name="a" value="b"></form>"#
        }
        "/direct-downloader" if post == b"a=b" => r#""https://cdn.doodrive.com/d/data""#,
        "/file?f=Ab4&token=xyz" => {
            r#"<meta name="twitter:title" content="example">Size</td><td><span>4 B</span>Extension</td><td>zip</td><a href="/files/4/download?token=t">"#
        }
        "/files/4/download?token=t" => r#""/files/4/download/send?a=1&amp;b=2""#,
        "/video/5/some-title" => {
            r#"<source src="/media/videos/5_360p.mp4"><source src="/media/videos/5_720p.mp4">"#
        }
        "/download/6" => {
            r#"<meta property="og:title" content="mix.bin">Tamaño: 4 B<br><a href="javascript:download('https://machines.makinamania.net/descargas/descarga.php?id=6')">"#
        }
        "/?p=7" => {
            r#"<h1 class="entry-title">film</h1>sources: [{"label":720,"file":"/bad"},{"label":"full","file":"/data.mp4"},{"label":1080,"file":"/test.m3u8"}]"#
        }
        "/watch/Ab_8" => "<title>weak</title>",
        "/player/Ab_8.json" => {
            r#"{"type":"public","payload":{"chapters":[{"name":"chapter","sources":{"mp4":[{"profile":"hd","url":"/bad"},{"profile":"full_hd","url":"/data.mp4"}]}}]}}"#
        }
        "/manga/book/v1/c2.5/9.html" if headers.contains("isadult=1") => "var chapter_id = 42;",
        "/manga/book/v1/c2.5/chapterfun.ashx?cid=42&page=9&key="
            if headers.contains("xmlhttprequest") =>
        {
            r#"('0 1="//cdn.mangahome.com/";0 2=["data.jpg"]',3,3,'var|pix|pvalue')"#
        }
        "/likee-activity-flow-micro/videoApi/getVideoInfo"
            if post == br#"{"postIds":"10"}"# && headers.contains("application/json") =>
        {
            r#"{"data":{"videoList":[{"nickname":"user","title":"test","postTime":86400,"postId":"10","videoUrl":"https://cdn.likee.video/data_4.mp4"}]}}"#
        }
        "/en/video/11" => r#"<h1>sample</h1><source src="/flux" type="video/mp4">"#,
        "/flux" => "https://cdn.sextvx.com/data.mp4",
        "/api/json-fe/page/show/episode" => r#"{"link":"\/video-grid\/12"}"#,
        "/api/video/single/12?version=v4" if headers.contains("xmlhttprequest") => {
            r#"{"title":"news","broadcast_date":"2016","files":{"h1":{"url":"/bad"},"h3":{"url":"/data.mp4"}}}"#
        }
        "/embed/13/" => r#"<a href="/videos/13/my-title">"#,
        "/videos/13/my-title" => r#"Download: <a href="https://boysfood.com/data.mp4">"#,
        "/video/-14.html" => {
            r#"<meta property="og:title" content="abc">var defFile = 'https://al4a.com/data.mp4';"#
        }
        "/song/abcdef0123456789abcdef0123456789" => "<title>track | Suno</title>",
        "/api/v2/coubs/ABC" => {
            r#"{"title":"loop","created_at":"2020-06-23T00:00:00","file_versions":{"share":{"default":"https://coub.com/%{version}.%{type}"}}}"#
        }
        "/data"
        | "/data.jpg"
        | "/data.mp4"
        | "/big.mp4"
        | "/abcdef01-2345-6789-abcd-ef0123456789.mp3"
        | "/media/videos/5_720p.mp4"
        | "/downfile/data"
        | "/d/data"
        | "/files/4/download/send?a=1&b=2"
        | "/index.php?action=dlattach;topic=1.0;attach=2" => "data",
        _ => other(path),
    }
}
fn other(path: &str) -> &'static str {
    match path {
        "/watch/v2" => "<title>player</title>",
        "/player/v2.json" => {
            r#"{"payload":{"vyContext":{"chapterAttributes":[{"video_data":{"name":"audio"},"video_files":[{"profile":"hd","url":"/stream.mpd"},{"profile":"mp3","unsecure_url":"/data"}]}]}}}"#
        }
        "/post/" => {
            r#"<link rel='shortlink' href='https://milfzr.com/?p=7'><h1 class="entry-title">film</h1><source src="https://milfzr.com/data.mp4" type="video/mp4">"#
        }
        "/trending?postId=10" => "post",
        "/api/v2/coubs/ready" => r#"{"created_at":"2010","raw_video_title":"test.MP4"}"#,
        "/api/v2/coubs/ready/share_video_status" => {
            r#"{"status":"ready","url":"https://coubsecure-s.akamaihd.net/data"}"#
        }
        "/file-22.html" => "item",
        "/down-22.html" => "down_file('22','x','key','name','ser','p')",
        "/f/expired" => "The file has expired",
        "/f/test" => "<div class='g-recaptcha'>",
        "/preview/33/" => "Please wait 20 seconds",
        "/video/44" => "This is a private video",
        "/download/55" => "<title>Account</title>",
        "/watch/secure" => "<title>password</title>",
        "/player/secure.json" => r#"{"type":"secure"}"#,
        "/video/hls-66.html" => "var defFile = 'https://al4a.com/hls.m3u8';",
        "/video/bad-77.html" => "var defFile = 'https://untrusted.invalid/data';",
        "/video/html-78.html" => "var defFile = 'https://al4a.com/bad.mp4';",
        "/video/jump-79.html" => "var defFile = 'https://al4a.com/jump.mp4';",
        "/api/v2/coubs/queued" => r#"{"created_at":"2010","title":"x"}"#,
        "/api/v2/coubs/queued/share_video_status" => r#"{"status":"working"}"#,
        "/en/video/88" => "This video is no longer available",
        "/embed/99" => "/videos/100/other",
        "/manga/story/c2/1.html" => "not available yet",
        "/file?f=private" => "Premium only",
        "/api/video/single/99999?version=v4" => "[]",
        "/likee-activity-flow-micro/videoApi/getVideoInfo" => r#"{"data":{"videoList":[]}}"#,
        "/test/" => "empty",
        "/bad.mp4" | "/jump.mp4" => "<html>oops",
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
    let mut length = 0;
    let mut headers = String::new();
    let mut partial = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        headers.push_str(&h.to_ascii_lowercase());
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    let mut post = vec![0; length];
    reader.read_exact(&mut post)?;
    let body = fixture(path, &post, &headers);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/v/short" {
        "302 Found\r\nLocation: https://likee.video/trending?postId=10"
    } else if path == "/preview/44/" {
        "429 Too Many Requests\r\nRetry-After: 12"
    } else if path.starts_with("/descargas/") {
        "302 Found\r\nLocation: /data"
    } else if path.starts_with("/index.php") {
        "200 OK\r\nContent-Disposition: attachment; filename=\"a_(MAKINAMANIA.COM).bin\""
    } else if path == "/jump.mp4" {
        "302 Found\r\nLocation: https://jamendo.com/data"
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
            .args(["--exact", "hosts_wave6_e::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W6E_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W6E_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(raw)?;
        let result = check(&url, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{site}");
            continue;
        }
        assert!(result.is_ok(), "{site}: {result:?}");
        let info = result?;
        assert_eq!(info.name, name, "{site}");
        assert_eq!(info.id, link_id(raw)?);
        assert_eq!(info.size, Some(4), "{site}");
        let result = File::resolve(&url, &cancel);
        assert!(result.is_ok(), "{site} {:?}", result.err());
        let file = result?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), info.id);
        assert_eq!(
            file.resumable(),
            !matches!(site, "yimuhe.com" | "studfiles.net")
        );
        assert_eq!(file.max_chunks(100), info.max_chunks);
        let mut bytes = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data", "{site}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        bytes.clear();
        file.get(&Client::new()?, &headers)?
            .into_body()
            .read_to_end(&mut bytes)?;
        let expected: &[u8] = if file.resumable() { b"at" } else { b"data" };
        assert_eq!(bytes, expected, "{site}");
    }
    if mode == "online" {
        variants(&cancel)?;
        errors(&net, &cancel)?;
    }
    Ok(())
}
fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (path, error) in [
        ("yimuhe.com/down-22.html", Error::CaptchaRequired),
        ("studfiles.net/preview/33/", wait(20)),
        ("studfiles.net/preview/44/", wait(12)),
        ("doodrive.com/f/expired", Error::NotFound),
        ("doodrive.com/f/test", Error::CaptchaRequired),
        ("up2sha.re/file?f=private", Error::AccountRequired),
        ("naughtymachinima.com/video/44", Error::AccountRequired),
        ("makinamania.net/download/55", Error::AccountRequired),
        ("milfzr.com/test/", Error::NotFound),
        ("vidyard.com/watch/secure", Error::Restricted),
        ("fanfox.net/manga/story/c2/1.html", Error::NotFound),
        ("likee.video/trending?postId=500", Error::NotFound),
        ("sextvx.com/embed/88", Error::NotFound),
        ("puls4.com/video-99999", Error::NotFound),
        ("boysfood.com/embed/99", Error::NotFound),
        ("al4a.com/video/hls-66.html", Error::Unsupported),
        ("al4a.com/video/bad-77.html", Error::InvalidUrl),
        (
            "suno.com/song/0000000000000000000000000000000-",
            Error::NotFound,
        ),
        ("coub.com/embed/queued", wait(60)),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(&format!("https://{path}"))?, cancel).err(),
            Some(error),
            "{path}"
        );
    }
    for (path, error) in [("html-78", Error::Protocol), ("jump-79", Error::InvalidUrl)] {
        let file = File::resolve(
            &Url::parse(&format!("https://al4a.com/video/{path}.html"))?,
            cancel,
        )?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(error));
    }
    let file = File::resolve(
        &Url::parse("https://makinamania.net/index.php?action=dlattach;topic=1.0;attach=2")?,
        cancel,
    )?;
    assert_eq!(file.name(), "a.bin");
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}

fn variants(cancel: &CancelToken) -> Test {
    for (url, id, name) in [
        (
            "https://l.likee.video/v/short",
            "likee.video://10",
            "1970-02-01_@user - test.mp4",
        ),
        ("https://milfzr.com/post/", "milfzr.com://7", "film.mp4"),
        (
            "https://vidyard.com/watch/v2",
            "vidyard.com://v2",
            "audio.mp3",
        ),
        (
            "https://coub.com/embed/ready",
            "coub.com://ready",
            "2010_test.MP4",
        ),
    ] {
        let file = File::resolve(&Url::parse(url)?, cancel)?;
        assert_eq!(file.id(), id);
        assert_eq!(file.name(), name);
        assert_eq!(file.size(), Some(4));
    }
    Ok(())
}
