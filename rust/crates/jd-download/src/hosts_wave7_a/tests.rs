use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Case = (&'static str, &'static str, &'static str, &'static str);
const CLOUD: &str = "http://iclouddecrypted.com/A-1_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CASES: &[Case] = &[
    ("https://sta.sh/abc", "sta.sh", "", "Art.jpg"),
    (
        "https://www.romsgames.net/download/rom/",
        "romsgames.net",
        "romsgames.net://rom",
        "Rom.zip",
    ),
    (
        "https://thisav.com/video/41/",
        "thisav.com",
        "thisav.com://41",
        "Title.mp4",
    ),
    (
        "http://en.hdsex.org/embed/42",
        "hdsex.org",
        "hdsex.org://42",
        "Clip.mp4",
    ),
    (
        "https://hdsex2.com/video/42",
        "hdsex2.com",
        "hdsex2.com://42",
        "Clip.mp4",
    ),
    (
        "https://games.reveur.de/de/single/7/game.html",
        "games.reveur.de",
        "",
        "Game_7.rar",
    ),
    ("https://doci.pl/books/document", "doci.pl", "", "Doc.pdf"),
    (
        "https://megagames.com/mods/demo",
        "megagames.com",
        "megagames.com://demo",
        "Demo.zip",
    ),
    (
        "https://ddl.animeout.com/series/show.mkv",
        "animeout.xyz",
        "",
        "show.mkv",
    ),
    (CLOUD, "icloud.com", "", "photo.jpg"),
    (
        "https://files.modthesims2.com/getfile.php?file=2&v=3",
        "modthesims.info",
        "modthesims://2_3",
        "mod.zip",
    ),
    (
        "http://www.vdisk.cn/down/index/AB",
        "vdisk.cn",
        "",
        "disk.zip",
    ),
    (
        "https://gamemaps.com/mirrors/mirror/123/9",
        "gamemaps.com",
        "gamemaps.com://9",
        "map.zip",
    ),
    ("http://uploads.ru/?v=A.jpg", "uploads.ru", "", "A.jpg"),
    (
        "https://soundsnap.com/node/11",
        "soundsnap.com",
        "soundsnap.com://11",
        "sound.mp3",
    ),
    (
        "http://multcloud.com/download/SHARE",
        "multcloud.com",
        "https://multcloud.com/download/SHARE",
        "file.bin",
    ),
    (
        "https://www.zophar.net/download_file/25",
        "zophar.net",
        "zophar.net://25",
        "game.zip",
    ),
];
#[test]
fn identities() -> Test {
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, if id.is_empty() { raw } else { id });
        let expected = match site {
            "hdsex.org" => "https://hdsex.org/video/42",
            "modthesims.info" => "https://files.modthesims.info/getfile.php?file=2&v=3",
            "multcloud.com" => id,
            _ => raw,
        };
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
    }
    for url in [
        "https://sta.sh/a/extra",
        "https://hdsex.org.evil/video/4",
        "https://a:b@romsgames.net/foo",
        "https://zophar.net/download_file/1",
        "https://thisav.com/video/41",
        "https://uploads.ru/a.jpg",
        "https://icloud.com/sharedalbum/#folder",
        "https://soundsnap.com:8080/node/11",
        "http://vdisk.cn/down/index/abc",
        "https://doci.pl/",
        "https://gamemaps.com/mirrors/abc",
        "https://megagames.com/download/1",
        "https://multcloud.com/download/abc",
        "https://animeout.com/series/",
        "https://games.reveur.de/fr/foo.html",
        "https://modthesims.com/getfile.php?v=2",
    ] {
        assert!(!is_file(url), "{url}");
    }
    assert_eq!(
        link_id("https://modthesims2.info/getfile.php?file=1")?,
        "modthesims://1_null"
    );
    assert_eq!(
        link_id("https://megagames.com/download/1/2")?,
        "megagames.com://1_2"
    );
    assert_eq!(link_id("https://sta.sh/zip/abc")?, "sta.sh://zip/");
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/abc" => {
            r#"<meta property="og:title" content="Art"><meta property="og:image" content="https://sta.sh/Art.jpg"><label>Image Size:</label>4 B<br>"#
        }
        "/rom/" => "preflight",
        "/download/rom/" => {
            r#"{"name":"Rom","fileSize":"4 B"}<form id="download-form" action="/start/"><input name="token" value="A+B"></form><div dlid="12">"#
        }
        "/start/?download" => r#"{"downloadUrl":"/data"}"#,
        "/video/44/" => {
            r"<title>Title - Site</title>p}('0=\\'1://2.3/4.5\\'',6,6,'source|https|thisav|com|manifest|mpd'.split('|'))"
        }
        "/video/41/" => r#"<title>Title - Site</title><source src="/manifest.mpd" label="HD">"#,
        "/manifest.mpd" => {
            r#"<MPD><BaseURL>clip.mp4</BaseURL><SegmentURL mediaRange="0-4"/></MPD>"#
        }
        "/video/42" => r#"<div video-title="Clip"><source src="/clip.mp4">"#,
        "/video/43" => r#"<source src="/hls.m3u8" type="application/x-mpegURL">"#,
        "/de/single/7/game.html" => {
            "<title>Game zum Download</title>Downloadgröße: 4 B</td>dlType = 'mod';gameId = '2';gameShort = 'abc';"
        }
        "/includes/ajax/getDlValues.php" => r#"{"value1":4,"value2":2,"arithmethicSign":"-"}"#,
        "/includes/ajax/checkUserInput.php" => r#"{"ticket":"ok"}"#,
        "/books/document" => {
            "<section><h1>Doc.pdf</h1><div data-file-id=22><td>Rozmiar:</td><td>4 B</td>"
        }
        "/download/payment_info" => {
            r#"{"response":{"download_data":{"download_url":"/files/","time":111}}}"#
        }
        "/mods/demo" => r#"<a title="Download Demo.zip now" href="/get/demo">"#,
        "/series/show.mkv" => r#""https://ddl.animeout.xyz/public.php?show""#,
        "/public.php?show" => r#"var url = "https://ddl.animeout.xyz/show.mkv";"#,
        "/album/sharedstreams/webasseturls" => {
            r#"{"items":{"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa":{"url_location":"cdn.icloud.com","url_path":"/photo.jpg"}}}"#
        }
        "/down/index/AB" => {
            r#"文件名称: <b>disk.zip</b><br>文件大小: 4 B "http://s.vdisk.cn/d/AB/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA?key=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&x=1""#
        }
        "/mirrors/mirror/123/9" => {
            r#"<p title="map.zip">2026</time> (4 B)<form action="/downloads/download"><input name="id" value="9"></form>"#
        }
        "/?v=A.jpg" => r#"<div id="viewing">Просмотр <a href="http://s1.uploads.ru/A.jpg">"#,
        "/download/SHARE" => "share",
        "/action/share!getRootDirectory" => {
            r#"{"name":"file.bin","cloudType":"x","tokenId":"t","fileId":"a/b"}"#
        }
        "/node/12" => "sign in",
        "/node/13" => "captcha required",
        "/node/14" => "wait 24 seconds",
        "/node/16" => "<html>wrong</html>",
        "/node/17" => "#EXTM3U",
        "/node/18" => "premium only",
        "/data"
        | "/action/share!downloadShare?drives.cloudType=x&drives.tokenId=t&drives.fileId=a%2Fb&drives.fileName=file.bin&drives.fileSize=0&shareId=share"
        | "/Download.php?intDlId=7&strDlType=mod&strFileType=zip&intGameId=2&strGameShort=abc&strTicket=ok"
        | "/Art.jpg"
        | "/clip.mp4"
        | "/files/22/111"
        | "/get/demo"
        | "/show.mkv"
        | "/photo.jpg"
        | "/getfile.php?file=2&v=3"
        | "/d/AB/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA?key=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&x=1"
        | "/map.zip"
        | "/A.jpg"
        | "/node/11"
        | "/download_file/25" => "data",
        _ => "",
    }
}
fn serve(mut socket: TcpStream, mode: &str) -> io::Result<()> {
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
        "/start/?download" => {
            assert_eq!(payload, "token=A%2BB&mediaId=12");
            assert!(headers.contains("cookie: jsessionid=abc"));
        }
        "/includes/ajax/checkUserInput.php" => assert!(payload.contains(r#""result":"2""#)),
        "/download/payment_info" => assert!(payload.contains(r#""file_id":22"#)),
        "/downloads/download" => assert_eq!(payload, "id=9"),
        "/action/share!getRootDirectory" => assert_eq!(payload, "shareId=share&sharePwd="),
        "/album/sharedstreams/webasseturls" => assert!(payload.contains(r#""photoGuids":["A-1"]"#)),
        _ => {}
    }
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if mode == "restricted" {
        "403 Forbidden"
    } else if mode == "offline" {
        "404 Missing"
    } else if path == "/downloads/download" {
        "302 Found\r\nLocation: /map.zip"
    } else if path == "/node/15" {
        "302 Found\r\nLocation: https://attacker.invalid/abc"
    } else if path == "/node/19" {
        "429 Busy\r\nRetry-After: 33"
    } else if body.is_empty() {
        "404 Missing"
    } else {
        "200 OK"
    };
    let mime = if body == "data" || matches!(path, "/node/16" | "/node/17") {
        "application/octet-stream"
    } else {
        "text/html"
    };
    let filename = match path {
        "/getfile.php?file=2&v=3" => "mod.zip",
        "/node/11" => "sound.mp3",
        "/download_file/25" => "game.zip",
        _ => "",
    };
    let extra = if filename.is_empty() {
        String::new()
    } else {
        format!("Content-Disposition: attachment; filename=\"{filename}\"\r\n")
    };
    let body = if partial && body == "data" {
        "at"
    } else {
        body
    };
    write!(
        socket,
        "HTTP/1.1 {code}\r\n{extra}Set-Cookie: JSESSIONID=abc; Path=/\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\r\n{body}",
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
            .args(["--exact", "hosts_wave7_a::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W7A_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W7A_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name) in CASES {
        let u = Url::parse(raw)?;
        let result = check(&u, &cancel);
        if mode != "online" {
            let expected = if mode == "restricted" {
                Error::Restricted
            } else {
                Error::NotFound
            };
            if raw == CLOUD {
                assert_eq!(
                    File::resolve_icloud(&u, "album", &cancel).err(),
                    Some(expected)
                );
            } else {
                assert_eq!(result, Err(expected), "{raw}");
            }
            continue;
        }
        let file = if raw == CLOUD {
            assert_eq!(result, Err(Error::NotFound));
            File::resolve_icloud(&u, "album", &cancel)?
        } else {
            assert!(result.is_ok(), "{raw} {result:?}");
            let info = result?;
            assert_eq!(info.name, name, "{raw}");
            assert_eq!(info.site, site);
            let result = File::resolve(&u, &cancel);
            assert!(result.is_ok(), "{raw} {:?}", result.err());
            let file = result?;
            assert_eq!(file.id(), info.id);
            assert_eq!(file.max_chunks(usize::MAX), info.max_chunks);
            file
        };
        assert_eq!(file.name(), name, "{raw}");
        if site == "doci.pl" {
            assert_eq!(file.id(), "docipl://22");
        }
        if site != "multcloud.com" {
            assert_eq!(file.size(), Some(4), "{raw}");
        }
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
        let packed = File::resolve(&Url::parse("https://thisav.com/video/44/")?, &cancel)?;
        assert_eq!(packed.media.path(), "/clip.mp4");
        for (id, expected) in [
            (12, Error::AccountRequired),
            (13, Error::CaptchaRequired),
            (14, wait(24)),
            (15, Error::InvalidUrl),
            (16, Error::Protocol),
            (17, Error::Unsupported),
            (18, Error::AccountRequired),
            (19, wait(33)),
        ] {
            let u = Url::parse(&format!("https://soundsnap.com/node/{id}"))?;
            assert_eq!(File::resolve(&u, &cancel).err(), Some(expected), "{id}");
        }
        assert_eq!(
            File::resolve(&Url::parse("https://hdsex.org/video/43")?, &cancel).err(),
            Some(Error::Unsupported)
        );
    }
    Ok(())
}

#[test]
fn restrictions() -> Test {
    let cancel = CancelToken::default();
    cancel.cancel();
    for &(raw, _, _, _) in CASES {
        assert_eq!(
            File::check(&Url::parse(raw)?, &cancel),
            Err(Error::Cancelled)
        );
    }
    assert_eq!(
        canonical("docidecrypted://doci.pl/books/doc")?,
        "https://doci.pl/books/doc"
    );
    assert!(!is_file("docidecrypted://soundsnap.com/node/1"));
    for marker in [
        "文件已删除,无法下载.",
        "该文件已不提供下载",
        "Sorry, the share has been canceled",
        "Download not available!",
        "No Rom or Emulator found for uri",
        "The page you wanted to visit doesn't exist",
    ] {
        assert_eq!(pages::errors(marker), Err(Error::NotFound));
    }
    assert_eq!(
        pages::errors(">Mature Content Filter<"),
        Err(Error::AccountRequired)
    );
    assert_eq!(pages::errors("g-recaptcha"), Err(Error::CaptchaRequired));
    Ok(())
}
