use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    ("https://snotr.com/video/1", "snotr.com", "", ""),
    (
        "https://www.mojevideo.sk/video/ab/title_a.html",
        "mojevideo.sk",
        "",
        "Clip.mp4",
    ),
    (
        "http://file.kareliadecrypted.ru/f3/987",
        "file.karelia.ru",
        "",
        "f3.zip",
    ),
    (
        "http://gaytube.com/media/4/example",
        "gaytube.com",
        "",
        "Test.mp4",
    ),
    (
        "http://demo.googlegroups.com/web/a%20b.bin?gda=old",
        "googlegroups.com",
        "",
        "a b.bin",
    ),
    ("https://vporno.tv/6/x", "vporno.tv", "", "Movie.mp4"),
    (
        "https://amunet.cloud/uploads/test.bin",
        "amunet.cloud",
        "amunet.cloud://test.bin",
        "test.bin",
    ),
    (
        "http://126xy.com/rfview_8.html",
        "126disk.com",
        "8",
        "Disk.bin",
    ),
    (
        "https://movies.appledecrypted.com/t.mov",
        "trailers.apple.com",
        "https://movies.apple.com/t.mov",
        "t.mov",
    ),
    (
        "https://123video.nl/sexvideo/10",
        "123video.nl",
        "123video.nl://10",
        "Show.flv",
    ),
    (
        "https://tenfiles.info/file/ab",
        "tenfiles.com",
        "tenfiles.com://ab",
        "doc.zip",
    ),
    (
        "https://vitaminogretmen.com/videolar/video-detay/12",
        "vitaminogretmen.com",
        "vitaminogretmen.com://12",
        "Class.mp4",
    ),
    (
        "https://i123.photobucket.com/albums/a/b/img.jpg",
        "directimages.photobucket.com",
        "",
        "img.jpg",
    ),
    (
        "https://leteckaposta.cz/14",
        "sharegadget.com",
        "sharegadget.com://14",
        "A & B.bin",
    ),
    (
        "https://global-files.net/f15",
        "global-files.net",
        "f15",
        "file.bin",
    ),
    (
        "https://xkcd.com/16/",
        "xkcd.com",
        "xkcd.com://16",
        "Comic.jpg",
    ),
];
#[test]
fn urls() -> Test {
    let cancel = CancelToken::default();
    cancel.cancel();
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, if id.is_empty() { raw } else { id });
        let expected = raw
            .replace("http://", "https://")
            .replace("appledecrypted.com", "apple.com")
            .replace("rfview_", "fileview_")
            .replace("tenfiles.info", "tenfiles.com");
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(&expected)?, expected);
        assert_eq!(check(&Url::parse(raw)?, &cancel), Err(Error::Cancelled));
    }
    for alias in [
        "sharegadget.com",
        "mysharegadget.com",
        "www.leteckaposta.cz",
    ] {
        assert_eq!(
            link_id(&format!("https://{alias}/14"))?,
            "sharegadget.com://14"
        );
    }
    for alias in ["126disk.com", "126xiazai.com"] {
        assert_eq!(link_id(&format!("https://{alias}/fileview_8.html"))?, "8");
    }
    assert!(is_file("https://hosting.photobucket.com/albums/a/b/q.webp"));
    assert!(is_file("https://vitaminogretmen.com/video/9"));
    for bad in [
        "https://xkcd.com/2",
        "https://user@tenfiles.com/file/a",
        "https://demo.googlegroups.com:899/web/a",
        "https://evilmojevideo.sk/video/ab/title.html",
        "https://i7.photobucket.com/albums/a/b/z.exe",
        "https://amunet.cloud/uploads/a/b",
        "https://126xy.com/fileview_x.html",
        "https://appledecrypted.com/a.mov",
        "ftp://snotr.com/video/3",
        "https://bad.example/2/",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> &'static str {
    match path {
        "/video/1" => r#"<source src="/master.m3u8">"#,
        "/video/ab/title_a.html" => "<title>Clip</title>rvid=2 vHash=['first','next'] vEx='22'",
        "/parts/" => {
            r#"data-href="https://a.karelia.ru/parts/b/c/wrong" data-href="https://a.karelia.ru/parts/b/c/a%20b""#
        }
        "/parts/b/c/a%20b" => "data",
        "/f3/" => {
            r#"общим размером <strong id="totalSize">4 B</strong><span>Скачать архивом:</span> <a class="zip_button sel" href="https://a.karelia.ru/data">"#
        }
        "/media/4/example" => {
            r#"<title>Test - Gaytube.com</title>flashvars.quality_720p="http://gaytube.com/bad";flashvars.quality_1080p="http://gaytube.com/data""#
        }
        "/group/demo/files" => {
            r#"<td class="namecol"><a href="http://demo.googlegroups.com/web/a+b.bin">a b.bin</a></td><td class="sizecol">4 B</td>"#
        }
        "/6/x" => "landing",
        "/playerConfig/?id=6" => "<title>Movie</title><mp4>http://v1.vmedia.tv/data</mp4>",
        "/uploads/test.bin" if h.contains("jwt=sample.token") => "data",
        "/uploads/test.bin" => "wait",
        "/jwt.php?action=get&id=test.bin" => "sample.token",
        "/fileview_8.html" => {
            "<h1 class='f'>Disk.bin</h1>大小：<b>4</b><td>文件MD5：0123456789abcdef0123456789abcdef</td>"
        }
        p if p.starts_with("/download.php?id=8&share=0&type=wt&t=") => {
            r#""http://a.126disk.com/data""#
        }
        "/t.mov" if h.contains("user-agent: quicktime/7.2") => "!next.mov",
        "/sexvideo/10" => {
            r#"<header class="titlerow"><h1>Show</h1>"https://stream.123video.nl/test.flv""#
        }
        "/file/ab" if h.contains("lang=us") => {
            r#"alt="file" />-->doc.zip</td>Size</th><td>4 B</td>"#
        }
        "/videolar/video-detay/12" => {
            r#"itemprop="name" content="Class" src="/_docs/video/12.mp4""#
        }
        "/albums/a/b/img.jpg"
            if h.contains("referer: https://i123.photobucket.com/albums/a/b/img.jpg") =>
        {
            "data"
        }
        "/14" => {
            "<a href='/file/archive' class='download-link'>A &amp; B.bin</a>File size: 0,004 KB</p>"
        }
        "/f15" | "/blocked" => "#FileProperties Download file <strong>file.bin</strong> (4 B) ",
        "/16/" => {
            r#"<div id="ctitle">Comic...</div>or hotlinking/embedding: https://imgs.xkcd.com/comics/test.jpg"#
        }
        "/17/" => "or hotlinking/embedding: https://imgs.xkcd.com/comics/",
        "/18/" => "or hotlinking/embedding: https://bad.example/img",
        "/19/" => "access denied",
        "/20/" => "premium only",
        "/21/" => "please wait 12 seconds",
        "/22/" => "captcha required",
        "/data"
        | "/web/a+b.bin"
        | "/securevideos69/2.mp4?md5=first&expires=22"
        | "/next.mov"
        | "/test.flv"
        | "/_docs/video/12.mp4"
        | "/file/archive"
        | "/Save/f15"
        | "/comics/test.jpg" => "data",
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
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        headers.push_str(&h.to_lowercase());
    }
    let body = fixture(path, &headers);
    let partial = body == "data" && headers.contains("range: bytes=1-2");
    let code = if offline || body.is_empty() {
        "404 Not Found"
    } else if partial {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else {
        "200 OK"
    };
    let mime = if body == "data" {
        "application/octet-stream"
    } else {
        "text/html"
    };
    let body = if partial { "at" } else { body };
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
            .args(["--exact", "hosts_wave7_f::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W7F_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W7F_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(raw)?;
        let result = info(&url, &cancel);
        if mode == "offline" {
            match site {
                "amunet.cloud" => assert!(matches!(open(&url, &cancel), Err(Error::NotFound))),
                "trailers.apple.com" => assert!(matches!(
                    download(&open(&url, &cancel)?),
                    Err(Error::NotFound)
                )),
                _ => assert_eq!(result, Err(Error::NotFound), "{raw}"),
            }
            continue;
        }
        if site == "snotr.com" {
            assert_eq!(result, Err(Error::Unsupported));
            continue;
        }
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{site}");
        assert_eq!(meta.id, link_id(raw)?);
        assert_eq!(meta.site, site);
        if !matches!(site, "amunet.cloud" | "trailers.apple.com") {
            assert_eq!(meta.size, Some(4), "{site}");
        }
        if site == "126disk.com" {
            assert_eq!(
                meta.md5.as_deref(),
                Some("0123456789abcdef0123456789abcdef")
            );
        }
        if site == "tenfiles.com" {
            assert!(matches!(open(&url, &cancel), Err(Error::CaptchaRequired)));
            continue;
        }
        let file = open(&url, &cancel)?;
        assert_eq!(file.info(), &meta);
        let resume = !matches!(
            site,
            "amunet.cloud"
                | "126disk.com"
                | "googlegroups.com"
                | "file.karelia.ru"
                | "directimages.photobucket.com"
        );
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(usize::MAX),
            if !resume || matches!(site, "sharegadget.com" | "xkcd.com") {
                1
            } else {
                MAX_CHUNKS
            }
        );
        let mut bytes = Vec::new();
        download(&file)?.into_body().read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data", "{site}");
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let response = open_range(&file, &h)?;
        assert_eq!(response.status().as_u16(), if resume { 206 } else { 200 });
        assert_eq!(length(&response), Some(4));
        bytes.clear();
        response.into_body().read_to_end(&mut bytes)?;
        let expected: &[u8] = if resume { b"at" } else { b"data" };
        assert_eq!(bytes, expected, "{site}");
    }
    if mode == "online" {
        check_part(&cancel)?;
        for (id, error) in [
            (17, Error::Unsupported),
            (18, Error::InvalidUrl),
            (19, Error::Restricted),
            (20, Error::AccountRequired),
            (21, wait(12)),
            (22, Error::CaptchaRequired),
        ] {
            assert_eq!(
                check(&Url::parse(&format!("https://xkcd.com/{id}/"))?, &cancel),
                Err(error)
            );
        }
        let blocked = open(&Url::parse("https://global-files.net/blocked")?, &cancel)?;
        assert_eq!(download(&blocked).err(), Some(wait(3600)));
    }
    Ok(())
}
#[test]
fn markers() {
    for (site, body) in [
        ("snotr.com", ">This video does not exist<"),
        (
            "file.karelia.ru",
            "> Файла не существует или он был удалён с сервера",
        ),
        ("gaytube.com", "This Video does not exist!"),
        ("vporno.tv", "<file>no authorised!</file>"),
        ("126disk.com", "你访问的文件包含违规内容…"),
        ("tenfiles.com", "Attention! This file was removed"),
        ("vitaminogretmen.com", "Kayıtlı video bulunmamaktadır."),
        ("sharegadget.com", "File does not exist"),
        ("global-files.net", "> The file was deleted"),
    ] {
        assert_eq!(pages::errors(site, body), Err(Error::NotFound), "{site}");
    }
}

fn check_part(cancel: &CancelToken) -> Test {
    let url = Url::parse("https://file.kareliadecrypted.ru/parts/101")?;
    let part = File::karelia_part(&url, "a b", cancel)?;
    assert_eq!(part.id(), "partsa b");
    assert_eq!(part.name(), "a b");
    let mut bytes = Vec::new();
    download(&part)?.into_body().read_to_end(&mut bytes)?;
    assert_eq!(bytes, b"data");
    assert!(matches!(
        File::karelia_part(&url, "missing", cancel),
        Err(Error::NotFound)
    ));
    Ok(())
}
