use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const OTR: &str =
    "http://81.95.11.23/download/1/2/3/0123456789abcdef0123456789abcdef/de/item.otrkey";
const CASES: &[(&str, &str, &str, &str, Option<Error>)] = &[
    (
        "http://mvpdj.cn/song/player/1",
        "dj1234.com",
        "mvpdj_com://1",
        "item.mp3",
        None,
    ),
    (
        "https://www.rtve.es/play/audios/show/title/2/?modl=COMTS",
        "rtve.es",
        "rtve.es://2",
        "item.mp3",
        Some(Error::Unsupported),
    ),
    (
        "http://shutterstock.com/pic-3/item.html",
        "shutterstock.com",
        "",
        "item.jpg",
        None,
    ),
    (
        "https://focus.de/news/story",
        "focus.de",
        "",
        "item.mp4",
        None,
    ),
    (
        "https://huaban.com/pins/5",
        "huaban.com",
        "huabancom://5",
        "5.png",
        None,
    ),
    (
        "https://abc.net.au/doublej/programs/show/item/6",
        "doublej.net.au",
        "",
        "item.m4a",
        None,
    ),
    (
        "https://mac.filehorse.com/download-item/7/",
        "filehorse.com",
        "",
        "item.exe",
        None,
    ),
    (
        "https://player.bfi.org.uk/film/item",
        "player.bfi.org.uk",
        "",
        "bfiorguk_item.mp4",
        Some(Error::Unsupported),
    ),
    (
        "https://77disk.com/down/Ab9",
        "77file.com",
        "77file.com://Ab9",
        "item.zip",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://xup.to/dl,11/item/",
        "xup.in",
        "xup.in://11",
        "item.bin",
        None,
    ),
    (OTR, "onlinetvrecorder.com", "", "item.otrkey", None),
    (
        "https://uupload.ir/view/item",
        "uupload.ir",
        "uupload.ir://item",
        "item.txt",
        None,
    ),
    (
        "https://updates.oracle.com/Orion/Services/download/x?aru=14&patch_file=item.zip",
        "oracle.com",
        "",
        "item.zip",
        Some(Error::AccountRequired),
    ),
    (
        "https://api.video.mail.ru/videos/embed/a/b/album/16.html",
        "my.mail.ru",
        "my.mail.ru://16",
        "item.mp4",
        None,
    ),
];
#[test]
fn identities() -> Test {
    let domains: std::collections::HashSet<_> = ALL_DOMAINS.iter().collect();
    assert_eq!(domains.len(), 25);
    for &(raw, site, id, _, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, if id.is_empty() { raw } else { id });
        let expected = match site {
            "dj1234.com" => "https://www.dj1234.com/music/info-1",
            "77file.com" => "https://77disk.com/s/Ab9",
            "my.mail.ru" => "https://my.mail.ru/a/b/video/album/16.html",
            _ => raw,
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
    }
    for raw in [
        "https://mvpdj.com/music/info-9",
        "https://rtve.es/infantil/serie/a/video/b/32/",
        "https://doublej.net.au/programs/a/b",
        "https://filehorse.com/download-app/",
        "http://77file.com/file/abc.html",
        "http://xup.in/dl,22",
        "https://download.oracle.com/download?fileName=x&token=test",
        "http://my.mail.ru/jdeatme123",
        "https://my.mail.ru/video/embed/-42",
        "https://my.mail.ru/video/top#video=/a/b/c/42",
        "https://my.mail.ru/a/b/video/embed/c/42",
        "https://videoapi.my.mail.ru/videos/embed/a/b/c/42.html",
    ] {
        assert!(is_file(raw), "{raw}");
    }
    for raw in [
        "https://f95zone.to/attachments/item.1/",
        "https://trinimixzone.com/forum/showthread.php?tid=1",
        "https://shutterstock.com/pic-3/item.html",
        "http://abc.net.au/doublej/programs/a/b/1",
        "https://user@focus.de/x",
        "https://huaban.com:999/pins/1",
        "https://notoracle.com/download?fileName=x&token=t",
        "https://xup.in/dl,x",
        "https://77file.com/s/",
        "https://rtve.es/play/videos/x/1",
        "https://player.bfi.org.uk/films/x",
        "https://onlinetvrecorder.com/download/1",
        "https://filehorse.com/download-item",
        "https://my.mail.ru/a/b/video/embed/c/a",
        "https://mvpdj.cn/music/info-foo",
        "https://uupload.ir/view/",
    ] {
        assert!(!is_file(raw), "{raw}");
        assert_eq!(site_host(raw), None);
        assert_eq!(canonical(raw), Err(Error::InvalidUrl));
        assert_eq!(link_id(raw), Err(Error::InvalidUrl));
    }
    Ok(())
}

