use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://dzen.ru/video/watch/0123456789abcdef01234567",
        "dzen.ru",
        "dzen.ru://0123456789abcdef01234567",
        "item.mp4",
    ),
    (
        "https://pornflip.com/v/abc",
        "pornflip.com",
        "https://pornflip.com/v/abc",
        "item_480p.mp4",
    ),
    (
        "https://pornlib.com/video/test-2",
        "pornlib.com",
        "pornlib.com://2",
        "item.mp4",
    ),
    (
        "https://www.pdfdrive.com/my-book-e3.html",
        "pdfdrive.com",
        "pdfdrive.com://3",
        "my book.pdf",
    ),
    (
        "https://onf.ca/film/movie",
        "onf.ca",
        "onf.ca://movie",
        "item.mp4",
    ),
    (
        "https://mods.to/abcdefghij",
        "mods.to",
        "mods.to://abcdefghij",
        "item.zip",
    ),
    (
        "https://tokyomotion.net/video/7/test",
        "tokyomotion.net",
        "tokyomotion.net://7",
        "item.mp4",
    ),
    (
        "https://downloads.muchohentai.com/wp-content/uploads/20/01/test",
        "muchohentai.com",
        "muchohentai.com://20/01/test",
        "20_01_test.zip",
    ),
    (
        "https://megawrzuta.pl/pl/abcd1234",
        "megawrzuta.pl",
        "megawrzuta.pl://abcd1234",
        "item.zip",
    ),
    (
        "https://img.pimpandhost.com/image/show/id/10",
        "pimpandhost.com",
        "pimpandhost.com://10",
        "item.png",
    ),
    (
        "https://av-th.xyz/video/0123456789abcdef0123456789abcdef",
        "av-th.xyz",
        "av-th.xyz://0123456789abcdef0123456789abcdef",
        "0123456789abcdef0123456789abcdef.mp4",
    ),
    (
        "https://listal.com/viewimage/12",
        "listal.com",
        "listal.com://12",
        "item.png",
    ),
    (
        "https://mais.uol.com.br/view/13",
        "mais.uol.com.br",
        "mais.uol.com.br://13",
        "item.mp4",
    ),
    (
        "https://sendvid.com/embed/test14",
        "sendvid.com",
        "sendvid.com://test14",
        "item.mp4",
    ),
    (
        "https://jianguoyun.com/p/file15",
        "jianguoyun.com",
        "jianguoyun_com://file/folderidfile15/relPath%2F",
        "item.zip",
    ),
    (
        "https://5sing.kugou.com/fc/16.html",
        "5sing.kugou.com",
        "https://5sing.kugou.com/fc/16.html",
        "fc-item-16.mp3",
    ),
];
#[test]
fn identities() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        23
    );
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(raw)?, raw);
        assert_eq!(link_id(raw)?, id);
        assert!(!is_file(&raw.replace("https://", "https://bad@")));
    }
    for (url, key) in [
        (
            "http://playviddecrypted.com/88",
            "http://playviddecrypted.com/88",
        ),
        (
            "http://jianguoyundecrypted.com/88",
            "http://jianguoyundecrypted.com/88",
        ),
        (
            "https://playvids.com/en/v/88",
            "https://playvids.com/en/v/88",
        ),
        ("https://nfb.ca/film/ab_12/", "nfb.ca://ab_12"),
        (
            "https://osakamotion.net/embed/0123456789abcdef0123",
            "osakamotion.net://0123456789abcdef0123",
        ),
        (
            "https://player.mais.uol.com.br/?mediaId=13&type=video",
            "mais.uol.com.br://13",
        ),
        (
            "https://loadx.ws/video/0123456789abcdef0123456789abcdef",
            "loadx.ws://0123456789abcdef0123456789abcdef",
        ),
        (
            "https://pimpandhost.com/index.php/image/2-abc.html",
            "pimpandhost.com://2",
        ),
        (
            "https://megawrzuta.pl/download/0123456789abcdef0123456789abcdef.html",
            "megawrzuta.pl://0123456789abcdef0123456789abcdef",
        ),
    ] {
        assert_eq!(link_id(url)?, key);
    }
    assert_eq!(
        canonical("http://pdfdrive.com/my-book-d3.html")?,
        CASES[3].0
    );
    assert_eq!(
        canonical("http://zen.yandex.ru/video/watch/0123456789abcdef01234567")?,
        CASES[0].0
    );
    for bad in [
        "https://sendvid.com/abc/extra",
        "https://mods.to/short",
        "https://muchohentai.com/wp-content/uploads/20/01/test",
        "https://dzen.ru/video/watch/abc",
        "https://tokyomotion.net/embed/12",
        "https://jianguoyun.com/p/item#dir=folder",
        "https://listal.com:88/viewimage/12",
        "https://pornflip.com/news",
        "https://evil.sendvid.com/abc",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str) -> &'static str {
    match path {
        "/video/watch/0123456789abcdef01234567" => {
            r#"_params=({"a":[{"isShortVideo":false,"rawStreams":{"SingleStream":[{"Title":"item"}]},"streams":["/item.mp4"],"bestQualityInfo":{"sizeInBytes":"4"}}]});"#
        }
        "/v/abc" => {
            r#"<meta itemprop="name" content="item"><video data-src720="https://cdn.pornflip.com/locked" data-src480="https://cdn.pornflip.com/data">"#
        }
        "/player_config_json/?vid=2&aid=0&domain_id=0&embed=0&ref=null&check_speed=0" => {
            r#"{"title":"item","files":{"hq":"/data","lq":"/low"}}"#
        }
        "/my-book-e3.html" => {
            r#"<html><body><span class="info-green">4 B</span><a href="/file?session=abcdef">Download this book</a></body></html>"#
        }
        s if s.starts_with("/ebook/broken?id=3&session=abcdef&r=") => {
            r#""/download.pdf?id=3&amp;ext=pdf""#
        }
        s if s.starts_with("/remote/services/oembed/?url=") => r#"{"title":"item"}"#,
        "/film/movie/embed/player/?player_mode=&embed_mode=0&context_type=film" => {
            "source: '/item.mp4'"
        }
        "/abcdefghij" => {
            r#"<h1 class="title-5">item.zip</h1><span class="text-1">4 B</span><a id="download-link" href="https://mods.to/data">"#
        }
        "/video/7/test" => {
            r#"<meta property="og:title" content="item"><source src="/low" type="video/mp4"><source src="/hd/data" type="video/mp4">"#
        }
        "/wp-content/uploads/20/01/test" => {
            r#"<html><body><form method="get" action="/archive"><input type="hidden" name="test" value="1"></form></body></html>"#
        }
        "/pl/abcd1234" => {
            r#"<span>2</span> pliki<h1 class="h3">Pobierz - item</h1><form method="POST" action="/post"><input type="hidden" name="code" value="ok"></form>"#
        }
        "/image/show/id/10" => {
            r#"<img data-filename="item.jpg" data-src="//cdn.pimpandhost.com/item.png">"#
        }
        "/player/index.php?data=0123456789abcdef0123456789abcdef&do=getVideo" => {
            r#"{"downloadLinks":[],"videoSource":"/data"}"#
        }
        "/viewimage/12" => "<center><img src='https://img.listal.com/item.png'>",
        "/apiuol/v4/player/data/13" => {
            r#"{"item":{"title":"item","formats":[{"id":1,"url":"/low"},{"id":9,"url":"/data"}]}}"#
        }
        "/api/v1/videos/test14/status.json" => "{}",
        "/embed/test14" => {
            r#"<meta name="twitter:title" content="item"><source src="//cdn.sendvid.com/data">"#
        }
        "/p/file15" => "var PageInfo = {isdir:false,name:'item.zip',size:'4'};",
        s if s.starts_with("/d/ajax/fileops/pubFileLink?k=file15&name=item.zip&forwin=1&_=") => {
            r#"{"url":"https://cdn.jianguoyun.com/data"}"#
        }
        "/fc/16.html" => {
            r#"<h1 class="song_title" title="item">var SongType = "fc";var SongID = 16; "ticket":"eyJmaWxlIjoiaHR0cHM6Ly9jZG4ua3Vnb3UuY29tL2RhdGEifQ==""#
        }
        "/item.mp4"
        | "/data"
        | "/item.png"
        | "/hd/data"
        | "/archive?test=1"
        | "/download.pdf?id=3&ext=pdf"
        | "/post" => "data",
        _ => error_fixture(path),
    }
}
fn error_fixture(path: &str) -> &'static str {
    const SONG: &str = concat!(
        "/song/getsongurl?appid=2918&clientver=1000&mid=test&uuid=test",
        "&dfid=local&songid=17&songtype=yc&version=6.6.72&clienttime="
    );
    match path {
        "/yc/17.html" => r#"appkey: 'test' "ticket":"eyJzb25nSUQiOjE3LCJzb25nVHlwZSI6InljIn0=""#,
        s if s.starts_with(SONG) && s.contains("&signature=") => {
            r#"{"success":true,"data":{"squrl":"/data","sqext":"flac","sqsize":"4","lqurl":"/low"}}"#
        }
        "/video/8" => ">This is a private video",
        "/video/9" => ">This video is not available on this platform",
        "/image/11" => "Album 'test' is protected with password",
        "/image/12" => r#"<img data-src="/jump.mp4">"#,
        "/image/13" => r#"<img data-src="/bad.mp4">"#,
        "/jump.mp4" => "redirect",
        "/bad.mp4" => "<html>error",
        "/wp-content/uploads/20/01/wait" => "busy",
        "/abcdefghik" => r#"<input name="hash" value="abc">"#,
        "/film/geo/embed/player/?player_mode=&embed_mode=0&context_type=film" => {
            "MESSAGE_GEOBLOCKED"
        }
        "/v/premium" => r#"data-src720="https://cdn.pornflip.com/locked""#,
        "/video/10" => r#"<source src="/video.m3u8">"#,
        "/p/locked" => "var PageInfo = {name:'private',download_need_signin:true};",
        "/p/gone" => "var PageInfo = {isdeleted:true};",
        "/viewimage/1" => "<center><img src='https://listal.com.evil.test/test'>",
        "/video/watch/aaaaaaaaaaaaaaaaaaaaaaaa" => {
            r#"_params=({"isShortVideo":false,"duration":8,"streams":["/index.m3u8"]});"#
        }
        "/film/stream/embed/player/?player_mode=&embed_mode=0&context_type=film" => {
            "source: '/index.m3u8'"
        }
        "/player/index.php?data=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&do=getVideo" => {
            r#"{"downloadLinks":[],"videoSource":"https://example.org/index.m3u8"}"#
        }
        "/player_config_json/?vid=22&aid=0&domain_id=0&embed=0&ref=null&check_speed=0" => {
            "not json"
        }
        "/tiny-e23.html" => "removed",
        "/apiuol/v4/player/data/24" => {
            r#"{"item":{"title":"item","formats":{"HLS":{"url":"/index.m3u8"}}}}"#
        }
        "/api/v1/videos/hls/status.json" => "{}",
        "/hls" => r#"<source src="/index.m3u8">"#,
        "/yc/18.html" => "/images/404/error.jpg",
        "/empty123" => "<span>0</span> pliki",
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
    let mut request = vec![0; length];
    reader.read_exact(&mut request)?;
    if path == "/post" {
        assert!(line.starts_with("POST "));
        assert_eq!(request, b"code=ok");
    }
    if path.starts_with("/player/index.php?data=0123") {
        assert_eq!(request, b"hash=0123456789abcdef0123456789abcdef");
    }
    let body = fixture(path);
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/yc/17.html" {
        "200 OK\r\nSet-Cookie: kg_mid=test; Path=/\r\nSet-Cookie: kg_dfid=local; Path=/"
    } else if path == "/jump.mp4" {
        "302 Found\r\nLocation: https://sendvid.com/data"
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
            .args(["--exact", "hosts_wave5_d::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W5D_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W5D_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new(scope()).map_err(Error::from)?;
    for &(raw, site, _, name) in CASES {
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
        assert_eq!(
            info.resumable,
            !matches!(site, "megawrzuta.pl" | "jianguoyun.com")
        );
        if matches!(
            site,
            "dzen.ru"
                | "listal.com"
                | "pornlib.com"
                | "pdfdrive.com"
                | "sendvid.com"
                | "jianguoyun.com"
                | "mods.to"
        ) {
            assert_eq!(info.size, Some(4), "{raw}");
        }
        let resolved = File::resolve(&u, &cancel);
        let file = resolved?;
        assert_eq!(file.name(), name);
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
        let song = File::resolve(&Url::parse("https://5sing.kugou.com/yc/17.html")?, &cancel)?;
        assert_eq!(song.name(), "yc-17-17.flac");
        assert_eq!(song.size(), Some(4));
        assert_eq!(song.media.path(), "/data");
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (url, e) in [
        (
            "https://dzen.ru/video/watch/aaaaaaaaaaaaaaaaaaaaaaaa",
            Error::Unsupported,
        ),
        ("https://nfb.ca/film/stream", Error::Unsupported),
        (
            "https://loadx.ws/video/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            Error::Unsupported,
        ),
        ("https://pornlib.com/video/test-22", Error::NotFound),
        ("https://pdfdrive.com/tiny-d23.html", Error::NotFound),
        ("https://mais.uol.com.br/view/24", Error::Unsupported),
        ("https://sendvid.com/hls", Error::Unsupported),
        ("https://5sing.kugou.com/yc/18.html", Error::NotFound),
        ("https://tokyomotion.net/video/8", Error::AccountRequired),
        ("https://tokyomotion.net/video/9", Error::NotFound),
        ("https://pimpandhost.com/image/11", Error::Restricted),
        (
            "https://downloads.muchohentai.com/wp-content/uploads/20/01/wait",
            wait(60),
        ),
        ("https://mods.to/abcdefghik", Error::CaptchaRequired),
        ("https://onf.ca/film/geo", Error::Restricted),
        ("https://pornflip.com/v/premium", Error::AccountRequired),
        ("https://osakamotion.net/video/10", Error::Unsupported),
        ("https://jianguoyun.com/p/locked", Error::AccountRequired),
        ("https://jianguoyun.com/p/gone", Error::NotFound),
        ("https://listal.com/viewimage/1", Error::InvalidUrl),
        ("https://megawrzuta.pl/empty123", Error::NotFound),
        ("http://playviddecrypted.com/123", Error::Unsupported),
        ("http://jianguoyundecrypted.com/123", Error::Unsupported),
    ] {
        assert_eq!(
            File::resolve(&Url::parse(url)?, cancel).err(),
            Some(e),
            "{url}"
        );
    }
    for (id, e) in [(12, Error::InvalidUrl), (13, Error::Protocol)] {
        let f = File::resolve(
            &Url::parse(&format!("https://pimpandhost.com/image/{id}"))?,
            cancel,
        )?;
        assert_eq!(f.download(net, &HeaderMap::new()).err(), Some(e));
    }
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
