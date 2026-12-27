use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Case = (&'static str, &'static str, &'static str, &'static str);
const CASES: &[Case] = &[
    (
        "https://freetp.org/getfile-11",
        "freetp.org",
        "11",
        "Demo.zip",
    ),
    (
        "https://bestcam.tv/embed/12",
        "bestcam.tv",
        "bestcam.tv://12",
        "Show.mp4",
    ),
    (
        "https://nubilefilms.com/tube/watch/13",
        "nubilefilms.com",
        "nubilefilms://13",
        "Trailer.flv",
    ),
    (
        "http://vdisk.weibo.com/s/A14",
        "vdisk.weibo.com",
        "vdisk.weibo.com://A14",
        "Data.bin",
    ),
    (
        "https://free18.net/video-foo-watch-15.html",
        "free18.net",
        "",
        "Free.mp4",
    ),
    (
        "https://picstate.com/view/full/P_16",
        "picstate.com",
        "",
        "P_16.webp",
    ),
    (
        "https://unkn0wn.cloud/abc17",
        "unkn0wn.cloud",
        "unkn0wn.cloud://abc17",
        "Report.pdf",
    ),
    (
        "https://manhub.com/watch/18/",
        "manhub.com",
        "manhub.com://18",
        "Clip.mp4",
    ),
    (
        "http://vidble.com/explore/V19",
        "vidble.com",
        "V19",
        "V19.jpg",
    ),
    (
        "https://cloudup.com/i1234567890",
        "cloudup.com",
        "cloudup.com://i1234567890",
        "Cloud.zip",
    ),
    (
        "https://pornez.net/videoA21/demo-test/",
        "pornez.net",
        "pornez.net://A21",
        "demo test.mp4",
    ),
    (
        "https://boobinspector.com/videos/embed/22",
        "boobinspector.com",
        "boobinspector.com://22",
        "B & C.mp4",
    ),
    (
        "https://transfiles.ru/Arch23",
        "transfiles.ru",
        "transfiles.ru://Arch23",
        "Arch23.zip",
    ),
    (
        "https://dctp.tv/filme/film-24/",
        "dctp.tv",
        "",
        "2020_dctpTV_Film.mp4",
    ),
    (
        "https://xueqiupan.com/file-25.html",
        "xueqiupan.com",
        "xueqiupan.com://25",
        "Doc.pdf",
    ),
    (
        "https://collectionofbestporn.com/video/last.html",
        "collectionofbestporn.com",
        "collectionofbestporn.com://last",
        "Last.mp4",
    ),
];
#[test]
fn identities() -> Test {
    assert_eq!(CASES.len(), ALL_DOMAINS.len());
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw));
        assert_eq!(site_host(raw), Some(site));
        assert!(ALL_DOMAINS.contains(&site));
        assert_eq!(link_id(raw)?, if id.is_empty() { raw } else { id });
        let expected = match site {
            "bestcam.tv" => "https://bestcam.tv/12",
            "vidble.com" => "https://www.vidble.com/show/V19",
            _ => raw,
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
        assert!(!is_file(&raw.replace(site, &format!("{site}.invalid"))));
        assert!(!is_file(&format!("{raw}?other")));
    }
    for raw in [
        "https://vdisk.weibo.com/s/abc",
        "http://cloudup.com/i1234567890",
        "https://cloudup.com/i123",
        "https://manhub.com/watch/1",
        "https://user@bestcam.tv/1",
        "https://bestcam.tv:8080/1",
        "https://unkn0wn.cloud/A",
        "https://picstate.com/view/full/../a",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn page(path: &str) -> Option<&'static str> {
    Some(match path {
        "/getfile-11" => "Имя:</b></font>Demo.zip<br>Размер:</b></font>6 B<",
        "/12" => r#"<li class="breadcrumb-item active" aria-current="page">Show</li>"#,
        "/tube/watch/13" => {
            r#"<meta property="og:title" content="Trailer"><video id="tubeThumbVideo_13"><source src="//cdn.nubilefilms.com/data.flv" type="video/flv"></video>"#
        }
        "/s/A14" => {
            r#"fileDown.init({"name":"Data.bin","size":"6","download_list":["http://vdisk.weibo.com/data"]});"#
        }
        "/video-foo-watch-15.html" => {
            r#"<h1 class="wat_title">Free</h1>p}('"0://1.2/3.4"',5,5,'https|free18|net|data|mp4'.split('|')"#
        }
        "/view/full/P_16" => r#"image_container "https://picstate.com/files/ab/data.webp""#,
        "/abc17" => {
            r#"<meta property="twitter:title" content="Report.pdf (6.0 B)"><form action="/file" method="post"><input type=hidden name=token value="a b"></form>"#
        }
        "/watch/18/" => r#"<h2 class="h2-head">Clip</h2>'file':'https://manhub.com/data.mp4'"#,
        "/show/V19" => r#"<meta property="og:image" content="https://vidble.com/data.jpg">"#,
        "/i1234567890" => "JSON.parse(decodeURIComponent('a')) mydb_socket_id='b';csrfToken='c';",
        "/files/i1234567890?mydb=1" => {
            r#"{"type":"file","filename":"Cloud.zip","size":6,"removed":false}"#
        }
        "/videoA21/demo-test/" => r#"<iframe src="/player/?v=21">"#,
        "/videos/embed/22" => {
            r#"<title>B &amp; C</title>{"360p":"https://boobinspector.com/data.mp4"}"#
        }
        "/Arch23" => {
            "The total size: <span>6 B</span>var DIP = 'https://transfiles.ru';var UP_URL = '123';"
        }
        "/filme/film-24/" => {
            r#"<script type="application/json">{"props":{"pageProps":{"media":{"title":"Film","web_airdate":"2020","uuid":"demo"}}}}</script>"#
        }
        "/file-25.html" => r#"<div class="span8"><h1>Doc.pdf</h1>文件大小：6<"#,
        "/ajax.php" => r#"true|<a href="/dl.php?id=25">"#,
        "/video/last.html" => {
            r#"<div class="header icon1"><h1>Last</h1><source src="https://collectionofbestporn.com/wrong" res="240"><source src="https://collectionofbestporn.com/data.mp4" res="1080">"#
        }
        "/tube/watch/77" => "no trailer",
        "/getfile-88" => "short",
        "/watch/99/" => ">This video has been removed</",
        "/file-99.html" => "文件不存在或已删除",
        "/show/Bad" => "It appears that was deleted",
        "/checkcaptcha" => "g-recaptcha",
        "/checkwait" => "retry after 12 seconds",
        "/view/full/nocontainer" => "missing image",
        "/videos/44" => "broken",
        "/video/bad.html" => {
            r#"<div class="header icon1"><h1>Bad</h1><source src="https://invalid.example/data" res="720">"#
        }
        _ => return None,
    })
}
fn serve(mut socket: TcpStream, mode: &str) -> io::Result<()> {
    let mut reader = BufReader::new(socket.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| io::Error::other("shutdown"))?;
    let mut headers = String::new();
    let mut len = 0;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        let h = h.to_ascii_lowercase();
        if let Some(v) = h.strip_prefix("content-length:") {
            len = v.trim().parse().map_err(io::Error::other)?;
        }
        headers.push_str(&h);
    }
    let mut post = vec![0; len];
    reader.read_exact(&mut post)?;
    if path == "/ajax.php" {
        assert!(line.starts_with("POST "));
        assert!(headers.contains("x-requested-with: xmlhttprequest"));
        assert_eq!(post, b"action=load_down_addr1&file_id=25");
    }
    if path == "/file" {
        assert!(line.starts_with("POST "));
        assert_eq!(post, b"token=a+b");
    }
    let (status, mime, body) = match mode {
        "restricted" => ("403 Forbidden", "text/html", "restricted".to_owned()),
        "offline" => ("404 Not Found", "text/html", "missing".to_owned()),
        _ if let Some(html) = page(path) => (
            "200 OK",
            "text/html",
            if path == "/getfile-11" {
                format!("{html:220}")
            } else {
                html.to_owned()
            },
        ),
        _ if matches!(
            path,
            "/engine/download.php?id=11&area="
                | "/data"
                | "/data.mp4"
                | "/data.flv"
                | "/data.jpg"
                | "/files/ab/data.webp"
                | "/file"
                | "/files/i1234567890/download"
                | "/getFiles/123"
                | "/dl.php?id=25"
        ) =>
        {
            if headers.contains("range: bytes=2-") {
                assert!(headers.contains("if-range: \"etag\""));
                (
                    "206 Partial Content\r\nContent-Range: bytes 2-5/6",
                    "application/octet-stream",
                    "cdef".to_owned(),
                )
            } else {
                assert!(!headers.contains("if-range:"));
                ("200 OK", "application/octet-stream", "abcdef".to_owned())
            }
        }
        _ => ("404 Not Found", "text/html", format!("unknown {path}")),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
#[test]
fn loopback() -> Test {
    let tmp = tempfile::tempdir()?;
    for mode in ["online", "offline", "restricted"] {
        let server = TcpListener::bind(("127.0.0.1", 0))?;
        let addr = server.local_addr()?;
        let worker = std::thread::spawn(move || {
            for socket in server.incoming().flatten() {
                if serve(socket, mode).is_err() {
                    break;
                }
            }
        });
        let output = Command::new(std::env::current_exe()?)
            .args(["--exact", "hosts_wave8_b::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W8B_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W8B_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, _, name) in CASES {
        let u = Url::parse(raw)?;
        let result = info(&u, &cancel);
        if mode != "online" {
            assert_eq!(
                result.err(),
                Some(if mode == "offline" {
                    Error::NotFound
                } else {
                    Error::Restricted
                }),
                "{site}"
            );
            continue;
        }
        assert!(result.is_ok(), "{site} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{site}");
        assert_eq!(meta.site, site);
        assert_eq!(meta.id, link_id(raw)?);
        assert_eq!(meta.canonical, canonical(raw)?);
        if matches!(site, "bestcam.tv" | "pornez.net" | "dctp.tv") {
            assert_eq!(open(&u, &cancel).err(), Some(Error::Unsupported));
            continue;
        }
        assert_eq!(
            meta.size,
            if site == "free18.net" { None } else { Some(6) },
            "{site}"
        );
        let file = open(&u, &cancel)?;
        assert_eq!(file.info(), &meta);
        let resume = !matches!(
            site,
            "picstate.com" | "vidble.com" | "unkn0wn.cloud" | "transfiles.ru"
        );
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(99),
            if !resume || site == "freetp.org" {
                1
            } else if site == "xueqiupan.com" {
                2
            } else {
                MAX_CHUNKS
            }
        );
        let mut full = download(&u, &cancel)?;
        let mut bytes = Vec::new();
        full.body_mut().read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"abcdef", "{site}");
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=2-"));
        h.insert(header::IF_RANGE, HeaderValue::from_static("\"etag\""));
        let mut part = open_range(&u, &cancel, &h)?;
        assert_eq!(part.status().as_u16(), if resume { 206 } else { 200 });
        bytes.clear();
        part.body_mut().read_to_end(&mut bytes)?;
        assert_eq!(
            bytes,
            if resume { &b"cdef"[..] } else { &b"abcdef"[..] },
            "{site}"
        );
    }
    if mode == "online" {
        restrictions(&cancel)?;
    }
    Ok(())
}
fn restrictions(cancel: &CancelToken) -> Test {
    for (url, error) in [
        (
            "https://nubilefilms.com/tube/watch/77",
            Error::AccountRequired,
        ),
        ("https://freetp.org/getfile-88", Error::NotFound),
        ("https://manhub.com/watch/99/", Error::NotFound),
        ("https://xueqiupan.com/file-99.html", Error::NotFound),
        ("https://vidble.com/show/Bad", Error::NotFound),
        ("https://unkn0wn.cloud/checkcaptcha", Error::CaptchaRequired),
        ("https://unkn0wn.cloud/checkwait", wait(12)),
        (
            "https://picstate.com/view/full/nocontainer",
            Error::NotFound,
        ),
        (
            "https://boobinspector.com/videos/44",
            Error::RateLimited(None),
        ),
        (
            "https://collectionofbestporn.com/video/bad.html",
            Error::InvalidUrl,
        ),
    ] {
        assert_eq!(open(&Url::parse(url)?, cancel).err(), Some(error), "{url}");
    }
    Ok(())
}
