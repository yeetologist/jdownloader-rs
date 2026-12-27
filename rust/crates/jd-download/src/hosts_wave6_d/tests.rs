use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://www.parteeey.de/galerie/datei?p=1",
        "parteeey.de",
        "parteeey.de://1",
        "",
    ),
    (
        "https://www.researchgate.net/publication/2_A_long_scientific_publication",
        "researchgate.net",
        "https://www.researchgate.net/publication/2_A_long_scientific_publication",
        "item.pdf",
    ),
    (
        "https://cloud.degoo.com/share/F_o?ID=3",
        "degoo.com",
        "degoo.com://F_o_3",
        "item.txt",
    ),
    (
        "https://simfil.es/4/",
        "simfileshare.net",
        "simfileshare.net://4",
        "item.zip",
    ),
    (
        "https://www.bitporno.to/?v=Ab5",
        "bitporno.to",
        "bitporno.to://Ab5",
        "item.mp4",
    ),
    (
        "https://rsfile.cc/0123456789/item.zip.html",
        "rosefile.net",
        "rosefile.net://0123456789",
        "item.zip",
    ),
    (
        "https://datpiff.com/pop-mixtape-download.php?id=mb7",
        "datpiff.com",
        "https://datpiff.com/pop-mixtape-download.php?id=mb7",
        "item.zip",
    ),
    (
        "https://biguz.net/watch.php?id=8",
        "biguz.net",
        "biguz.net://8",
        "item.mp4",
    ),
    (
        "https://aporntv.com/embed/9",
        "aporntv.com",
        "aporntv.com://9",
        "item.mp4",
    ),
    (
        "https://akwam.cc/download/a10/item",
        "ak.sv",
        "ak.sv://a10",
        "item.bin",
    ),
    (
        "https://viewer.zmags.com/publication/id11",
        "zmags.com",
        "zmags.com://id11",
        "item.pdf",
    ),
    (
        "https://uptoearn.xyz/Ab12/file",
        "uptoearn.xyz",
        "uptoearn.xyz://Ab12",
        "item.bin",
    ),
    (
        "https://uploadfile.pl/pokaz/13-item.html",
        "uploadfile.pl",
        "uploadfile.pl://13",
        "item.zip",
    ),
    (
        "https://web.de/magazine/item",
        "web.de",
        "https://web.de/magazine/item",
        "item.mp4",
    ),
    (
        "https://video.haberturk.com/haber/video/item/15",
        "video.haberturk.com",
        "video.haberturk.com://15",
        "item.mp4",
    ),
    (
        "https://barrons.com/video/item/ABCDEF12-ABCD-1234-ABCD-1234567890AB.html",
        "wsj.com",
        "ABCDEF12-ABCD-1234-ABCD-1234567890AB",
        "2020-01-02_barrons_item.mp4",
    ),
];