fn fixture(path: &str) -> &'static str {
    match path {
        "/music/info-1" => r#"<a data-id="1" href="/music/info-1">item</a><audio src="/data.mp3">"#,
        "/api/audios/2.json" => {
            r#"{"page":{"items":[{"pubState":{"code":"PUB"},"longTitle":"item"}]}}"#
        }
        "/en/pic-3/item.html" => {
            r#"<meta property="og:title" content="item"><img class="thumb_image"  src="http://image.shutterstock.com/data">"#
        }
        "/news/story" => {
            r#"asset_id: '99' videoplayer.focus.de/p/player/latest/tfa.js?key=abc "vms_id":"test""#
        }
        "/api/v1/content/test" => {
            r#"{"result":{"title":"item","videoRenditions":[{"name":"SD","src":"/wrong"},{"name":"HD","src":"/data"}]}}"#
        }
        "/pins/5" => {
            r#"<div data-content-id="5"><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"pin":{"file":{"key":"data.png"}}}}}</script>"#
        }
        "/doublej/programs/show/item/6" => {
            r#""arid": "papi:abc" Try to <a href="https://www.abc.net.au/data.mp3">"#
        }
        "/api/v1/programitems/abc.json" => r#"{"title":"item"}"#,
        "/download-item/7/" => r#"<title>item</title><span id="btn_file_size">(4 B)</span>"#,
        "/download-item/7/download/" => r#"<a href="https://filehorse.com/download/file/item">"#,
        "/film/item" => r#"<meta property="og:title" content="Watch item"><div data-video="8">"#,
        "/s/Ab9" => {
            r#"<form method="post" action="/meta"><input name="file_pwd" value="9"></form>"#
        }
        "/meta" => {
            r#"<div class="fs-5">item.zip</div>文件大小：</b><span class="text-primary fw-bold">4 M</span>file_id=9"#
        }
        "/ajax_new.php" => r#"{"waittime":1}"#,
        "/dl,11/item/" => {
            r#"<legend><b>Download: item.bin</b></legend><li>File Size: 4 B</li><form action="/post" method="post"><input name="file" value="11"></form>"#
        }
        "/view/item" => r"<h1><b>دانلود item.txt</b></h1>File Size:<br> 4 B< 'filename':'test&1'",
        "/linkbuild.php" => "https://s.uupload.ir/filelink/data",
        "/a/b/video/album/16.html" | "/a/b/video/album/31.html" => "movie",
        "/a/b/ajax" => r#"{"signVideoUrl":"/signed","videoTitle":"item"}"#,
        "/signed" => r#"{"videos":[{"key":"1080p","url":"/data"},{"key":"360p","url":"/wrong"}]}"#,
        "/data"
        | "/data.mp3"
        | "/data.png"
        | "/post"
        | "/filelink/data"
        | "/download/file/item" => "data",
        p if p.ends_with("/item.otrkey") => "data",
        p if p.ends_with("/queued.otrkey") => {
            r#"var apilink = "http://www.onlinetvrecorder.com/status""#
        }
        "/status" => r#"{"queueposition":3,"refreshTime":"45"}"#,
        "/download-locked/" => "<title>locked</title>",
        "/download-locked/download/" => "google.com/recaptcha/",
        "/film/paid" => "paid",
        "/music/info-31" => r#"<div data-id="1">"#,
        "/pins/31" => r#"<div data-content-id="1">"#,
        "/api/videos/31.json" => r#"{"page":{"items":[{"pubState":{"code":"DESPU"}}]}}"#,
        "/en/pic-31/gone.html" => r#"<div class="photo-error">"#,
        "/no-video" => "no video",
        "/programs/a/gone" => "no content",
        "/download-gone/" => ">Page Not Found",
        "/s/31" => "此文件已被用户删除",
        "/dl,31" => "Datei existiert nicht",
        "/view/gone" => r#"class="message_box""#,
        "/hls" => r#"hdurl = "https://focus.de/a.m3u8""#,
        "/bad" => r#"hdurl = "https://focus.de/fake""#,
        "/jump" => r#"hdurl = "https://focus.de/redirect""#,
        "/fake" => " <html>login",
        "/redirect" | "/limit" => "redirect",
        "/dl,32" => {
            r#"<legend><b>Download: item.bin</b></legend><li>File Size: 4 B</li><form><input name="vchep"></form>"#
        }
        "/dl,33" => {
            r#"<legend><b>Download: item.bin</b></legend><li>File Size: 4 B</li><form><input name="vpass"></form>"#
        }
        "/safe" => r#"<title>../name</title><script>{"video":{"contentUrl":"/data"}}</script>"#,
        "/programs/a/b" => r#"{"url":"https://abc.net.au/item.aac"}"#,
        _ => "",
    }
}

