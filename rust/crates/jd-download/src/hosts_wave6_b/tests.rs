use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://seedr.cc/download/archive/AB?token=abc&exp=123",
        "seedr.cc",
        "",
        "item.zip",
    ),
    (
        "https://www.softpedia.com/get/Programming/Item.shtml",
        "softpedia.com",
        "",
        "item.exe",
    ),
    ("https://uploda.sh/Ab12", "uplodash.com", "Ab12", "item"),
    (
        "https://www.youjizz.com/videos/x-4.html",
        "youjizz.com",
        "",
        "item.mp4",
    ),
    (
        "https://coolrom.com.au/roms/gba/5/Test.php",
        "coolrom.com",
        "5",
        "item.rom",
    ),
    (
        "https://girlfriendvideos.com/members/a/abc/6.php",
        "girlfriendvideos.com",
        "abc/6",
        "item.mp4",
    ),
    (
        "https://de.ivoox.com/en/test-audios-mp3_rf_7_1.html",
        "ivoox.com",
        "7",
        "item.mp3",
    ),
    (
        "https://app.frame.io/reviews/00000000-0000-0000-0000-000000000008",
        "app.frame.io",
        "",
        "item_original.mp4",
    ),
    (
        "https://getshared.com/aBcD1234",
        "getshared.com",
        "aBcD1234",
        "item.zip",
    ),
    (
        "https://top4top.io/downloadf-10-rar.html",
        "top4top.io",
        "10-rar",
        "item.rar",
    ),
    (
        "https://pixabay.com/en/photos/test-11/",
        "pixabay.com",
        "11",
        "item.jpg",
    ),
    (
        "https://www.youtv.de/tv-sendungen/12-tv",
        "youtv.de",
        "12",
        "",
    ),
    (
        "https://oboom.io/file/x-13/item",
        "oboom.io",
        "x-13",
        "item",
    ),
    (
        "https://worldclips.ru/clips/Artist/Track",
        "worldclips.ru",
        "",
        "Artist - Track.avi",
    ),
    (
        "https://mega2.cc/en/f/15/0123456789abcdef0123456789abcdef",
        "mega.dp.ua",
        "150123456789abcdef0123456789abcdef",
        "item",
    ),
    (
        "https://emturbovid.com/t/abcdefghij",
        "turboviplay.com",
        "abcdefghij",
        "item.mp4",
    ),
];

#[test]
fn identities() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        22
    );
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(raw)?, raw);
        assert_eq!(
            link_id(raw)?,
            if id.is_empty() {
                raw.to_owned()
            } else {
                format!("{site}://{id}")
            }
        );
        assert!(!is_file(&format!("https://{site}/!")));
    }
    for (raw, expected) in [
        (
            "http://dev.worldclips.ru/clips/Artist/Track",
            "https://worldclips.ru/clips/Artist/Track",
        ),
        (
            "http://up.top4top.net/downloadf-10-rar.html",
            "https://top4top.io/downloadf-10-rar.html",
        ),
        (
            "http://youjizz.com/videos/embed/4",
            "https://www.youjizz.com/videos/x-4.html",
        ),
        (
            "https://drivers.softpedia.com/progDownload/Item-Download-2.html",
            "https://www.softpedia.com/get/Programming/Item.shtml",
        ),
        (
            "http://pixabay.com/images/download/test-11/",
            "https://pixabay.com/dummy-11",
        ),
    ] {
        assert_eq!(canonical(raw)?, expected);
        assert_eq!(canonical(expected)?, expected);
        assert_eq!(link_id(raw)?, link_id(expected)?);
    }
    for bad in [
        "https://seedr.cc/download/archive/1?token=a",
        "http://seedr.cc/download/file/1",
        "https://www.app.frame.io/reviews/00000000-0000-0000-0000-000000000008",
        "https://uploda.sh.evil.test/test",
        "https://user@uploda.sh/test",
        "https://getshared.com/abc",
        "https://uploda.sh:88/test",
        "https://mega2.dp.ua/f/1/abc",
        "https://youjizz.com/videos/embed/x",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}

