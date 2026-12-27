use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://hotscope.tv/video/Ab",
        "hotscope.tv",
        "Ab",
        "a_b.mp4",
    ),
    (
        "https://hshop.erista.me/t/2",
        "hshop.erista.me",
        "2",
        "ID item.cia",
    ),
    ("https://fux.com/video/3", "fux.com", "3", "item.mp4"),
    (
        "https://cdn.anyhentai.com/item.mp4?t=4",
        "anyhentai.com",
        "item",
        "item.mp4",
    ),
    (
        "https://hdpussy.xxx/video/0123456789abcdef0123456789abcdef/",
        "hdpussy.xxx",
        "0123456789abcdef0123456789abcdef",
        "item.mp4",
    ),
    ("https://girlshare.ro/6.0", "girlshare.ro", "6.0", "item"),
    (
        "https://fstore.biz/file/ABCDEFGHIJKL",
        "fstore.biz",
        "ABCDEFGHIJKL",
        "item",
    ),
    (
        "https://zzup.com/viewimage/a/b/c/item.html",
        "zzup.com",
        "item",
        "item.jpg",
    ),
    (
        "https://filetransfer.io/data-package/A9",
        "filetransfer.io",
        "A9",
        "item.zip",
    ),
    (
        "https://eltrecetv.com.ar/news-10/",
        "eltrecetv.com.ar",
        "10",
        "item - news.mp4",
    ),
    (
        "https://directupload.eu/file/d/11/item_jpg.htm",
        "directupload.eu",
        "11",
        "item.jpg",
    ),
    ("https://s.dosya.tc/item.html", "dosya.tc", "", "item"),
    (
        "https://cehennempass.pw/download/abcdefghijkl",
        "cehennempass.pw",
        "abcdefghijkl",
        "item",
    ),
    (
        "https://download.cnet.com/item/Win-14.html",
        "cnet.com",
        "14",
        "item - Win",
    ),
    (
        "https://hostuje.net/file.php?id=A15",
        "hostuje.net",
        "A15",
        "item",
    ),
    (
        "https://hqwo.cc/player/0123456789abcdef0123456789abcdef",
        "hqwo.cc",
        "0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef.mp4",
    ),
];

