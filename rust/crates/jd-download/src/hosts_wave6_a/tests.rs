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
    Option<Error>,
);
const CASES: &[Case] = &[
    (
        "http://flash-files.com/F-a",
        "flash-files.com",
        "flash-files.com://F-a",
        "flash.zip",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://www.gigapeta.com/dl/G_1",
        "gigapeta.com",
        "gigapeta.com://G_1",
        "giga.zip",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://www.tvigle.ru/video/show/",
        "tvigle.ru",
        "https://www.tvigle.ru/video/show/",
        "TV.mp4",
        None,
    ),
    (
        "https://porrfilmer.biz/video/42/a-b/",
        "porrfilmer.biz",
        "porrfilmer.biz://42",
        "a b.mp4",
        None,
    ),
    (
        "https://pornhex.com/video/embed/Ab",
        "pornhex.com",
        "pornhex.com://Ab",
        "My Clip.mp4",
        None,
    ),
    (
        "https://sexmovieporn.com/a/b.html",
        "pornos.cc",
        "https://sexmovieporn.com/a/b.html",
        "A & B.mp4",
        None,
    ),
    (
        "https://firefile.cc/drive/s/Hash!Secret",
        "firefile.cc",
        "firefile.cc://Hash",
        "Hash",
        Some(Error::Unsupported),
    ),
    (
        "https://nonktube.com/video/my-clip",
        "nonktube.com",
        "nonktube.com://my-clip",
        "my clip.mp4",
        None,
    ),
    (
        "https://luscious.net/videos/a_b_99",
        "luscious.net",
        "luscious.net://a_b_99",
        "a b.mp4",
        None,
    ),
    (
        "https://kshared.com/file/k1/item",
        "kshared.com",
        "kshared.com://k1",
        "shared.zip",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://sdilej.cz/abc/a-zip",
        "sdilej.cz",
        "sdilej.cz://abc",
        "test.zip",
        None,
    ),
    (
        "https://issuu.com/author/docs/book",
        "issuu.com",
        "https://issuu.com/author/docs/book",
        "Book.pdf",
        None,
    ),
    (
        "https://gigabaza.ru/download/9.html",
        "gigabaza.ru",
        "gigabaza.ru://9",
        "9_Text.zip",
        None,
    ),
    (
        "http://xunniupan.com/down2-abc.html",
        "xunniuyun.com",
        "xunniuyun.com://abc",
        "test.rar",
        Some(Error::CaptchaRequired),
    ),
    (
        "https://567file.com/file-32.html",
        "567yun.cn",
        "567yun.cn://32",
        "file.rar",
        None,
    ),
    (
        "https://kwik.si/e/XYZ",
        "kwik.cx",
        "kwik.cx://XYZ",
        "item.mp4",
        None,
    ),
];

#[test]
fn identities() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 30);
    for &(raw, site, id, _, _) in CASES {
        assert!(is_file(raw));
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, id);
        let expected = match site {
            "xunniuyun.com" => "https://www.xunniuyun.com/file-abc.html".to_owned(),
            "kwik.cx" => "https://kwik.si/f/XYZ".to_owned(),
            _ => raw.replace("http://", "https://"),
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(&expected)?, expected);
        assert!(!is_file(&format!("https://{site}/")));
    }
    for &domain in ALL_DOMAINS {
        let path = match domain {
            "porno-austria.at" | "pornos.cc" => "/a/b.html",
            "omapornos.com" => "/3-sample.html/",
            "kwik.cx" => "/e/K",
            "567yun.cn" | "567pan.cn" => "/file-33.html",
            d if d.starts_with('x') => "/file-abc.html",
            _ => continue,
        };
        assert!(is_file(&format!("https://{domain}{path}")));
    }
    for raw in [
        "https://luscious.net/albums/a/id/42",
        "https://www.firefile.cc/drive/s/H!K",
        "https://kwik.si.evil/f/X",
        "https://user@kwik.si/f/X",
        "https://gigapeta.com:9090/dl/abc",
        "https://567yun.cn/down-ab.html",
        "https://pornhex.com/video/embedder",
        "https://tvigle.ru/video/4",
        "https://issuu.com/user/docs/x/y",
        "https://www.issuu.com/user/docs/x",
    ] {
        assert_eq!(canonical(raw), Err(Error::InvalidUrl), "{raw}");
    }
    assert!(is_file("https://cloud.tvigle.ru/video/42"));
    assert!(is_file("https://luscious.net/pictures/sample/id/23/"));
    Ok(())
}