#[test]
fn aliases_and_names() -> Test {
    for (site, domain, path) in [
        ("coolrom.com", "coolrom.com.au", "roms/gba/5/Game.php"),
        (
            "mega.dp.ua",
            "mega2.dp.ua",
            "f/1/0123456789abcdef0123456789abcdef",
        ),
        (
            "mega.dp.ua",
            "mega2.cc",
            "f/1/0123456789abcdef0123456789abcdef",
        ),
        ("uplodash.com", "uploda.sh", "abcd"),
        ("turboviplay.com", "emturbovid.com", "t/0123456789"),
        ("top4top.io", "top4top.net", "downloadf-10-zip.html"),
    ] {
        let original = format!("https://{site}/{path}");
        let alias = format!("https://{domain}/{path}");
        assert_eq!(site_host(&alias), Some(site));
        assert_eq!(link_id(&original)?, link_id(&alias)?);
    }
    assert_eq!(filename("../test:name?")?, ".._test_name_");
    assert_eq!(filename("CON.zip")?, "_CON.zip");
    assert_eq!(filename(".."), Err(Error::Protocol));
    assert_eq!(filename("a\u{202e}b"), Err(Error::Protocol));
    Ok(())
}

fn fixture(path: &str) -> &'static str {
    match path {
        "/get/Programming/Item.shtml" => {
            r#"FILENAME: <a title="item.exe"> 2 MB var spjs_prog_id=2; var sp_xaja_root="https://www.softpedia.com/";"#
        }
        "/_xaja/dlinfo.php" => r#""/dyn-postdownload.php?p=2&t=0&i=1""#,
        "/dyn-postdownload.php?p=2&t=0&i=1" => {
            r#"<meta http-equiv="refresh" content="0; url=https://download.softpedia.com/data">"#
        }
        "/token/Ab12" => r#"{"token":"a&b"}"#,
        "/d/Ab12?token=a%26b" => r#"{"name":"item","size":"4","directToken":"pass"}"#,
        "/videos/x-4.html" => {
            r#"<h2>item</h2><iframe src="https://www.youjizz.com/videos/embed/4">"#
        }
        "/videos/embed/4" => {
            r#"dataEncodings = [{"quality":"360","filename":"/low"},{"quality":"720","filename":"/data"},{"quality":"1080","filename":"/list.m3u8"}];"#
        }
        "/roms/gba/5/Test.php" => "<b>Dateiname:</b> item.rom<br><b>Dateigröße:</b>4 B<br>",
        "/dlpop.php?id=5" => r#""https://dl.coolrom.com/dli/5/item""#,
        "/members/a/abc/6.php" => r#"{"name":"item"} "/videos/a/abc/6.mp4""#,
        "/en/test-audios-mp3_rf_7_1.html" => {
            r#"<meta property="og:title" content="item en iVoox">var audio_duration  = '1:00'; $('#downloadlink').load('part')"#
        }
        "/en/part" => "downloadFollow(event,'https://files.ivoox.com/data')",
        "/v2/review_links/00000000-0000-0000-0000-000000000008/items/shared" => {
            r#"[{"asset":{"name":"item.mp4","filesize":4,"original":"https://cdn.frame.io/data"}}]"#
        }
        "/aBcD1234" => {
            r#"<b id="stats-total">1</b><span class="name">item.txt</span><b>4 B</b><br>Total size<form action="handler/download" method="post"><input name="key" value="a b"></form>"#
        }
        "/downloadf-10-rar.html" => {
            r#"<h1 class="title_page">item | تحميل</h1><td>حجم الملف</td><td class="tddata">4 B</td><form method="post" action="/process/10"><input name="id" value="10"></form>"#
        }
        "/process/10" => r#""https://up.top4top.io/f_10""#,
        "/en/photos/test-11/" => {
            r#"<title>item - Free Photo on Pixabay</title><img srcset="https://cdn.pixabay.com/low.jpg 1x, https://cdn.pixabay.com/data.jpg 1.333x">"#
        }
        "/api/2.0/apiGetFileInfo/" => r#"{"fileName":"item","fileSize":"4"}"#,
        "/clips/Artist/Track" => r#"<tr class="off"><td>2 МБ</td><td>avi</td></tr>"#,
        "/en/f/15/0123456789abcdef0123456789abcdef" => {
            r#"<div class="urlfile">item</div><span class="hidden-link" data-link="https://dl.mega.dp.ua/data">"#
        }
        "/t/abcdefghij" => {
            r#"<title>item</title><video data-hash="https://cdn.turboviplay.com/movie.m3u8">"#
        }
        "/download/archive/AB?token=abc&exp=123"
        | "/data"
        | "/download/pass"
        | "/dli/5/item"
        | "/videos/a/abc/6.mp4"
        | "/handler/download"
        | "/f_10"
        | "/data.jpg" => "data",
        "/password" => r#"<form action="handler/password">"#,
        "/captchas" => "captcha_required",
        "/waittime" => "Please wait 17 seconds",
        "/notfound" => "Upload not found",
        "/t/0123456789" => ">Video Unavailable",
        "/token/gone" => r#"{"message":"missing"}"#,
        "/members/a/abc/7.php" => r#""/videos/a/abc/7.mp4""#,
        "/members/a/abc/8.php" => r#""/videos/a/abc/8.mp4""#,
        "/videos/a/abc/7.mp4" | "/videos/a/abc/8.mp4" => "<html>oops",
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
    let mut cookie = false;
    let mut referred = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        cookie |= h.trim().eq_ignore_ascii_case("cookie: id=test");
        referred |= h
            .trim()
            .eq_ignore_ascii_case("referer: https://smartfeecalculator.com/");
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    let mut post = vec![0; length];
    reader.read_exact(&mut post)?;
    match path {
        "/_xaja/dlinfo.php" => assert_eq!(post, b"t=15&id=2"),
        "/api/2.0/apiGetFileInfo/" => assert_eq!(post, b"id=x-13"),
        "/handler/download" => assert_eq!(post, b"key=a+b"),
        "/process/10" => assert_eq!(post, b"id=10"),
        "/d/Ab12?token=a%26b" => assert!(referred && cookie),
        _ => {}
    }
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/token/Ab12" {
        "200 OK\r\nSet-Cookie: id=test; Path=/"
    } else if path.starts_with("/download/archive/") {
        "200 OK\r\nContent-Disposition: attachment; filename=\"item.zip\""
    } else if path == "/videos/a/abc/8.mp4" {
        "302 Found\r\nLocation: https://getshared.com/data"
    } else if body.is_empty() {
        "404 Missing"
    } else {
        "200 OK"
    };
    let mime = if body == "data" || body == "<html>oops" {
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
            .args(["--exact", "hosts_wave6_b::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W6B_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W6B_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(raw)?;
        if site == "youtv.de" {
            assert_eq!(check(&url, &cancel), Err(Error::AccountRequired));
            assert_eq!(
                File::resolve(&url, &cancel).err(),
                Some(Error::AccountRequired)
            );
            continue;
        }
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
        assert_eq!(info.site, site);
        assert_eq!(info.name, name, "{raw}");
        assert_eq!(info.canonical, raw);
        let key = if site == "app.frame.io" {
            "app.frame.io://00000000-0000-0000-0000-000000000008/original".to_owned()
        } else {
            link_id(raw)?
        };
        assert_eq!(info.id, key);
        let size = match site {
            "softpedia.com" | "worldclips.ru" => Some(2 * 1024 * 1024),
            "ivoox.com" => Some(60 * 12288),
            "girlfriendvideos.com" | "pixabay.com" | "mega.dp.ua" | "turboviplay.com" => None,
            _ => Some(4),
        };
        assert_eq!(info.size, size, "{site}");
        let result = File::resolve(&url, &cancel);
        if matches!(site, "oboom.io" | "worldclips.ru") {
            assert_eq!(result.err(), Some(Error::AccountRequired));
            continue;
        }
        if site == "turboviplay.com" {
            assert_eq!(result.err(), Some(Error::Unsupported));
            continue;
        }
        assert!(result.is_ok(), "{site} {:?}", result.err());
        let file = result?;
        assert_eq!(file.id(), key);
        assert_eq!(file.name(), name);
        assert_eq!(file.size(), size);
        assert_eq!(file.resumable(), site != "mega.dp.ua");
        assert_eq!(file.max_chunks(1000), info.max_chunks);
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
        assert_eq!(data, expected, "{site}");
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (raw, error) in [
        ("https://seedr.cc/download/file/1", Error::AccountRequired),
        ("https://getshared.com/password", Error::Restricted),
        ("https://getshared.com/captchas", Error::CaptchaRequired),
        ("https://getshared.com/waittime", wait(17)),
        ("https://getshared.com/notfound", Error::NotFound),
        ("https://turboviplay.com/t/0123456789", Error::NotFound),
        ("https://uplodash.com/gone", Error::NotFound),
        ("https://worldclips.ru/clips/top/1", Error::NotFound),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(raw)?, cancel).err(),
            Some(error),
            "{raw}"
        );
    }
    for (id, error) in [(7, Error::Protocol), (8, Error::InvalidUrl)] {
        let url = Url::parse(&format!(
            "https://girlfriendvideos.com/members/a/abc/{id}.php"
        ))?;
        let file = File::open(net, &url, cancel)?;
        assert_eq!(file.download(net, &HeaderMap::new()).err(), Some(error));
    }
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        File::resolve(&Url::parse("https://getshared.com/abcdefgh")?, &token).err(),
        Some(Error::Cancelled)
    );
    Ok(())
}
