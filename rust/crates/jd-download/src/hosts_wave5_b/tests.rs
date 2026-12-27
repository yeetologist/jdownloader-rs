use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://primeplus.pro/file/123456789abcd",
        "primeplus.pro",
        "primeplus.pro://123456789abcd",
        "item",
    ),
    (
        "https://tropicshare.com/files/2",
        "tropicshare.com",
        "tropicshare.com://2",
        "item",
    ),
    (
        "https://batocomic.net/areader?id=a&p=3",
        "bato.to",
        "https://batocomic.net/areader?id=a&p=3",
        "item.jpg",
    ),
    (
        "https://yourporntube.com/video/4/item",
        "yourporntube.com",
        "yourporntube.com://4",
        "item.mp4",
    ),
    (
        "https://tokyvideo.com/embed/5",
        "tokyvideo.com",
        "tokyvideo.com://5",
        "item.mp4",
    ),
    (
        "https://yapfiles.com/files/6/0123456789abcdef0123456789abcdef.flv",
        "yapfiles.ru",
        "yapfiles.ru://6",
        "item.flv",
    ),
    (
        "https://fileskachat.com/file/7_0123456789abcdef0123456789abcdef.html",
        "fileskachat.com",
        "https://fileskachat.com/file/7_0123456789abcdef0123456789abcdef.html",
        "item",
    ),
    (
        "https://xiaoshenke.net/videos/abc",
        "xiaoshenke.net",
        "xiaoshenke.net://abc",
        "abc.mp4",
    ),
    (
        "https://peekvids.com/watch?v=xyz",
        "peekvids.com",
        "peekvids.com://xyz",
        "item.mp4",
    ),
    (
        "https://model-kartei.de/photos/photo/10/",
        "model-kartei.de",
        "model-kartei.de://10",
        "2024-01-01_10_item.jpg",
    ),
    (
        "https://vine.co/v/A11",
        "vine.co",
        "vine.co://A11",
        "item.mp4",
    ),
    (
        "https://recordbate.com/videos/item",
        "recordbate.com",
        "recordbate.com://item",
        "item.mp4",
    ),
    (
        "https://filedo.net/d/0123456789abcdef0123456789abcdef",
        "filedo.net",
        "filedo.net://0123456789abcdef0123456789abcdef",
        "encrypted",
    ),
    (
        "https://grabitshare.com/en/file/14/",
        "grabitshare.com",
        "https://grabitshare.com/en/file/14/",
        "item",
    ),
    (
        "https://cloudgenic.net/file/0123456789abcdef0123456789abcdef",
        "cloudgenic.net",
        "cloudgenic.net://0123456789abcdef0123456789abcdef",
        "item",
    ),
    (
        "https://www.opendrive.com/files?A_16",
        "opendrive.com",
        "opendrive.com://A_16",
        "item",
    ),
];

#[test]
fn identities() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        74
    );
    for &(raw, site, key, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, key);
        let expected = match site {
            "opendrive.com" => "https://od.lk/f/A_16",
            "yapfiles.ru" => {
                "https://www.yapfiles.ru/show/6/0123456789abcdef0123456789abcdef.flv.html"
            }
            _ => raw,
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
        assert!(!is_file(&format!("https://{site}/wrong")));
    }
    for domain in ALL_DOMAINS.iter().skip_while(|d| **d != "bato.to") {
        assert_eq!(
            site_host(&format!("https://{domain}/areader?id=b&p=1")),
            Some("bato.to")
        );
    }
    for invalid in [
        "https://vine.co.bad/v/1",
        "https://user@vine.co/v/1",
        "http://vine.co:123/v/1",
        "https://od.lk/files?a",
        "https://opendrive.com/f/a",
        "https://bato.to/areader?id=a",
        "https://tokyvideo.com/embed/no",
        "https://yourporntube.com/embed/123",
    ] {
        assert!(!is_file(invalid));
    }
    Ok(())
}

