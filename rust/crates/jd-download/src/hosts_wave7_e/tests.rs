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
    Option<u64>,
    usize,
);
const CASES: &[Case] = &[
    (
        "http://1x.com/photo/1",
        "1x.com",
        "1x.com/1",
        "A & B.png",
        None,
        1,
    ),
    (
        "https://orgasm.com/movies?id=%2Fvideo%2F2%2F",
        "orgasm.com",
        "",
        "Movie.flv",
        None,
        1,
    ),
    (
        "https://3adisk.com/down_3.shtml",
        "3adisk.com",
        "",
        "three.zip",
        Some(4),
        1,
    ),
    (
        "http://yousenditdecrypted.com/download/abc",
        "hightail.com",
        "",
        "four.zip",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "http://sendfile.su/5",
        "sendfile.su",
        "",
        "five.bin",
        Some(4),
        3,
    ),
    (
        "http://turkcealtyazi.org/sub/6/six.html",
        "turkcealtyazi.org",
        "",
        "Subtitle.rar",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://4players.de/4players.php/download_info/Downloads/Download/7/slug.html",
        "4players.de",
        "4players.de://7",
        "seven.zip",
        Some(1500),
        1,
    ),
    (
        "https://de.mathworks.com/videos/a-8.html",
        "mathworks.com",
        "",
        "2024-01-02_mathworks_Test_800x600_H264.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://stern.de/action/9/videoembed?video=123",
        "stern.de",
        "",
        "2024-01-02_stern_Test_800x600_H264.mp4",
        Some(4),
        MAX_CHUNKS,
    ),
    (
        "https://filebig.net/files/aB",
        "filebig.net",
        "filebig.net://aB",
        "ten.zip",
        Some(4),
        1,
    ),
    (
        "https://uafile.com/11",
        "uafile.com",
        "uafile.com://11",
        "eleven.zip",
        Some(4),
        1,
    ),
    (
        "https://v.hornoxedecrypted.com/path/movie.mp4",
        "hornoxe.com",
        "",
        "movie.mp4",
        Some(4),
        1,
    ),
    (
        "https://www.bild.de/video/title-12345.bild.html",
        "film.bild.de",
        "",
        "Title - News.mp4",
        None,
        MAX_CHUNKS,
    ),
    (
        "https://files.inbox.lv/shared/file/abc",
        "inbox.lv",
        "inbox.lv://abc",
        "fourteen.zip",
        Some(1_250_000),
        2,
    ),
    (
        "http://przeklej.org/file/aB",
        "easypaste.org",
        "",
        "fifteen.zip",
        Some(4),
        1,
    ),
    (
        "https://reverbnation.com/band/song/16-song",
        "reverbnation.com",
        "reverbnation.com://16",
        "BandSong.mp3",
        Some(32768),
        1,
    ),
];
const SPACE: Hightail<'static> = Hightail {
    space_id: "space",
    file_id: "file",
    version_id: "v",
    name: "four.zip",
    size: 4,
};
#[test]
fn urls() -> Test {
    let cancel = CancelToken::default();
    cancel.cancel();
    for &(raw, site, id, _, _, _) in CASES {
        let expected = match site {
            "orgasm.com" => "https://www.orgasm.com/movies?id=/video/2/".to_owned(),
            "hightail.com" => "https://hightail.com/download/abc".to_owned(),
            "hornoxe.com" => "https://v.hornoxe.com/path/movie.mp4".to_owned(),
            "easypaste.org" => "https://easypaste.org/file/aB".to_owned(),
            _ => raw.replace("http://", "https://"),
        };
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(&expected)?, expected);
        assert_eq!(link_id(raw)?, if id.is_empty() { &expected } else { id });
        assert_eq!(check(&Url::parse(raw)?, &cancel), Err(Error::Cancelled));
    }
    assert_eq!(
        link_id("https://files.inbox.lv/ticket/abc")?,
        "inbox.lv://abc"
    );
    assert!(is_file("https://www.stern.de/news/item.html"));
    assert!(is_file("https://www.mathworks.com/videos/clip-456.html"));
    assert_eq!(
        canonical("https://orgasm.com/movies/recent/xyz?id=/video/2/")?,
        canonical(CASES[1].0)?
    );
    for bad in [
        "https://fake1x.com/photo/1",
        "https://1x.com/photo/a",
        "https://user@uafile.com/1",
        "https://sendfile.su:9000/5",
        "https://mathworks.com/videos/a-1.html",
        "https://inbox.lv/ticket/abc",
        "https://files.inbox.lv/ticket/z",
        "https://bild.de/video/x.html",
        "https://reverbnation.com/song/1-x",
        "https://hornoxe.com/path.mp4",
        "https://stern.de/action/1/videoembed?video=x",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/photo/1" => {
            r#"<title>A &amp; B</title><img id="img-11" src="https://1x.com/images/wrong"><img id="img-1" src="https://1x.com/images/a.png">"#
        }
        "/movies?id=/video/2/" => r#"<div class="playerHeader">Movie</div>"#,
        "/down_3.shtml" => {
            r#"<td class="downtb" title="three.zip">4 Bytes</td><a href="http://3adisk.com/mypane.aspx?id=3">"#
        }
        p if p.starts_with("/api/v1/auth/sessionInfo?cacheBuster=") => r#"{"sessionId":"sample"}"#,
        "/5" => {
            "<td>Название</td> <td>five.bin</td> (4B) <td>MD5</td> <td>aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa</td> var server_id = 4;"
        }
        "/get_download_link.php" => "token",
        "/sub/6/six.html" => {
            r#"<div class="portalust"> <h1>Subtitle<span>Boyut:</div> <div class="sub-right-container">4 B</div><form method="post" action="/down.php"><input type="hidden" name="key" value="a+b"></form>"#
        }
        "/4players.php/download_info/Downloads/Download/7/slug.html" => {
            r#"<div class="infoval filename">seven.zip</div>Dateigröße:</label><div class="infoval">1,5 KB</div>"#
        }
        "/videos/a-8.html" => r#"<video data-account="88" data-video-id="99" data-player="id">"#,
        "/action/9/videoembed?video=123" => {
            r#"<video data-account="88" data-video-id="99"><script src="//players.brightcove.net/88/id_default/index.min.js"></script>"#
        }
        "/88/id_default/index.min.js" => r#"{"policyKey":"test"}"#,
        "/playback/v1/accounts/88/videos/99" => {
            r#"{"name":"Test","published_at":"2024-01-02T10:00:00Z","sources":[{"codec":"H264","width":800,"height":600,"size":4,"src":"https://v.boltdns.net/best.mp4"},{"codec":"H264","width":320,"height":120,"size":2,"src":"https://v.boltdns.net/wrong.mp4"},{"src":"https://v.boltdns.net/index.m3u8","size":40}]}"#
        }
        "/files/aB" => {
            r#"<title>Download ten.zip file</title>Size: <strong>4</strong> bytes</p><input type="hidden" name="t" value="abc">"#
        }
        "/11" => {
            r#"<b>Имя файла:</b><i>eleven.zip</i><b>Размер:</b>4 B<a href="/download2.php?id=11">"#
        }
        "/video/title-12345.bild.html" => {
            r#"window._videoJSON={"title":"Title","headline":"News","src":"https://v.bild.de/news.mp4","type":"video/mp4"}"#
        }
        "/shared/file/abc" => {
            r#"<title>fourteen.zip - Inbox.lv Files</title><div>1.25 M</div><a href="/download/abc">"#
        }
        "/file/aB?lang=en" => r#"<script>location.href="https://easypaste.org/file/en"</script>"#,
        "/file/en" => r#"{"name":"fifteen.zip","contentSize":"4"}<a href="/file/download/aB?t=1">"#,
        "/band/song/16-song" => {
            r#"var config = {"PRIMARY_SONG":{"artist":{"name":"Band"},"name":"Song","duration":2,"bitrate":128,"url":"https://reverbnation.com/audio"}};"#
        }
        "/images/a.png"
        | "/mypane.aspx?id=3"
        | "/api/v1/download/space/file/v"
        | "/download/5/token"
        | "/down.php"
        | "/services/downloadmanager/download.php?action=start_now&DOWNLOADID=7"
        | "/best.mp4"
        | "/files/aB?t=abc"
        | "/download2.php?id=11"
        | "/context.mp4"
        | "/path/movie.mp4"
        | "/news.mp4"
        | "/download/abc"
        | "/file/download/aB?t=1&code=free"
        | "/audio" => "data",
        "/file/sms?lang=en" => {
            "If you want to download this file on high speed, please send SMS on number"
        }
        "/photo/2" => "captcha required",
        "/photo/3" => "access denied",
        "/photo/4" => r#"<img id="img-4" src="https://unrelated.invalid/images/x.png">"#,
        "/photo/5" => "please wait 15 seconds",
        "/sub/1234/no-form.html" => "pending",
        "/ticket/dd" => r#"<a href="/download/limit">"#,
        "/download/limit" => "> Parallel download limit reached",
        "/news.html" => r#"<video data-account="88" data-video-id="100" data-player="id">"#,
        "/playback/v1/accounts/88/videos/100" => {
            r#"{"sources":[{"src":"https://v.boltdns.net/index.m3u8"}]}"#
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
        "/get_download_link.php" => {
            assert!(line.starts_with("POST "));
            assert!(headers.contains("x-requested-with: xmlhttprequest"));
            assert_eq!(payload, "file_id=5");
        }
        "/down.php" => {
            assert!(line.starts_with("POST "));
            assert_eq!(payload, "key=a%2Bb");
        }
        "/context.mp4" => assert!(headers.contains("referer: https://www.hornoxe.com/story/")),
        "/11" => {
            assert!(headers.contains("mfh_mylang=en"));
            assert!(headers.contains("yab_mylang=en"));
        }
        "/api/v1/download/space/file/v" => assert!(headers.contains("sessionid=sample")),
        "/playback/v1/accounts/88/videos/99" => {
            assert!(headers.contains("accept: application/json;pk=test"));
        }
        _ => {}
    }
    let body = fixture(path);
    let code = if offline {
        "404 Missing"
    } else {
        match path {
            "/99" => "429 Busy\r\nRetry-After: 33",
            _ if body.is_empty() => "404 Missing",
            _ if partial && body == "data" => "206 Partial Content\r\nContent-Range: bytes 1-2/4",
            _ => "200 OK",
        }
    };
    let (mime, body) = if body == "data" {
        (
            "application/octet-stream",
            if partial { "at" } else { body },
        )
    } else {
        ("text/html", body)
    };
    write!(
        socket,
        "HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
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
            .args(["--exact", "hosts_wave7_e::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W7E_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W7E_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name, bytes, chunks) in CASES {
        let url = Url::parse(raw)?;
        let result = info(&url, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{site}");
            continue;
        }
        let meta = if site == "hightail.com" {
            assert_eq!(result, Err(Error::NotFound));
            SPACE.info(&url)?
        } else {
            assert!(result.is_ok(), "{site} {result:?}");
            result?
        };
        assert_eq!(meta.site, site);
        assert_eq!(meta.name, name, "{site}");
        assert_eq!(meta.size, bytes, "{site}");
        assert_eq!(meta.max_chunks, chunks);
        if site == "orgasm.com" {
            assert_eq!(open(&url, &cancel).err(), Some(Error::Unsupported));
            continue;
        }
        if site == "sendfile.su" {
            assert_eq!(
                meta.md5.as_deref(),
                Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            );
        }
        let file = if site == "hightail.com" {
            SPACE.resolve(&url, &cancel)?
        } else {
            open(&url, &cancel)?
        };
        assert_eq!(
            file.id(),
            match site {
                "mathworks.com" | "stern.de" => "Test_0_800_600".to_owned(),
                "hightail.com" => "hightail.com://spacev".to_owned(),
                _ => link_id(raw)?,
            }
        );
        assert_eq!(file.name(), name);
        assert_eq!(file.max_chunks(100), chunks);
        assert_eq!(
            file.resumable(),
            !matches!(
                site,
                "1x.com" | "3adisk.com" | "filebig.net" | "easypaste.org"
            )
        );
        let mut data = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{site}");
        data.clear();
        let r = open_range(&file, 1, 2)?;
        assert_eq!(r.status(), if file.resumable() { 206 } else { 200 });
        r.into_body().read_to_end(&mut data)?;
        let expected: &[u8] = if file.resumable() { b"at" } else { b"data" };
        assert_eq!(data, expected, "{site}");
    }
    if mode == "online" {
        extra_cases(&cancel)?;
    }
    Ok(())
}
fn extra_cases(cancel: &CancelToken) -> Test {
    let clip = File::hornoxe(
        &Url::parse("https://videos.hornoxedecrypted.com/context.mp4")?,
        &Url::parse("https://www.hornoxe.com/story/")?,
        "My clip.mp4",
        cancel,
    )?;
    assert_eq!(clip.name(), "My clip.mp4");
    for (raw, err) in [
        ("https://easypaste.org/file/sms", Error::AccountRequired),
        ("https://1x.com/photo/2", Error::CaptchaRequired),
        ("https://1x.com/photo/3", Error::Restricted),
        ("https://1x.com/photo/4", Error::InvalidUrl),
        ("https://1x.com/photo/5", wait(15)),
        (
            "https://turkcealtyazi.org/sub/1234/no-form.html",
            Error::RateLimited(None),
        ),
        ("https://files.inbox.lv/ticket/dd", wait(3600)),
        ("https://stern.de/news.html", Error::Unsupported),
        ("https://uafile.com/99", wait(33)),
    ] {
        assert_eq!(
            download(&Url::parse(raw)?, cancel).err(),
            Some(err),
            "{raw}"
        );
    }
    Ok(())
}
#[test]
fn markers() {
    for (site, body) in [
        ("1x.com", "> We cannot find that"),
        ("orgasm.com", "Movie Not Found"),
        ("sendfile.su", "Файл не найден."),
        ("4players.de", "download_start/Downloads/Download/.html"),
        ("filebig.net", ">File has been deleted"),
        ("uafile.com", "> Неверный линк"),
        ("inbox.lv", "> File has been deleted or is no longer shared"),
        ("easypaste.org", ">file was removed<"),
    ] {
        assert_eq!(pages::errors(site, body), Err(Error::NotFound));
    }
    assert_eq!(
        pages::errors("hornoxe.com", "No htmlCode read"),
        Err(wait(3600))
    );
    assert_eq!(
        pages::errors("3adisk.com", "文件不存在！"),
        Err(Error::RateLimited(None))
    );
}