fn serve(mut socket: TcpStream, offline: bool) -> io::Result<()> {
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let full = line.split_whitespace().nth(1).unwrap_or_default();
    let path = full.split('?').next().unwrap_or_default();
    let mut length = 0;
    let mut headers = String::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
        headers.push_str(&h.to_ascii_lowercase());
    }
    let mut input = vec![0; length];
    reader.read_exact(&mut input)?;
    let valid = match path {
        "/post" => input == b"file=11" && headers.contains("cookie: test=yes"),
        "/meta" => input == b"file_pwd=9",
        "/linkbuild.php" => {
            input == b"filename=test%261" && headers.contains("x-requested-with: xmlhttprequest")
        }
        "/api/v1/content/test" => headers.contains("x-dl8-licensekey: abc"),
        "/a/b/ajax" => {
            headers.contains("cookie: ero_accept=1")
                && headers.contains("x-requested-with: xmlhttprequest")
        }
        _ => true,
    };
    let retry = path == "/linkbuild.php" && !headers.contains("cookie: retry=yes");
    let body = if retry {
        r#"<meta http-equiv="refresh">"#
    } else if full.contains("arg_id=31&") {
        ">Access to video denied<"
    } else {
        fixture(path)
    };
    let partial = headers.contains("range: bytes=1-2") && body == "data";
    let code = if offline || body.is_empty() || !valid {
        "404 Missing"
    } else if retry {
        "200 OK\r\nSet-Cookie: retry=yes; Path=/"
    } else if partial {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if path == "/redirect" {
        "302 Found\r\nLocation: https://xup.in/data"
    } else if path == "/limit" {
        "429 Limit\r\nRetry-After: 40"
    } else if path == "/dl,11/item/" {
        "200 OK\r\nSet-Cookie: test=yes; Path=/"
    } else {
        "200 OK"
    };
    let mime = if body == "data" || path == "/fake" {
        "application/octet-stream"
    } else {
        "text/html"
    };
    let body = if partial { "at" } else { body };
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
            .args(["--exact", "hosts_wave4_f::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W4F_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W4F_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name, error) in CASES {
        let u = Url::parse(raw)?;
        let result = if raw == OTR {
            File::inspect(&net, &u, &cancel, false, 3600).map(|f| f.info)
        } else {
            check(&u, &cancel)
        };
        if mode == "offline" && site != "oracle.com" {
            assert_eq!(result, Err(Error::NotFound), "{raw}");
            continue;
        }
        assert!(result.is_ok(), "{raw} {result:?}");
        let info = result?;
        assert_eq!(info.site, site);
        assert_eq!(info.name, name, "{raw}");
        if site == "77file.com" {
            assert_eq!(info.size, Some(4_000_000));
        }
        if site == "focus.de" {
            assert_eq!(info.id, "focus.de://99");
        }
        if site == "doublej.net.au" {
            assert_eq!(info.id, "doublej.net.au://abc");
        }
        let resolved = if raw == OTR {
            File::inspect(&net, &u, &cancel, true, 3600)
        } else {
            File::resolve(&u, &cancel)
        };
        if let Some(e) = error {
            assert_eq!(resolved.err(), Some(e), "{raw}");
            continue;
        }
        let file = resolved?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), info.id);
        assert_eq!(file.max_chunks(1000), info.max_chunks);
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
        let expected: &[u8] = if matches!(site, "xup.in" | "huaban.com") {
            b"data"
        } else {
            b"at"
        };
        assert_eq!(data, expected, "{raw}");
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for raw in [
        "https://dj1234.com/music/info-31",
        "https://rtve.es/play/videos/a/b/31/",
        "http://shutterstock.com/pic-31/gone.html",
        "https://focus.de/no-video",
        "https://huaban.com/pins/31",
        "https://doublej.net.au/programs/a/gone",
        "https://filehorse.com/download-gone/",
        "https://77file.com/s/31",
        "https://xup.in/dl,31",
        "https://uupload.ir/view/gone",
        "https://my.mail.ru/a/b/video/album/31.html",
    ] {
        assert_eq!(
            check(&Url::parse(raw)?, cancel),
            Err(Error::NotFound),
            "{raw}"
        );
    }
    for (raw, e) in [
        (
            "https://player.bfi.org.uk/film/paid",
            Error::AccountRequired,
        ),
        (
            "https://filehorse.com/download-locked/",
            Error::CaptchaRequired,
        ),
        ("https://xup.in/dl,32", Error::CaptchaRequired),
        ("https://xup.in/dl,33", Error::Restricted),
        ("https://focus.de/hls", Error::Unsupported),
        ("https://focus.de/limit", wait(40)),
        ("http://my.mail.ru/jdeatme42", Error::Unsupported),
        ("https://f95zone.to/file", Error::InvalidUrl),
        ("https://trinimixzone.com/file", Error::InvalidUrl),
    ] {
        let u = Url::parse(raw)?;
        assert_eq!(File::resolve(&u, cancel).err(), Some(e), "{raw}");
    }
    for (path, e) in [("bad", Error::Protocol), ("jump", Error::InvalidUrl)] {
        let file = File::resolve(&Url::parse(&format!("https://focus.de/{path}"))?, cancel)?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(e));
    }
    assert_eq!(
        check(&Url::parse("https://focus.de/safe")?, cancel)?.name,
        ".._name.mp4"
    );
    assert_eq!(
        check(&Url::parse("https://doublej.net.au/programs/a/b")?, cancel)?.name,
        "_programs_a_b.aac"
    );
    assert_eq!(
        File::inspect(net, &Url::parse(OTR)?, cancel, true, 28800).err(),
        Some(wait(57600))
    );
    let queued = Url::parse(&OTR.replace("item.otrkey", "queued.otrkey"))?;
    assert_eq!(
        File::inspect(net, &queued, cancel, true, 100).err(),
        Some(wait(45))
    );
    cancel.cancel();
    assert_eq!(
        File::resolve(&Url::parse(OTR)?, cancel).err(),
        Some(Error::Cancelled)
    );
    Ok(())
}
