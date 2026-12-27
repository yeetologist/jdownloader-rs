use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str, Option<Error>)] = &[
    (
        "http://nitrobit.net/view/ABC",
        "icerbox.biz",
        "icerbox.biz://ABC",
        "item",
        Some(Error::AccountRequired),
    ),
    (
        "https://brighteon.com/embed/10",
        "brighteon.com",
        "brighteon.com://10",
        "2020-01-02_c_item.mp4",
        Some(Error::Unsupported),
    ),
    (
        "https://pornxp.net/videos/11",
        "pxp.news",
        "pxp.news://11",
        "item.mp4",
        None,
    ),
    (
        "https://uxlo.com/folder/ab/file/abcdefghijklmnop",
        "uxlo.com",
        "uxlo.com://ab_abcdefghijklmnop",
        "item",
        None,
    ),
    (
        "http://otr.datenkeller.at/?getFile=item.otr2",
        "otr.datenkeller.net",
        "otr.datenkeller.net://item.otr2",
        "item.otr2",
        None,
    ),
    (
        "https://mocha.my/dl/t",
        "mocha.my",
        "mochamy://t",
        "item",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://jamen.do/t/12",
        "jamendo.com",
        "jamendo.com://12",
        "item.mp3",
        None,
    ),
    (
        "https://fex.net/folder/f/file/13",
        "fex.net",
        "fex.net://13",
        "item",
        None,
    ),
    (
        "https://s.extmatrix.com/v2/files/F/0",
        "extmatrix.com",
        "extmatrix.com://F",
        "item",
        None,
    ),
    (
        "https://megaload.org/s.ashx?c=Hi",
        "megaload.org",
        "megaload.org://s/Hi",
        "item",
        Some(Error::AccountRequired),
    ),
    (
        "biqledecrypted://cdn.biqle.ru/item.mp4",
        "biqle.ru",
        "https://cdn.biqle.ru/item.mp4",
        "item.mp4",
        None,
    ),
    (
        "https://hatfile.com/ABCDEF-FEDCBA/name",
        "hatfile.com",
        "hatfile.com://ABCDEF-FEDCBA",
        "item",
        Some(Error::AccountRequired),
    ),
    (
        "https://hypnotube.com/embed/14",
        "hypnotube.com",
        "hypnotube.com://14",
        "item.mp4",
        None,
    ),
    (
        "https://playmate.to/watch/abc",
        "playmate.to",
        "playmate.to://abc",
        "item.mp4",
        Some(Error::Unsupported),
    ),
    (
        "https://desihoes.com/video/15/item",
        "desihoes.com",
        "desihoes.com:///item",
        "item.mp4",
        None,
    ),
    (
        "https://en.porndoe.com/video/embed/16",
        "porndoe.com",
        "https://en.porndoe.com/video/embed/16",
        "item.mp4",
        None,
    ),
];