#[test]
fn identities() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 20);
    for &(url, site, fid, _) in CASES {
        assert!(is_file(url));
        assert_eq!(canonical(url)?, url);
        assert_eq!(site_host(url), Some(site));
        assert_eq!(
            link_id(url)?,
            if site == "dosya.tc" {
                url.into()
            } else {
                format!("{site}://{fid}")
            }
        );
        assert!(!is_file(&url.replace(site, &format!("{site}.invalid"))));
    }
    for (raw, expected) in [
        ("http://m.4tube.com/videos/1", "https://4tube.com/videos/1"),
        (
            "http://4tube.com/embed/1",
            "https://www.4tube.com/videos/1/dummytext",
        ),
        ("http://fux.com/embed/1", "https://fux.com/video/1"),
        ("https://uploadfree.info/file/ABCDEFGHIJKL", CASES[6].0),
        ("https://2speed.net/file/ABCDEFGHIJKL", CASES[6].0),
        (
            "https://directupload.net/file/d/11/item_jpg.htm",
            CASES[10].0,
        ),
    ] {
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(link_id(raw)?, link_id(expected)?);
    }
    assert_eq!(
        link_id("https://hotscope.tv/old/123")?,
        "hotscope.tv://old_123"
    );
    assert_eq!(
        link_id("https://hshop.erista.me/landing.html?id=2")?,
        "hshop.erista.me://2"
    );
    for bad in [
        "https://anyhentai.com/a.mp4",
        "https://dosya.tc/index.html",
        "https://m.4tube.com/embed/1",
        "https://hostuje.net/file.php",
        "http://user@hotscope.tv/video/1",
        "https://filetransfer.io:91/data-package/a",
        "https://cnet.com/x/y-1.html",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str, post: &[u8]) -> &'static str {
    match path {
        "/video/Ab" => r#"{"name":"a/b","contentUrl":"https://cdn.hotscope.tv/data"}"#,
        "/t/2" => {
            r#"<p>Title ID: <span>ID</span><div class="title-name"><h2>item</h2>Size: <span>4 B</span><a href="https://download1.erista.me/content/2?token=abc">Direct Download"#
        }
        "/video/3" => r#"<meta property="og:title" content="item | site">{"mediaId":123}"#,
        "/123/desktop/1080+720+480+360+240" => {
            r#"{"1080":{"status":"success","token":"https://cdn.fux.com/missing.mp4"},"480":{"status":"success","token":"https://cdn.fux.com/wrong.mp4"},"720":{"status":"success","token":"https://cdn.fux.com/data.mp4"}}"#
        }
        "/video/0123456789abcdef0123456789abcdef/" => {
            r#"<div class="title-box">item</div>file: "https://hdpussy.xxx/data""#
        }
        "/6.0" => {
            r#"title = "item";</H3><br>4 B , <form action="/fpa/"><input name="url" value="aHR0cHM6Ly9naXJsc2hhcmUucm8vZGF0YQ=="></form>"#
        }
        "/file/ABCDEFGHIJKL" if post == b"type=file_download&ref=&token=ok" => {
            r#"{"msg":"https://cdn.fstore.biz/data"}"#
        }
        "/file/ABCDEFGHIJKL" => "<title>Download File item (4 B)</title>file_download('1','ok')",
        "/viewimage/a/b/c/item.html" => r#"<img src="/a/showimage/item">"#,
        "/data-package/A9" => r#"<title>item - FileTransfer.io</title><div data-bytes="4">"#,
        "/news-10/" => r#"<p class="article__dropline">news</p><div data-content-id="10">"#,
        "/content/10" => {
            r#"{"video_name":"item","sources":[{"src":"https://cdn.vodgc.net/data.mp4"}]}"#
        }
        "/file/d/11/item_jpg.htm" => "Dateigröße: 4 B |",
        "/item.html" => {
            r#"Dosya Adı : <span>item</span>Dosya Boyutu : <span>4 B</span><a href="/data" id="download">"#
        }
        "/download/abcdefghijkl" => r#"<h5>item</h5>720p (4 B)<i data-quality="720">"#,
        "/process_quality_selection.php"
            if post == b"video_id=abcdefghijkl&selected_quality=720" =>
        {
            r#"{"download_link":"/data"}"#
        }
        "/item/Win-14.html" => r#"<a href="/download/item/go.html">"#,
        "/download/item/go.html" => r#"<a href="/internalDownload">"#,
        "/internalDownload" => r#"<a href="/download-launch?token=ok">"#,
        "/file.php?id=A15" => {
            r#"<form method="post" action="/file.php"><input name="name" value="item"></form><b>Rozmiar:</b>4 B<br>"#
        }
        "/file.php" if post == b"name=item" => "redirect",
        "/player/0123456789abcdef0123456789abcdef" => "'https://hqwo.cc/runplayer/16'",
        "/runplayer/16" => {
            r#"play([{"label":"1080p","file":"/stream.m3u8"},{"label":720,"file":"/data"},{"label":360,"file":"/wrong"}])"#
        }
        "/data"
        | "/data.mp4"
        | "/item.mp4?t=4"
        | "/content/2?token=abc"
        | "/a/showimage/item"
        | "/data-package/A9/download"
        | "/down/d/11/item_jpg.htm"
        | "/download-launch?token=ok" => "data",
        "/video/bad" => r#"{"contentUrl":"https://hotscope.tv/bad.mp4"}"#,
        "/video/jump" => r#"{"contentUrl":"https://hotscope.tv/jump.mp4"}"#,
        "/jump.mp4" | "/bad.mp4" => "<html>oops",
        "/t/3" => r#"<div data-sitekey="test">"#,
        "/video/hls" => r#"{"contentUrl":"https://hotscope.tv/a.m3u8"}"#,
        "/video/evil" => r#"{"contentUrl":"https://fux.com/data"}"#,
        "/data-package/paid" => "paid",
        "/data-package/paid/download" => "redirect",
        "/download/aaaaaaaaaaaa" => "İndirme yapmıyorsanız 3 dakika içinde normale dönecektir",
        "/file/ZZZZZZZZZZZZ" => r#"<title>Download File item (4 B)</title><form name="F1"></form>"#,
        "/file.php?id=bad" => "access denied",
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
    let body = fixture(path, &post);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/file.php" && body == "redirect" {
        "302 Found\r\nLocation: /data"
    } else if path == "/data-package/paid/download" {
        "302 Found\r\nLocation: /premium"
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
            .args(["--exact", "hosts_wave5_e::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W5E_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W5E_TEST") else {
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
        if !matches!(
            site,
            "hdpussy.xxx" | "eltrecetv.com.ar" | "hqwo.cc" | "cnet.com"
        ) {
            assert_eq!(info.size, Some(4), "{site}");
        }
        let result = File::resolve(&url, &cancel);
        assert!(result.is_ok(), "{site} {:?}", result.err());
        let file = result?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), info.id);
        assert_eq!(
            file.resumable(),
            !matches!(
                site,
                "girlshare.ro" | "hostuje.net" | "directupload.eu" | "hshop.erista.me"
            )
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
        errors(&net, &cancel)?;
    }
    Ok(())
}
fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (path, error) in [
        ("hotscope.tv/video/bad", Error::Protocol),
        ("hotscope.tv/video/jump", Error::InvalidUrl),
        ("filetransfer.io/data-package/paid", Error::AccountRequired),
    ] {
        let file = File::resolve(&Url::parse(&format!("https://{path}"))?, cancel)?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(error));
    }
    for (path, error) in [
        ("hotscope.tv/video/hls", Error::Unsupported),
        ("hotscope.tv/video/evil", Error::InvalidUrl),
        ("hshop.erista.me/t/3", Error::CaptchaRequired),
        ("cehennempass.pw/download/aaaaaaaaaaaa", wait(180)),
        ("fstore.biz/file/ZZZZZZZZZZZZ", Error::CaptchaRequired),
        ("hostuje.net/file.php?id=bad", Error::Restricted),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(&format!("https://{path}"))?, cancel).err(),
            Some(error),
            "{path}"
        );
    }
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn page_errors() -> Test {
    for (site, body, expected) in [
        (
            "hshop.erista.me",
            "<p>Failed loading Title",
            Error::NotFound,
        ),
        ("hdpussy.xxx", "<h2>This page not found", Error::NotFound),
        (
            "girlshare.ro",
            "<b>Acest fisier nu exista.</b>",
            Error::NotFound,
        ),
        (
            "filetransfer.io",
            "<title>Data package deleted - FileTransfer.io</title>",
            Error::NotFound,
        ),
        ("directupload.eu", "hochgeladen am  |", Error::NotFound),
        ("dosya.tc", "<br>Dosya bulunamadı", Error::NotFound),
        (
            "hostuje.net",
            "<b>Podany plik nie został odnaleziony",
            Error::NotFound,
        ),
        (
            "cnet.com",
            "Whoops! You broke the Internet!",
            Error::NotFound,
        ),
        (
            "cehennempass.pw",
            r#"const expires = new Date("2000-01-01T00:00:00.000Z");"#,
            wait(10),
        ),
        (
            "fstore.biz",
            "Please choose a server to download",
            Error::Unsupported,
        ),
    ] {
        let url = Url::parse(&format!("https://{site}/page"))?;
        assert_eq!(
            pages::errors(site, &url, body, true),
            Err(expected),
            "{site}"
        );
    }
    Ok(())
}