fn fixture(path: &str) -> &'static str {
    match path {
        "/F-a" => {
            r#"<div role="tabpanel">Filename: <span>flash.zip</span>FileSize: <span>4 B</span></div><form method="post" action="/freedownload.php"><input name="hash" value="A"></form>"#
        }
        "/freedownload.php" => r#"counter = 23; <form action="/download.php"></form>"#,
        "/dl/G_1" => {
            r#"<img src="a" alt="file" />-->giga.zip</td></tr><tr><th>Size</th><td>4 B</td>"#
        }
        "/video/show/" => "var cloudId = '22';",
        "/api/bff/updateAppToken" => r#"{"token":"app"}"#,
        "/api/video/22/" => r#"{"name":"TV","content_id":44}"#,
        "/api/play/video/44/" => {
            r#"{"playlist":{"items":[{"videos":{"mp4":{"1080p":"/data","720p":"/bad"}},"video_files_size":{"mp4":{"1080p":4}}}]}}"#
        }
        "/video/42/a-b/" => r#"<source src="https://cdn.porrfilmer.biz/data" type="video/mp4">"#,
        "/video/embed/Ab" => {
            r#"clickUrl = 'https://pornhex.com/video/My-Clip'; videoSources=[{"file":"https://pornhex.com/data","label":"720p","key":"h1"},{"src":"/bad","res":360}]"#
        }
        "/a/b.html" => {
            r#"<title>A &amp; B pornos.cc</title>{"contentUrl":"https://cdn.pornos.cc/file.mp4"}"#
        }
        "/secure/drive/shareable-links/Hash?&withEntries=true" => {
            r#"{"link":{"entry":{"file_size":4,"name":"encrypted"}}}"#
        }
        "/video/my-clip" => {
            r#"sources: [{"file":"/bad","label":"360p"},{"src":"/data","res":720},{"src":"/bad.mpd","res":1080}]"#
        }
        "/videos/a_b_99" => {
            r#"<source src="https://luscious.net/360.mp4"><source src="https://luscious.net/720.mp4">"#
        }
        "/file/k1/item" => r#"hash: "bearer""#,
        "/v1/drive/get_download" => r#"{"file":{"name":"shared.zip","size":4}}"#,
        "/abc/a-zip" => r#"<h1>test.zip</h1>Velikost:</b>4 B<input name="file_id" value="12">"#,
        p if p.starts_with("/oembed?format=json&url=") => {
            r#"{"title":"Book","thumbnail_url":"https://image.issuu.com/42/page.jpg"}"#
        }
        "/call/document-page/document-download/author/book" => {
            r#"{"url":"https://issuu.com/data"}"#
        }
        "/download/9.html" => {
            r#"<h2>Страница скачивания Text</h2><form action="/archive" method="POST"><input name="id" value="9"><select name="doc_type"></select></form>"#
        }
        "/file-abc.html" => {
            r#"<div class="span4"><h1>test.rar</h1></div>文件大小：4 B<a href="/down2-abc.html">"#
        }
        "/down2-abc.html" => "/down-abc.html",
        "/down-abc.html" => "imagecode.php",
        "/file-32.html" => "<h1>file.rar</h1>文件大小：4 B&nbsp; down2-32.html",
        "/down2-32.html" => "/down-32.html",
        "/down-32.html" => "sign=abcd",
        "/ajax.php" => r#"<a href="/dl.php?id=32">"#,
        "/f/XYZ" => {
            r#"File name</strong>: item.mp4<br>Size</strong>: <abbr title="4 Bytes"><input name="_token" value="t+1">"#
        }
        "/data"
        | "/data?h=h1"
        | "/file.mp4"
        | "/720.mp4"
        | "/free/index.php?id=12"
        | "/archive"
        | "/dl.php?id=32"
        | "/d/XYZ" => "data",
        "/video/bad" => r#"sources: ["/bad.mp4"]"#,
        "/bad.mp4" => "<html>Login</html>",
        "/video/adaptive" => r#"sources: ["/stream.m3u8"]"#,
        "/video/jump" => r#"sources: ["/jump.mp4"]"#,
        "/jump.mp4" => "redirect",
        "/video/foreign" => r#"sources: ["https://kwik.si/data"]"#,
        "/dl/register" => "To download this file please register",
        "/file-99.html" => "文件不存在或已删除",
        "/video/restricted" => r#"sources: ["/blocked"]"#,
        "/blocked" => "captcha.php",
        "/video/limit" => r#"sources: ["/limit"]"#,
        "/limit" => "retry",
        "/f/locked" => "premium only",
        "/dead" => "Soubor byl smazan",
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
        "/freedownload.php" => assert_eq!(payload, "hash=A"),
        "/dl/G_1" => assert!(headers.contains("lang=us")),
        "/api/video/22/" => assert!(headers.contains("authorization: token app")),
        "/api/play/video/44/" => assert!(!headers.contains("authorization:")),
        "/v1/drive/get_download" => {
            assert_eq!(payload, r#"{"fileid":"k1"}"#);
            assert!(headers.contains("authorization: bearer bearer"));
        }
        "/archive" => {
            assert!(payload.contains("doc_type=docx"));
            assert!(payload.contains("submit="));
        }
        "/ajax.php" => {
            assert!(headers.contains("x-requested-with: xmlhttprequest"));
            assert_eq!(payload, "action=load_down_addr10&file_id=32&sign=abcd");
        }
        "/d/XYZ" => {
            assert_eq!(payload, "_token=t%2B1");
            assert!(headers.contains("cookie: jsessionid=abc"));
        }
        _ => {}
    }
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/limit" {
        "429 Too Many Requests\r\nRetry-After: 33"
    } else if path == "/jump.mp4" {
        "302 Found\r\nLocation: https://kwik.si/data"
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
            .args(["--exact", "hosts_wave6_a::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W6A_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W6A_TEST") else {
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
            "flash-files.com"
                | "gigapeta.com"
                | "firefile.cc"
                | "kshared.com"
                | "sdilej.cz"
                | "xunniuyun.com"
                | "567yun.cn"
                | "kwik.cx"
        ) {
            assert_eq!(info.size, Some(4), "{raw}");
        }
        assert_eq!(
            info.resumable,
            !matches!(
                site,
                "flash-files.com"
                    | "gigapeta.com"
                    | "luscious.net"
                    | "gigabaza.ru"
                    | "xunniuyun.com"
            )
        );
        let resolved = File::resolve(&u, &cancel);
        if let Some(e) = error {
            assert_eq!(resolved.err(), Some(e), "{raw}");
            continue;
        }
        let file = resolved?;
        assert_eq!(file.name(), name);
        if site == "sdilej.cz" {
            assert_eq!(file.id(), "sdilej.cz://12");
        }
        if site == "tvigle.ru" {
            assert_eq!(file.size(), Some(4));
        }
        assert_eq!(file.max_chunks(usize::MAX), info.max_chunks);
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
    for (raw, err) in [
        ("https://nonktube.com/video/adaptive", Error::Unsupported),
        ("https://nonktube.com/video/foreign", Error::InvalidUrl),
        ("https://gigapeta.com/dl/register", Error::AccountRequired),
        ("https://567file.com/file-99.html", Error::NotFound),
        ("https://kwik.cx/f/locked", Error::AccountRequired),
        ("https://sdilej.cz/dead", Error::NotFound),
        ("https://pornhex.com/video/trending", Error::NotFound),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(raw)?, cancel).err(),
            Some(err),
            "{raw}"
        );
    }
    for (slug, err) in [
        ("bad", Error::Protocol),
        ("jump", Error::InvalidUrl),
        ("restricted", Error::CaptchaRequired),
        ("limit", wait(33)),
    ] {
        let file = File::resolve(
            &Url::parse(&format!("https://nonktube.com/video/{slug}"))?,
            cancel,
        )?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(err));
    }
    Ok(())
}

#[test]
fn restrictions() -> Test {
    for (site, body, error) in [
        (
            "gigapeta.com",
            "You will get ability to download next file after 1 hr. 2 min. 3 sec.",
            wait(3723),
        ),
        ("sdilej.cz", "momentálně probíhá jiné stahování", wait(720)),
        ("xunniuyun.com", "文件资源若被删除", Error::NotFound),
        ("nonktube.com", "error-404 not-found", Error::NotFound),
        (
            "issuu.com",
            "We can't find what you're looking for",
            Error::NotFound,
        ),
        (
            "gigabaza.ru",
            "Ошибка скачивания по рекапче",
            Error::CaptchaRequired,
        ),
    ] {
        assert_eq!(pages::errors(site, body), Err(error));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    for &(raw, _, _, _, _) in CASES {
        assert_eq!(
            File::check(&Url::parse(raw)?, &cancel),
            Err(Error::Cancelled)
        );
    }
    Ok(())
}