#[test]
fn identities() -> Test {
    let domains: std::collections::HashSet<_> = ALL_DOMAINS.iter().collect();
    assert_eq!(domains.len(), 25);
    for &(url, site, id, _, _) in CASES {
        assert!(is_file(url), "{url}");
        assert_eq!(site_host(url), Some(site));
        assert_eq!(link_id(url)?, id);
        let expected = match site {
            "icerbox.biz" => "https://www.icerbox.biz/view/ABC",
            "otr.datenkeller.net" => "https://otr.datenkeller.net/queueForFile/item.otr2",
            "biqle.ru" => "https://cdn.biqle.ru/item.mp4",
            "hatfile.com" => "https://hatfile.com/ABCDEF-FEDCBA/",
            "porndoe.com" => "https://en.porndoe.com/video/16",
            _ => url,
        };
        assert_eq!(canonical(url)?, expected);
    }
    for bad in [
        "https://fake.pxp.news/videos/1",
        "https://pxp.news/videos/1/extra",
        "https://copycase.com/file/short",
        "https://mocha.my/dl/abc/no",
        "https://fex.net/folder/a/file/1x",
        "https://biqle.ru/watch/1",
        "biqledecrypted://127.0.0.1/v",
        "https://www.porndoe.com/video/1",
        "https://evil@playmate.to/watch/abc",
        "https://jamendo.com:8080/t/1",
        "https://hatfile.com/1234-12",
        "https://otr.datenkeller.net/?file=abc.exe",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    assert_eq!(
        link_id("https://mocha.my/dl/s/01234567-89ab-cdef-0123-456789abcdef")?,
        "mochamy://s/01234567-89ab-cdef-0123-456789abcdef"
    );
    assert_eq!(
        link_id("https://megaload.org/File.aspx?id=01234567-89AB-CDEF-0123-456789ABCDEF")?,
        "megaload.org://01234567-89ab-cdef-0123-456789abcdef"
    );
    Ok(())
}

fn fixture(path: &str) -> &'static str {
    match path {
        "/view/ABC" => "הורדת קובץ [item] <",
        "/embed/10" => {
            r#"<script id="__NEXT_DATA__">{"props":{"pageProps":{"video":{"name":"item","createdAt":"2020-01-02T10:00","source":[{"type":"application/x-mpegURL","src":"/a.m3u8"}]},"channel":{"shortUrl":"c"}}}}</script>"#
        }
        "/videos/11" => {
            r#"<div class="player_details"><h1>item</h1></div><source src="/720.mp4"><source src="/1080.mp4">"#
        }
        "/api/v1/file-folders/ab/file/abcdefghijklmnop" => {
            r#"{"data":{"name":"item","size":4,"status":"active"}}"#
        }
        "/api/v1/file-folders/ab/file/abcdefghijklmnop/download" => {
            r#"{"redirect":"https://cdn.uxlo.com/data"}"#
        }
        "/api.php" => r#"{"file_ok":{"item.otr2":{"filesize":"4"}}}"#,
        "/queueForFile/item.otr2" => "queueManager.init('abc')",
        "/queue/api/status/abc" => r#"{"status":"completed","download_link":"/data"}"#,
        "/api/shares/t" => r#"{"share":{"isActive":true,"originalName":"item","fileSize":4}}"#,
        "/api/tracks?id%5B%5D=12" => {
            r#"[{"name":"item","id":12,"download":{"mp3":"https://cdn.jamendo.com/data"}}]"#
        }
        "/api/v1/anonymous/upload-token" => r#"{"token":"synthetic"}"#,
        "/api/v2/file/share/children/f?page=1&sort_by=name&per_page=500&is_desc=1" => {
            r#"{"children":[{"id":13,"name":"item","size":4,"is_dir":false,"download_url":"https://cdn.fex.net/data"}]}"#
        }
        "/v2/api/files/check-links" => {
            r#"{"items":[{"fileId":"F","name":"item","size":"4","status":"valid"}]}"#
        }
        "/v2/api/download/F" => r#"{"file":{"premiumOnly":false}}"#,
        "/v2/api/download/F/link" => r#"{"url":"/data"}"#,
        "/s.ashx?c=Hi" => r#"<div class="file-details"><h2>item</h2></div>"#,
        "/JD2/api.php" => {
            r#"{"success":true,"status":0,"data":{"online":true,"filename":"item","filesize":4}}"#
        }
        "/video/-14.html" => {
            r#"<meta property="og:title" content="item"><source src="/1080.mp4" sizes="1080"><source src="/720.mp4" sizes="720">"#
        }
        "/api/video-meta?filecode=abc" => r#"{"success":true,"title":"item"}"#,
        "/api/s" => r#"{"sx":"https://playmate.to/a.m3u8"}"#,
        "/video/15/item" => r#"<source src="https://cdn.desihoes.com/item.mp4">"#,
        "/video/16" => r#"<h1>item</h1>{"id":16}"#,
        "/service/index?device=desktop&page=video&id=16" => {
            r#"{"payload":{"player":{"sources":{"mp4":[{"height":1080,"link":"/1080.mp4"},{"height":2160,"link":"/signup"},{"height":720,"link":"/720.mp4"}]}}}}"#
        }
        "/item.mp4" | "/1080.mp4" | "/data" => "data",
        "/videos/21" => r#"<source src="/bad.mp4">"#,
        "/bad.mp4" => " <html>login",
        "/videos/22" => r#"<source src="/jump.mp4">"#,
        "/api/shares/locked" => r#"{"share":{"isActive":true,"passwordProtected":true}}"#,
        "/api/shares/gone" => r#"{"share":{"isActive":false}}"#,
        "/api/video-meta?filecode=gone" => r#"{"success":false}"#,
        "/s.ashx?c=gone" => "LINK NO LONGER AVAILABLE",
        "/s.ashx?c=invalid" => "unrelated markup",
        "/watch/ZZ" => "קובץ זה נמחק",
        "/api/v1/files/1234567890123456" => {
            r#"{"data":{"status":"deleted","size":3,"name":"gone"}}"#
        }
        "/videos/25" => r#"<source src="/video.m3u8">"#,
        "/video/friends-26.html" => "You must be friends with this uploader",
        "/video/27" => "/deleted-scenes/",
        "/embed/28" => "This page could not be found",
        "/videos/23" => "cf-turnstile-response",
        "/video/24/private" => "This is a private video",
        "/api/v1/files/abcdefghijklmnop" => r#"{"data":{"name":"a/b","size":5}}"#,
        "/api/v1/files/abcdefghijklmnop/download" => {
            r#"{"error_info":{"id":"time","data":{"time":42}}}"#
        }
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
    let mut partial = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    reader.read_exact(&mut vec![0; length])?;
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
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
            .args(["--exact", "hosts_wave4_a::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W4A_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W4A_TEST") else {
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
        let expected: &[u8] = if site == "fex.net" { b"data" } else { b"at" };
        assert_eq!(data, expected, "{raw}");
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (id, expected) in [(21, Error::Protocol), (22, Error::InvalidUrl)] {
        let file = File::resolve(
            &Url::parse(&format!("https://pxp.news/videos/{id}"))?,
            cancel,
        )?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(expected));
    }
    for (url, expected) in [
        ("https://pxp.news/videos/23", Error::CaptchaRequired),
        ("https://pxp.news/videos/25", Error::Unsupported),
        (
            "https://shesfreaky.com/video/friends-26.html",
            Error::AccountRequired,
        ),
        ("https://mocha.my/dl/locked", Error::Restricted),
        ("https://mocha.my/dl/gone", Error::NotFound),
        ("https://playmate.to/watch/gone", Error::NotFound),
        ("https://megaload.org/s.ashx?c=gone", Error::NotFound),
        ("https://megaload.org/s.ashx?c=invalid", Error::Protocol),
        ("https://icerbox.biz/watch/ZZ", Error::NotFound),
        (
            "https://copycase.com/download/1234567890123456",
            Error::NotFound,
        ),
        ("https://porndoe.com/video/27", Error::NotFound),
        ("https://brighteon.com/embed/28", Error::NotFound),
        (
            "https://desihoes.com/video/24/private",
            Error::AccountRequired,
        ),
        ("https://copycase.com/file/abcdefghijklmnop", wait(42)),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(url)?, cancel).err(),
            Some(expected)
        );
    }
    assert_eq!(
        check(
            &Url::parse("https://copycase.com/file/abcdefghijklmnop")?,
            cancel
        )?
        .name,
        "a_b"
    );
    cancel.cancel();
    assert_eq!(
        check(&Url::parse("https://pxp.news/videos/11")?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
