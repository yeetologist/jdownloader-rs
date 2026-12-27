use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const DIRECT: &[(&str, &str, &str)] = &[
    (
        "https://porndig.com/videos/1/sample-clip.html",
        "porndig.com",
        "sample clip.mp4",
    ),
    ("http://veohdecrypted.com/watch/a2", "veoh.com", "Test.mp4"),
    (
        "https://de.boyfriendtv.com/videos/3/test/",
        "boyfriendtv.com",
        "Demo.mp4",
    ),
    (
        "https://ashemaletube.com/videos/3/test/",
        "ashemaletube.com",
        "Demo.mp4",
    ),
    (
        "https://pornoxo.com/videos/3/test/",
        "pornoxo.com",
        "Demo.mp4",
    ),
    (
        "https://worldsex.com/videos/test-3.html",
        "worldsex.com",
        "Demo.mp4",
    ),
    (
        "https://bigcamtube.com/videos/test/",
        "bigcamtube.com",
        "Demo.mp4",
    ),
    (
        "https://hu.lk/dl/abcdefgh1234",
        "hulkshare.com",
        "Sound.mp3",
    ),
    (
        "https://m.freedisc.pl/#!user,f-5,doc-bin",
        "freedisc.pl",
        "Doc.bin",
    ),
    (
        "https://e-hentai.org/s/123456789a/6-2",
        "e-hentai.org",
        "Cover.jpg",
    ),
    (
        "https://app.put.io/zipstream/7?oauth_token=SYNTHETIC",
        "put.io",
        "Archive.zip",
    ),
    ("http://vizdecrypted/8_9_10", "viz.com", "8_9.jpg"),
    ("https://file2btc.com/file.Test", "file2btc.com", "Book.pdf"),
];
const GATED: &[(&str, &str)] = &[
    ("http://u.115.com/file/test", "Doc.bin"),
    (
        "https://digitalcomicmuseum.com/view.php?did=11",
        "Comic.cbz",
    ),
    ("http://ishare.iask.sina.com.cn/f/12.html", "Notes.pdf"),
    ("https://icerbox.com/ABCD1234", "Data.zip"),
];
#[test]
fn identities() -> Test {
    for &(raw, site, _) in DIRECT {
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(&canonical(raw)?)?, canonical(raw)?);
        assert_eq!(link_id(raw)?, link_id(&canonical(raw)?)?);
    }
    for (raw, id) in [
        (DIRECT[0].0, "porndig.com://1"),
        (DIRECT[1].0, "http://veoh.com/watch/a2"),
        (DIRECT[2].0, DIRECT[2].0),
        (DIRECT[7].0, "http://www.hulkshare.com/abcdefgh1234"),
        (DIRECT[8].0, "freedisc.pl://5"),
        (DIRECT[9].0, "e-hentai.org://6_2"),
        (DIRECT[10].0, "put_io://zipstream/7"),
        (DIRECT[11].0, DIRECT[11].0),
        (DIRECT[12].0, "file2btc.com://Test"),
        (GATED[0].0, GATED[0].0),
        (GATED[1].0, "digitalcomicmuseum.com://11"),
        (GATED[2].0, GATED[2].0),
        (GATED[3].0, "icerbox.com://ABCD1234"),
        (
            "https://exhentai.org/mpv/6/123456789a/#page2",
            "e-hentai.org://6_2",
        ),
        (
            "https://put.io/v2/files/1/mp4/download/title?oauth_token=FAKE",
            "put_io://file/1",
        ),
        (
            "shahid.mbc.netrtmpe://mbc2.csl.delvenetworks.com/foo",
            "rtmpe://mbc2.csl.delvenetworks.com/foo",
        ),
        ("https://freedisc.pl/embed/audio/5", "freedisc.pl://5"),
        ("https://flimmit.com/2", "https://flimmit.com/2"),
    ] {
        assert_eq!(link_id(raw)?, id);
    }
    for host in [
        "uloz.to",
        "ulozto.cz",
        "ulozto.sk",
        "ulozto.net",
        "zachowajto.pl",
    ] {
        let raw = format!("http://www.{host}/soubory/!A1/book-pdf");
        assert_eq!(canonical(&raw)?, "https://uloz.to/soubory/!A1/book-pdf");
        assert_eq!(link_id(&raw)?, "uloz.to://!A1");
    }
    for bad in [
        "https://user@icerbox.com/ABCDEFGH",
        "https://porndig.com.evil/videos/1/a.html",
        "https://put.io/files/3/download",
        "https://u.115.com/file/id",
        "https://vizdecrypted/1_2_3",
        "https://file2btc.com:9999/file.Test",
        "https://freedisc.pl/embed/movie/1",
        "https://icerbox.com/ABCD12345",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn page(path: &str) -> Option<&'static str> {
    Some(match path {
        "/videos/1/sample-clip.html" => r#"<iframe src="https://porndig.com/player/1">"#,
        "/videos/2/official.html" => {
            r#"<a href="https://porndig.com/download/right"><span class="link_name">720p</span><span class="file_size">6 B</span></a><a href="https://porndig.com/download/wrong"><span class="link_name">1080p</span><span class="file_size">3 B</span></a>"#
        }
        "/player/1" => {
            r#"{"sources":[{"src":"/media","res":1080,"label":"1080p"},{"src":"/wrong","res":360,"label":"360p"}]}"#
        }
        "/watch/getVideo/a2" => r#"{"title":"Test","src":{"Regular":"/wrong","HQ":"/media"}}"#,
        "/videos/3/test/" | "/videos/test-3.html" | "/videos/test/" => {
            r#"<meta property="og:title" content="Demo"><script>var sources=[{src:'/media',label:'720p'}]</script>"#
        }
        "/abcdefgh1234" => r#"fileName = "Sound.mp3"<small>(6 bytes)</small>"#,
        "/file/file_data/get/user,f-5,doc-bin/5" => {
            r#"{"response":{"data":{"file_exists":true,"file_data":{"fileName":"Doc","fileExtension":"bin","fileSize":"6"}}}}"#
        }
        "/embed/video/99" => {
            r#"<a href="https://freedisc.pl/u,f-99,file-mp4"><video data-video-url="/media">"#
        }
        "/u,f-99,file-mp4" => r#"<h1 itemprop="name">Clip.mp4</h1>/embed/video/99"#,
        "/download/payment_info" => {
            r#"{"response":{"download_data":{"download_url":"/media/","item_id":"5","time":"123"}}}"#
        }
        "/s/123456789a/6-2" => {
            r#"<div>Cover.jpg :: 100 x 100 :: 6 B</div><div class="sn"></div><div id="i3"><img src="/media">"#
        }
        "/" => "welcome",
        "/manga/get_manga_url?manga_id=8&page=10&device_id=3&loadermax=1" => {
            r#"{"data":"https://www.viz.com/media/9.jpg?sig=abc"}"#
        }
        "/file.Test" => {
            r#"<font size='3' color='grey'>Book.pdf</font><br>Size: <b>6 bytes</b>use <a href="https://file2btc.com/media?secure=">"#
        }
        "/commands/download.php" => "temporary",
        "/file/test" => "file_name: 'Doc.bin', file_size: '6 B'",
        "/index.php?dlid=11" => {
            "<a href='index.php?dlid=11'>Comic.cbz</a>Filesize:</td> <td colspan='2'>6 B</td>"
        }
        "/f/12.html" => {
            r#"<title>Notes.pdf - 免费高速下载 - 共享资料</title><td class="f10">0分<br>6 B</span>"#
        }
        "/api/v1/files?ids=ABCD1234" => {
            r#"{"status_code":200,"data":[{"id":"ABCD1234","status":"active","name":"Data.zip","size":6,"free_available":false}]}"#
        }
        "/api/v1/files?ids=ABCD1235" => r#"{"status_code":422}"#,
        "/videos/4/test/" => "<source src='/test.m3u8'>",
        "/videos/5/test/" => "<source src='https://evil.invalid/media'>",
        "/videos/6/test/" => "Sorry, we couldn't find",
        "/videos/7/test/" => "To watch this video please",
        "/file.Limit" => "You have to wait <b>2</b> minutes",
        "/file.Bot" => "g-recaptcha",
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
    if path == "/videos/test-3.html" {
        assert!(headers.contains("age_verification=1"));
        assert!(headers.contains("wspop=1"));
    }
    if path == "/commands/download.php" {
        assert_eq!(post, b"hash=Test");
    }
    if path == "/download/payment_info" {
        assert!(headers.contains("content-type: application/json"));
        assert!(matches!(
            serde_json::from_slice::<Value>(&post)?["file_id"].as_u64(),
            Some(5 | 99)
        ));
    }
    let mut extra = "";
    let (status, mime, body) = match mode {
        "restricted" => ("403 Forbidden", "text/html", "blocked"),
        "offline" => ("404 Not Found", "text/html", "missing"),
        _ if path.starts_with("/api.php?q=") => {
            extra = "Location: /media\r\n";
            ("302 Found", "text/html", "")
        }
        _ if path == "/download/payment_info" && post.windows(2).any(|v| v == b"99") => (
            "200 OK",
            "application/json",
            r#"{"response":{"html":"Wykorzystałeś limit"}}"#,
        ),
        _ if let Some(s) = page(path) => ("200 OK", "text/html", s),
        _ if matches!(
            path,
            "/media"
                | "/download/right"
                | "/media/5/123"
                | "/media/9.jpg?sig=abc"
                | "/media?secure=temporary"
                | "/zipstream/7?oauth_token=SYNTHETIC"
        ) =>
        {
            if headers.contains("range: bytes=2-") {
                extra = "Content-Range: bytes 2-5/6\r\n";
                ("206 Partial Content", "application/octet-stream", "cdef")
            } else {
                extra = "Content-Disposition: attachment; filename=\"Archive.zip\"\r\n";
                ("200 OK", "application/octet-stream", "abcdef")
            }
        }
        _ => ("404 Not Found", "text/html", "unexpected"),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\n{extra}Content-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
            .args(["--exact", "hosts_wave8_f::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W8F_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W8F_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name) in DIRECT {
        let url = Url::parse(raw)?;
        let meta = info(&url, &cancel);
        if mode != "online" {
            let expected = if mode == "restricted" && site == "put.io" {
                wait(3600)
            } else if mode == "restricted" || site == "freedisc.pl" {
                Error::Restricted
            } else {
                Error::NotFound
            };
            assert_eq!(meta.err(), Some(expected), "{site}");
            continue;
        }
        let meta = meta.map_err(|e| format!("{site} info {e}"))?;
        assert_eq!(meta.name, name, "{site}");
        assert!(!meta.canonical.contains("oauth_token"));
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=2-"));
        let mut response =
            open_range(&url, &cancel, &h).map_err(|e| format!("{site} range {e}"))?;
        let mut body = String::new();
        response.body_mut().read_to_string(&mut body)?;
        let resume = !matches!(site, "hulkshare.com" | "viz.com");
        assert_eq!(meta.resumable, resume);
        assert_eq!(body, if resume { "cdef" } else { "abcdef" }, "{site}");
        let mut response = download(&url, &cancel)?;
        body.clear();
        response.body_mut().read_to_string(&mut body)?;
        assert_eq!(body, "abcdef");
    }
    if mode == "online" {
        restrictions(&cancel)?;
        let clip = open(&Url::parse("https://freedisc.pl/embed/video/99")?, &cancel)?;
        assert_eq!(clip.size(), None);
        assert_eq!(clip.max_chunks(5), 5);
        assert_eq!(clip.media.path(), "/media");
        let official = open(
            &Url::parse("https://porndig.com/videos/2/official.html")?,
            &cancel,
        )?;
        assert_eq!(official.size(), Some(6));
        assert_eq!(official.media.path(), "/download/right");
    }
    Ok(())
}
fn restrictions(cancel: &CancelToken) -> Test {
    for &(raw, name) in GATED {
        let u = Url::parse(raw)?;
        let meta = info(&u, cancel)?;
        assert_eq!(meta.name, name);
        assert_eq!(meta.size, Some(6));
        assert_eq!(download(&u, cancel).err(), Some(Error::AccountRequired));
    }
    for (raw, error) in [
        ("https://ulozto.sk/file/aaa", Error::AccountRequired),
        ("https://flimmit.com/1", Error::AccountRequired),
        (
            "https://put.io/files/2/download?oauth_token=FAKE",
            Error::AccountRequired,
        ),
        (
            "https://hulksharedecrypted.com/playlistsong/3",
            Error::NotFound,
        ),
        (
            "https://exhentai.org/s/123456789a/6-2",
            Error::AccountRequired,
        ),
        ("ehentaiarchive://11/hash", Error::AccountRequired),
        (
            "https://e-hentai.org/mpv/1/123456789a/#page2",
            Error::Unsupported,
        ),
        (
            "shahid.mbc.netrtmpe://mbc2.csl.delvenetworks.com/foo",
            Error::Unsupported,
        ),
        ("https://icerbox.com/ABCD1235", Error::CaptchaRequired),
        ("https://pornoxo.com/videos/4/test/", Error::Unsupported),
        ("https://pornoxo.com/videos/5/test/", Error::InvalidUrl),
        ("https://pornoxo.com/videos/6/test/", Error::NotFound),
        ("https://pornoxo.com/videos/7/test/", Error::AccountRequired),
        ("https://file2btc.com/file.Limit", wait(120)),
        ("https://file2btc.com/file.Bot", Error::CaptchaRequired),
    ] {
        assert_eq!(
            download(&Url::parse(raw)?, cancel).err(),
            Some(error),
            "{raw}"
        );
    }
    Ok(())
}