fn fixture(path: &str) -> &'static str {
    match path {
        "/v1/auth/token" => r#"{"access_token":"test","refresh_token":"test"}"#,
        "/v1/files/123456789abcd" => r#"{"name":"item","size":4,"isAvailableForFree":true}"#,
        "/v1/files/aaaaaaaaaaaaa" => r#"{"name":"locked","size":4,"isAvailableForFree":false}"#,
        "/v1/files/123456789abcd/download?captchaType=invisibleReCaptcha&captchaValue=fixture&guestSpeed=false&referer=&days=90" => {
            r#"{"downloadUrl":"https://cdn.primeplus.pro/data"}"#
        }
        "/files/2" => r#"<h2>item<span>File size: 4 B</span><count>0</count><div fileid="2">"#,
        "/files/time/" => r#"{"response":{"status":"success"},"uid":"ok"}"#,
        "/areader?id=a&p=3" => {
            r#"document.title = 'item | Batoto!';<img src="https://img.bato.to/comics/test/read42/item.jpg">"#
        }
        "/video/4/item" | "/videos/item" => r#"<source src="/data" type="video/mp4">"#,
        "/embed/5" => {
            r#"global_tokyvideo_endcard_title = "item"; <source src="/data" type="video/mp4">"#
        }
        "/show/6/0123456789abcdef0123456789abcdef.flv.html?hq=1&adlt=1" => {
            r#"<title>ЯП файлы - item</title>размер: 4 B<a href="?token=ok">"#
        }
        "/file/7_0123456789abcdef0123456789abcdef.html" => "Файл:</td><td>item</td>Размер: 4 B.",
        "/videos/abc" => r#"var id = "cba"; var quality = parseInt("15");"#,
        "/watch?v=xyz" => {
            r#"<title>item - PeekVids</title><video data-src360="/wrong" data-src720="/data" data-hls-src1080="/playlist.m3u8"></video>"#
        }
        "/l.php?l=en" => "English",
        "/photos/photo/10/" => {
            r#"<div class="p-title"><a title="item"></a></div><img id="gofullscreen" src="/item.jpg">"#
        }
        "/posts/A11.json" => r#"{"description":"item","videoUrl":"https://cdn.vine.co/data"}"#,
        "/file/multiple" => {
            r#"[{"fileId":"0123456789abcdef0123456789abcdef","fileName":"encrypted","fileStatus":1,"fileSize":4}]"#
        }
        "/en/file/14/" => {
            r#"<a title="Click this to report item"></a><form name="myform" method="post" action="/next"><input name="id" value="14"></form>"#
        }
        "/next" => r#"<a href="/getfile.php?id=14">"#,
        "/file/0123456789abcdef0123456789abcdef" => {
            r#"<title>Download item</title> window.location.href = "https://cdn.cloudgenic.net/data""#
        }
        "/api/file/info.json/A_16" => r#"{"Name":"item","Size":"4","DownloadLink":"n/a"}"#,
        "/f/A_16" => r#"<a class="download" href="/download/A_16">"#,
        "/data"
        | "/files/download/?uid=ok"
        | "/comics/test/read42/item.jpg"
        | "/files/6/0123456789abcdef0123456789abcdef.flv?hq=1&token=ok"
        | "/getfile/7_0123456789abcdef0123456789abcdef"
        | "/vid/abc/1080"
        | "/item.jpg"
        | "/getfile.php?id=14"
        | "/download/A_16" => "data",
        "/videos/blocked" => "account required",
        "/videos/captcha" => "captcha_required",
        "/videos/stream" => r#"<source src="/stream.m3u8">"#,
        "/videos/bad" => r#"<source src="/bad.mp4" type="video/mp4">"#,
        "/videos/redirect" => r#"<source src="/jump.mp4" type="video/mp4">"#,
        "/bad.mp4" | "/jump.mp4" => "<html>oops",
        "/files/3" => "<span>File size: </span>",
        "/files/4" => r#"<count>0</count><div fileid="2"></div>/captcha.php?download_uid=test"#,
        "/video/5" => r#"<source src="https://vine.co/data" type="video/mp4">"#,
        "/video/6" => {
            r#"<source src="/data" type="video/mp4"><meta property="og:description" content="a/b">"#
        }
        "/embed/6" => r#"<source src="/playlist.mpd" type="video/mp4">"#,
        "/photos/photo/11/" => "assets/images/no.jpg",
        "/file/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" => "<b>Status:</b>Only for registered members<",
        "/api/file/info.json/private" => r#"{"Name":"item","DownloadLink":"n/a"}"#,
        "/f/private" => "File is private and cannot be downloaded",
        "/?d=A" => "You have got max allowed bandwidth size per hour",
        "/v/b" => "This video was deleted",
        "/upgrade" => "limit",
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
    let mut post = vec![0; length];
    reader.read_exact(&mut post)?;
    match path {
        "/files/time/" => assert_eq!(post, b"id=2"),
        "/next" => assert_eq!(post, b"id=14"),
        "/file/multiple" => assert_eq!(post, br#"["0123456789abcdef0123456789abcdef"]"#),
        _ => {}
    }
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/item.jpg" {
        "200 OK\r\nLast-Modified: Mon, 01 Jan 2024 00:00:00 GMT"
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
            .args(["--exact", "hosts_wave5_b::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env("JD_PRIMEPLUS_CLIENT_SECRET", "fixture")
            .env("JD_PRIMEPLUS_CAPTCHA", "fixture")
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W5B_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W5B_TEST") else {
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
        if !matches!(
            site,
            "recordbate.com" | "vine.co" | "cloudgenic.net" | "grabitshare.com"
        ) {
            assert_eq!(info.size, Some(4), "{site}");
        }
        assert_eq!(
            info.resumable,
            !matches!(
                site,
                "grabitshare.com" | "opendrive.com" | "tropicshare.com"
            )
        );
        let result = File::resolve(&url, &cancel);
        if site == "filedo.net" {
            assert_eq!(result.err(), Some(Error::Unsupported));
            continue;
        }
        assert!(result.is_ok(), "{site} {:?}", result.err());
        let file = result?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), key);
        let mut data = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{site}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        data.clear();
        file.get(&Client::new()?, &headers)?
            .into_body()
            .read_to_end(&mut data)?;
        let expected: &[u8] = if file.resumable() { b"at" } else { b"data" };
        assert_eq!(data, expected);
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (path, e) in [("bad", Error::Protocol), ("redirect", Error::InvalidUrl)] {
        let file = File::resolve(
            &Url::parse(&format!("https://recordbate.com/videos/{path}"))?,
            cancel,
        )?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(e));
    }
    for (path, e) in [
        ("primeplus.pro/file/aaaaaaaaaaaaa", Error::AccountRequired),
        ("tropicshare.com/files/3", Error::NotFound),
        ("tropicshare.com/files/4", Error::CaptchaRequired),
        ("yourporntube.com/video/5", Error::InvalidUrl),
        ("tokyvideo.com/embed/6", Error::Unsupported),
        ("model-kartei.de/photos/photo/11/", Error::AccountRequired),
        (
            "cloudgenic.net/file/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            Error::AccountRequired,
        ),
        ("od.lk/d/private", Error::AccountRequired),
        ("recordbate.com/videos/stream", Error::Unsupported),
        ("recordbate.com/videos/captcha", Error::CaptchaRequired),
        ("recordbate.com/videos/blocked", Error::AccountRequired),
        ("peekvids.com/v/b", Error::NotFound),
        ("grabitshare.com/?d=A", wait(600)),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(&format!("https://{path}"))?, cancel).err(),
            Some(e),
            "{path}"
        );
    }
    assert_eq!(
        check(&Url::parse("https://yourporntube.com/video/6")?, cancel)?.name,
        "a_b.mp4"
    );
    cancel.cancel();
    assert_eq!(
        check(&Url::parse("https://vine.co/v/A11")?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