#[test]
fn identities() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        35
    );
    for &(raw, site, key, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(&raw.replace("https:", "http:"))?, raw);
        assert_eq!(link_id(raw)?, key);
    }
    for (input, index) in [
        ("http://parteeey.de/a#mulFile-1", 0),
        ("https://bitporno.sx/embed/Ab5", 4),
        ("https://rsfile.cc/d/0123456789/item.zip.html", 5),
        ("https://wyslij-plik.pl/pokaz/13-item.html", 12),
    ] {
        assert_eq!(canonical(input)?, CASES[index].0);
    }
    for (raw, index) in [
        ("https://www.haberturk.com/video/haber/izle/name/15", 14),
        ("https://aporntv.com/video/a-video-9.html", 8),
        (
            "https://allthingsd.com/video/?video_id=ABCDEF12-ABCD-1234-ABCD-1234567890AB",
            15,
        ),
        ("https://simfileshare.net/download/4", 3),
        ("https://biguz.net/video/?id=8&name=a-b", 7),
        ("https://akwam.bond/download/a10/item", 9),
        ("https://wrzucplik.pl/pokaz/13-item.html", 12),
        ("https://bitporno.com/v/Ab5", 4),
    ] {
        assert_eq!(link_id(raw)?, CASES[index].2);
        assert_eq!(site_host(raw), Some(CASES[index].1));
    }
    for raw in [
        "https://degoo.com/share/a?ID=2",
        "https://cloud.degoo.com/share/a",
        "https://zmags.com/publication/abc",
        "https://simfil.es/folder/4",
        "https://wsj.com/video/item/not-a-guid.html",
        "https://biguz.net/watch.php?id=2&name=test",
        "https://test@web.de/magazine/item",
        "https://web.de:123/magazine/item",
        "https://web.de.example/magazine/item",
        "https://aporntv.com/video/-4.html",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/publication/2_A_long_scientific_publication" => { r#"createInitialWidget({"fileName":"item","fileSize":"4 B","downloadLink":"/data.pdf"} )"# }
        "/overlay" => { r#"{"Name":"item.txt","Size":4,"Data":"ZGF0YQ=="}"# }
        "/4/"|"/data.pdf"|"/data.mp4"|"/data"|"/services/DownloadPDF"|"/pobierz/13-item.html" => { "data" }
        "/?v=Ab5" => { "<title>item</title>" }
        "/embed/Ab5" => { r#"sources: [{"file":"/low","label":"480p"},{"file":"/data.mp4","label":"1080p"}]"# }
        "/0123456789/item.zip.html" => { r#"<title>item.zip - RoseFile</title><span class="h4">4 B</span>add_ref(6);"# }
        s if s.starts_with("/ajax.php?action=load_time&ctime=") => { r#"{"waittime_s":0}"# }
        "/pop-mixtape-download.php?id=mb7" => { r#"<span>Download Mixtape<em>item</em></span><form method="post" action="/album"><input name="id" value="mb7"></form>"# }
        "/watch.php?id=8" => { r#"<title>item - biguz.net</title><source src="/data.mp4" type="video/mp4">"# }
        "/video/-9.html" => { r#"<span class="sprite sprite-icon_video_title"></span>item</h1><source src="/data.mp4" type="video/mp4">"# }
        "/download/a10/item" => { r#"<div class="sub_title sub_download_title"><h1>item.bin</h1></div><div class="btn-loader"><a href="/data">"# }
        "/publication/id11" => { r#"<meta property="og:title" content="item"/>"# }
        "/Ab12/file" => { r#"<span class="text-break h3">item.bin</span><span>Size:</span>4 B</p><form action="/continue" method="post"><input name="method" value="go"></form>"# }
        "/continue" => { r#"<form id="down_2Form"></form>"# }
        "/pokaz/13-item.html" => { "<h2>item.zip</h2><td>File size:</td><td>4 B</td>" }
        "/magazine/item" => { r#"<title>item | WEB.DE</title>ui.tifConfig.coremid = "14"; {"contentUrl":"/data.mp4"}"# }
        "/haber/video/item/15" => { r#"<h2 class="baslik">item</h2><meta property="og:video:url" content="/data.mp4">"# }
        s if s.starts_with("/api-video/find_all_videos.asp?type=guid&count=1&query=ABCDEF12-ABCD-1234-ABCD-1234567890AB&fields=") => { r#"{"items":[{"name":"item","formattedCreationDate":"01/02/2020 12:00:00 PM","video320kMP4Url":"/low","video664kMP4Url":"/data.mp4"}]}"# }
        "/magazine/safe" => { r#"<title>a/b:c | WEB.DE</title>{"contentUrl":"/data.mp4"}"# }
        "/download/7/" => { "<h3>test.bin (4 B)</h3>" }
        "/download/a/json" => { r#"<div class="sub_title sub_download_title"><h1>test.bin</h1></div>"# }
        "/watch.php?id=10" => { "This video was suspended" }
        "/magazine/hls" => { r#"{"contentUrl":"/stream.m3u8"}"# }
        "/magazine/bad" => { r#"{"contentUrl":"/bad.mp4"}"# }
        "/magazine/jump" => { r#"{"contentUrl":"/jump.mp4"}"# }
        "/bad.mp4" => { "<html>oops" }
        "/abcdefghij" => { "This file is available for Premium Users only" }
        "/pop-download-track.php?id=1" => { "<span>Download Track<em>track</em></span>" }
        "/download/a/evil" => { r#"<div class="btn-loader"><a href="https://wsj.com/data">"# }
        "/download/6/" => { "couldn't find that file" }
        _ => { "" }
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
    let mut session = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        session |= h.trim().eq_ignore_ascii_case("cookie: session=test");
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    let mut request = vec![0; length];
    reader.read_exact(&mut request)?;
    match path {
        "/overlay" => assert_eq!(
            serde_json::from_slice::<Value>(&request)?,
            serde_json::json!({"HashValue":"F_o","FileID":"3"})
        ),
        "/services/DownloadPDF" => assert_eq!(request, b"publicationID=id11&selectedPages=all"),
        "/album" => assert_eq!(request, b"id=mb7"),
        "/continue" => assert_eq!(request, b"method=go"),
        _ => (),
    }
    let body = match path {
        "/download/a/json" if line.starts_with("POST ") => r#"{"direct_link":"/data"}"#,
        "/download/7/" if session => "data",
        _ => fixture(path),
    };
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/download/7/" {
        "200 OK\r\nSet-Cookie: session=test; Path=/"
    } else if path == "/4/" {
        "200 OK\r\nContent-Disposition: attachment; filename=\"item.zip\""
    } else if path == "/album" {
        "302 Found\r\nLocation: /data"
    } else if path == "/jump.mp4" {
        "302 Found\r\nLocation: https://wsj.com/data"
    } else if path == "/download/5/" {
        "503 Busy"
    } else if path == "/magazine/wait" {
        "429 Busy\r\nRetry-After: 42"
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
            .args(["--exact", "hosts_wave6_d::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W6D_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W6D_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name) in CASES {
        let u = Url::parse(raw)?;
        let result = check(&u, &cancel);
        if site == "parteeey.de" {
            assert_eq!(result, Err(Error::AccountRequired));
            assert_eq!(
                File::resolve(&u, &cancel).err(),
                Some(Error::AccountRequired)
            );
            continue;
        }
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{raw}");
            continue;
        }
        assert!(result.is_ok(), "{raw}: {result:?}");
        let info = result?;
        assert_eq!(info.name, name, "{raw}");
        assert_eq!(info.site, site);
        if site == "web.de" {
            assert_eq!(info.id, "webde://video:14");
        }
        if !matches!(
            site,
            "datpiff.com" | "ak.sv" | "zmags.com" | "video.haberturk.com"
        ) {
            assert_eq!(info.size, Some(4), "{raw}");
        }
        assert_eq!(
            info.resumable,
            !matches!(site, "researchgate.net" | "degoo.com" | "zmags.com")
        );
        let resolved = File::resolve(&u, &cancel);
        if site == "rosefile.net" || site == "uptoearn.xyz" {
            assert_eq!(
                resolved.err(),
                Some(if site == "rosefile.net" {
                    Error::CaptchaRequired
                } else {
                    Error::Unsupported
                })
            );
            continue;
        }
        assert!(resolved.is_ok(), "{raw}: {:?}", resolved.as_ref().err());
        let file = resolved?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), info.id);
        let mut data = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{raw}");
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        data.clear();
        file.get(&Client::new()?, &h)?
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
    for (raw, e) in [
        ("https://biguz.net/watch.php?id=10", Error::NotFound),
        ("https://web.de/magazine/hls", Error::Unsupported),
        ("https://web.de/magazine/wait", wait(42)),
        ("https://rosefile.net/abcdefghij", Error::AccountRequired),
        (
            "https://datpiff.com/pop-download-track.php?id=1",
            Error::CaptchaRequired,
        ),
        ("https://ak.sv/download/a/evil", Error::InvalidUrl),
        ("https://simfileshare.net/download/5/", wait(1800)),
        ("https://simfileshare.net/download/6/", Error::NotFound),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(raw)?, cancel).err(),
            Some(e),
            "{raw}"
        );
    }
    for (path, e) in [("jump", Error::InvalidUrl), ("bad", Error::Protocol)] {
        let f = File::resolve(
            &Url::parse(&format!("https://web.de/magazine/{path}"))?,
            cancel,
        )?;
        assert_eq!(f.download(net, &HeaderMap::new()).err(), Some(e));
    }
    for (raw, name) in [
        ("https://web.de/magazine/safe", "a_b_c.mp4"),
        ("https://simfileshare.net/download/7/", "test.bin"),
        ("https://ak.sv/download/a/json", "test.bin"),
    ] {
        let file = File::resolve(&Url::parse(raw)?, cancel)?;
        assert_eq!(file.name(), name);
        let mut bytes = Vec::new();
        file.fetch(net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data");
    }
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
