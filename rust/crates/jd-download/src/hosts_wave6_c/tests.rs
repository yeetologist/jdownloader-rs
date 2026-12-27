use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "javhd.com/en/id/1/title",
        "javhd.com",
        "javhd.com://1",
        "Trailer.mp4",
    ),
    (
        "gettr.com/streaming/a2",
        "gettr.com",
        "gettr.com://a2",
        "2024-01-01_Show.mp4",
    ),
    (
        "c-span.org/video/?3-1/forum",
        "c-span.org",
        "https://c-span.org/video/?3-1/forum",
        "2024-02-01_Forum.mp4",
    ),
    (
        "cracked.com/video_4_test.html",
        "cracked.com",
        "cracked.com://4",
        "A_B.mp4",
    ),
    (
        "lulacloud.com/d/Ab5-story",
        "lulacloud.com",
        "lulacloud.com://Ab5",
        "Story.zip",
    ),
    (
        "m.drtuber.com/video/6",
        "drtuber.com",
        "drtuber.com://6",
        "Movie.mp4",
    ),
    ("dbree.me/v/Ab7", "dbree.org", "dbree.org://Ab7", "Note.txt"),
    (
        "decryptedimgsrc.ru/album/8.html",
        "imgsrc.ru",
        "imgsrc.ru://8",
        "8_Sky.jpeg",
    ),
    (
        "thotporn.tv/user/photo/9",
        "thotporn.tv",
        "thotporn.tv://user",
        "user_9.webp",
    ),
    (
        "player.empflix.com/video/10",
        "empflix.com",
        "empflix.com://10",
        "a film.mp4",
    ),
    (
        "rtbf.bedecrypted/11",
        "rtbf.be",
        "http://rtbf.bedecrypted/11",
        "News.mp4",
    ),
    (
        "yuvutu.com/video/12/foo",
        "yuvutu.com",
        "https://yuvutu.com/video/12/foo",
        "Clip.mp4",
    ),
    (
        "otaku-attitude.net/launch-download-1-13-ddl-2.html",
        "otaku-attitude.net",
        "otaku-attitude.net://13_2",
        "13_2.mp4",
    ),
    (
        "flyfiles.net/abcdefghij",
        "flyfiles.net",
        "flyfilesnet://abcdefghij",
        "Box.zip",
    ),
    (
        "swiftload.io/e/ab15",
        "swiftload.io",
        "swiftload.io://ab15",
        "Film.mp4",
    ),
    (
        "whvn.cc/ab16",
        "wallhaven.cc",
        "wallhaven.cc://ab16",
        "ab16.png",
    ),
];
fn url(i: usize) -> Url {
    Url::parse(&format!("http://{}", CASES[i].0)).unwrap()
}
#[test]
fn links_and_aliases() {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 20);
    for (i, &(raw, site, id, _)) in CASES.iter().enumerate() {
        let input = url(i);
        let u = input.as_str();
        assert!(is_file(u), "{raw}");
        assert_eq!(site_host(u), Some(site));
        assert_eq!(link_id(u).unwrap(), id);
        let normal = canonical(u).unwrap();
        assert_eq!(link_id(&normal).unwrap(), id);
        assert_eq!(canonical(&normal).unwrap(), normal);
        assert!(!is_file(&format!("https://user@{raw}")));
        assert!(!is_file(&format!("https://bad.invalid.{raw}")));
        assert!(!is_file(&format!("http://{raw}/extra/extra")));
    }
    for (raw, normal) in [
        (
            "th.wallhaven.cc/small/ab/abc.jpg",
            "w.wallhaven.cc/full/ab/wallhaven-abc.jpg",
        ),
        ("whvn.cc/ab", "wallhaven.cc/w/ab"),
        ("www.swiftload.io/v/ab", "swiftload.io/d/ab"),
        ("m.drtuber.com/embed/123", "drtuber.com/embed/123"),
        ("decryptedimgsrc.ru/u/1.html", "imgsrc.ru/u/1.html"),
    ] {
        assert_eq!(
            canonical(&format!("http://{raw}")).unwrap(),
            format!("https://{normal}")
        );
    }
    for raw in [
        "javhd.com/en/tourjoin?id=23",
        "javhd.com/en/studio/room/abc/video/film-3",
        "www.empflix.com/t/a-b/video43",
        "www.yuvutu.com/modules.php?name=Video&op=view&video_id=25",
        "dbree.org/v/ABC",
    ] {
        assert!(is_file(&format!("http://{raw}")));
    }
}
type Step = (&'static str, &'static str);
const LANDINGS: &[Step] = &[
    ("GET /en/id/1/title", "player_api?videoId=101"),
    (
        "POST /u/live/join/a2",
        r#"{"result":{"timestamp":1704067200000,"postData":{"ttl":"Show"},"broadcast":{"url":"https://media.gettr.com/data"}}}"#,
    ),
    (
        "GET /video/?3-1/forum",
        r#"<meta property='og:title' content="Forum"><i itemprop='uploadDate'>2024-02-01<input name='progid' value='33'>"#,
    ),
    (
        "GET /video_4_test.html",
        r#"<meta name=og:name content="A/B"><video src="/data">"#,
    ),
    (
        "GET /d/Ab5-story",
        r#"<div class="fn-name"><h1>Story.zip</h1></div><div class="fi-basic-value">4B</div>"#,
    ),
    ("GET /video/6", r#"<h1 class="name">Movie</h1>"#),
    (
        "GET /v/Ab7",
        "<li>Name: Note.txt</li><li>Size: 4 B</li><a href='/d/data'>",
    ),
    (
        "GET /album/8.html",
        "<source id='big-pic-jpeg' srcset='/data'><img fetchpriority='high' alt='Sky.jpg'>",
    ),
    (
        "GET /user/photo/9",
        r#"<div class="actor-detail-image"><img src="https://thotporn.tv/data">"#,
    ),
    ("GET /video/10", "/a-film/video10"),
    ("GET /data", "probe"),
    (
        "GET /modules.php?name=Video&op=view&video_id=12",
        r#"<span itemprop="name">Clip</span>file: "https://yuvutu.com/data""#,
    ),
    ("GET /launch-download-1-13-ddl-2.html", "probe"),
    (
        "GET /abcdefghij",
        r#"<div id="file_det"> Box.zip - 1 KB<br>"#,
    ),
    (
        "GET /d/ab15",
        r#"File Name:</div><input value="Film.mp4"><input id="" value="4"><a id="downloadNow" href="https://swiftload.io/master.m3u8">"#,
    ),
    (
        "GET /w/ab16",
        r#"<img src="https://w.wallhaven.cc/full/ab/data.png"><dt>Size</dt><dd>4 B</dd>"#,
    ),
];
fn media(i: usize) -> &'static str {
    match i {
        4 => "POST /d/Ab5-story",
        6 => "GET /d/data",
        9 => "GET /1080p.mp4",
        12 => LANDINGS[i].0,
        15 => "GET /full/ab/data.png",
        _ => "GET /data",
    }
}
fn extra(i: usize, download: bool) -> Option<Step> {
    Some(match i {
        0 => (
            "GET /en/player_api?videoId=101&is_trailer=1",
            r#"{"id":101,"title":"Trailer","sources":[{"src":"/low","label":360},{"src":"/data","label":"720p"},{"src":"/adaptive.m3u8","label":1080}]}"#,
        ),
        2 if download => (
            "GET /assets/player/ajax-player.php?os=android&html5=program&id=33",
            r##"{"video":{"files":[{"qualities":[{"bitrate":{"#text":"800"},"file":{"#text":"/data"}}]}]}}"##,
        ),
        5 => (
            "GET /player_config_json/?vid=6",
            r#"{"files":{"hq":"/data","lq":"/low"}}"#,
        ),
        9 if download => (
            "GET /ajax/video-player/10",
            r#"{"html":"<source src=\"/1080p.mp4\"><source src=\"/480p.mp4\">"}"#,
        ),
        13 if download => ("POST / ", "#downlink|https://cdn.flyfiles.net/data"),
        _ => return None,
    })
}
const ERRORS: &[(usize, &str, Error)] = &[
    (0, "403", Error::Restricted),
    (
        1,
        r#"{"result":{"broadcast":{"isLive":true}}}"#,
        Error::Unsupported,
    ),
    (
        1,
        r#"{"result":{"broadcast":{"isRemoved":true}}}"#,
        Error::NotFound,
    ),
    (
        2,
        "<input name='progid' value='33'>/program/program.33.m3u8",
        Error::Unsupported,
    ),
    (
        3,
        "<title> - Funny Videos | Cracked.com</title>",
        Error::NotFound,
    ),
    (4, "g-recaptcha", Error::CaptchaRequired),
    (5, "This video was deleted", Error::NotFound),
    (6, "redirect", Error::Protocol),
    (7, "this album requires password", Error::Restricted),
    (
        8,
        r#"<div class="actor-detail-image"><img src="https://dbree.org/file">"#,
        Error::InvalidUrl,
    ),
    (9, "account required", Error::AccountRequired),
    (11, "video_noexist.png", Error::NotFound),
    (
        13,
        "var timeWait = 10;",
        Error::RateLimited(Some(Duration::from_millis(10010))),
    ),
    (13, "/captcha/test", Error::CaptchaRequired),
    (
        13,
        "This file available for downloading only for premium users",
        Error::AccountRequired,
    ),
    (14, "let error = 'not_found'", Error::NotFound),
    (15, "403", Error::AccountRequired),
];
fn serve(listener: &TcpListener, (prefix, body): Step) {
    let (mut stream, _) = listener.accept().unwrap();
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with(prefix), "{line:?} expected {prefix}");
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut headers).unwrap(), 0);
    }
    let lower = headers.to_ascii_lowercase();
    let len = lower
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .and_then(|s| s.parse().ok())
        .unwrap_or_default();
    let mut data = vec![0; len];
    reader.read_exact(&mut data).unwrap();
    match prefix {
        "POST / " => assert_eq!(data, b"getDownLink=abcdefghij&human=1"),
        "POST /u/live/join/a2" => {
            assert!(
                lower.contains("origin: https://www.gettr.com")
                    && lower.contains("referer: https://www.gettr.com")
            );
        }
        "POST /d/Ab5-story" => assert_eq!(data, b""),
        "GET /launch-download-1-13-ddl-2.html" => {
            assert!(lower.contains("referer: https://otaku-attitude.net/"));
        }
        _ => (),
    }
    let (code, mime, payload) = match body {
        "probe" => {
            assert!(lower.contains("range: bytes=0-0"));
            (
                "206 Partial Content\r\nContent-Range: bytes 0-0/4",
                "application/octet-stream",
                "f",
            )
        }
        "media" => ("200 OK", "application/octet-stream", "file"),
        "403" => ("403 Forbidden", "text/html", "denied"),
        "404" => ("404 Not Found", "text/html", "missing"),
        "429" => ("429 Too Many Requests", "text/html", "wait"),
        "redirect" => (
            "302 Found\r\nLocation: https://other.invalid/data",
            "text/html",
            "redirect",
        ),
        _ => ("200 OK", "text/html", body),
    };
    write!(stream,"HTTP/1.1 {code}\r\nContent-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{payload}",payload.len()).unwrap();
}
fn server(listener: &TcpListener) {
    for (i, &landing) in LANDINGS.iter().enumerate() {
        if i != 10 {
            serve(listener, (landing.0, "404"));
        }
        for download in [false, true] {
            if matches!(i, 10 | 12) && download {
                continue;
            }
            serve(listener, landing);
            if let Some(step) = extra(i, download) {
                serve(listener, step);
            }
            if !download && matches!(i, 0 | 3 | 7 | 8 | 11) {
                serve(listener, (media(i), "probe"));
            }
        }
        if i != 14 {
            serve(listener, (media(i), "media"));
        }
    }
    for &(i, body, _) in ERRORS {
        serve(listener, (LANDINGS[i].0, body));
    }
    serve(listener, (LANDINGS[12].0, "403"));
    serve(listener, ("GET /user/video/9", "broken"));
    serve(listener, ("GET /full/ab/wallhaven-ab16.jpg", "404"));
    serve(listener, LANDINGS[15]);
    serve(
        listener,
        (LANDINGS[14].0, r#"<a id="downloadNow" href="/data">"#),
    );
    serve(listener, ("GET /data", "media"));
    serve(listener, LANDINGS[3]);
    for body in ["redirect", "<html>login</html>"] {
        serve(listener, ("GET /data", body));
    }
}
fn downloads() {
    let cancel = CancelToken::default();
    let client = Client::new().unwrap();
    for (i, &(_, site, _, name)) in CASES.iter().enumerate() {
        let u = url(i);
        assert_eq!(File::check(&u, &cancel), Err(Error::NotFound), "{site}");
        let file = if i == 10 {
            assert_eq!(File::resolve(&u, &cancel).err(), Some(Error::NotFound));
            let direct = Url::parse("https://media.rtbf.be/data").unwrap();
            let file = File::from_rtbf(&u, &cancel, "11_http_720", name, &direct).unwrap();
            assert_eq!(file.id(), "11_http_720");
            assert_eq!(file.size(), Some(4));
            file
        } else {
            let info = check(&u, &cancel).unwrap();
            assert_eq!(info.name, name, "{site}");
            assert_eq!(info.site, site);
            assert_eq!(info.canonical, canonical(u.as_str()).unwrap());
            let resolved = File::resolve(&u, &cancel);
            if i == 14 {
                assert_eq!(resolved.err(), Some(Error::Unsupported));
                continue;
            }
            let file = resolved.unwrap();
            assert_eq!(file.id(), info.id);
            assert_eq!(file.max_chunks(999), info.max_chunks);
            assert_eq!(file.resumable(), info.resumable);
            if matches!(i, 0 | 3 | 4 | 6 | 7 | 8 | 11 | 12 | 15) {
                assert_eq!(info.size, Some(4), "{site}");
            }
            file
        };
        assert_eq!(file.name(), name);
        let mut bytes = vec![];
        file.get(&client, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"file");
    }
    for &(i, _, error) in ERRORS {
        assert_eq!(File::open(&url(i), &cancel).err(), Some(error), "case {i}");
    }
    edge_cases(&cancel, &client);
    let file = File::open(&url(3), &cancel).unwrap();
    for e in [Error::InvalidUrl, Error::Protocol, Error::Cancelled] {
        if e == Error::Cancelled {
            cancel.cancel();
        }
        let err = file.get(&client, &HeaderMap::new()).err().unwrap();
        assert_eq!(err.get_ref().unwrap().downcast_ref::<Error>(), Some(&e));
    }
}
fn edge_cases(cancel: &CancelToken, client: &Client) {
    assert_eq!(check(&url(12), cancel), Err(delay(300)));
    let broken = Url::parse("https://thotporn.tv/user/video/9").unwrap();
    assert_eq!(check(&broken, cancel), Err(Error::Unsupported));
    let thumb = Url::parse("https://th.wallhaven.cc/small/ab/ab16.jpg").unwrap();
    let info = check(&thumb, cancel).unwrap();
    assert_eq!(info.name, "ab16.png");
    assert_eq!(info.canonical, canonical(thumb.as_str()).unwrap());
    let file = File::resolve(&url(14), cancel).unwrap();
    let mut data = Vec::new();
    file.get(client, &HeaderMap::new())
        .unwrap()
        .into_body()
        .read_to_end(&mut data)
        .unwrap();
    assert_eq!(data, b"file");
    for (direct, err) in [
        ("https://rtbf.be/drm/a.m3u8", Error::Restricted),
        ("https://rtbf.be/master.m3u8", Error::Unsupported),
        ("https://rtbf.bedecrypted/data", Error::InvalidUrl),
    ] {
        let direct = Url::parse(direct).unwrap();
        assert_eq!(
            File::from_rtbf(&url(10), cancel, "1", "News.mp4", &direct).err(),
            Some(err)
        );
    }
}
#[test]
fn loopback() {
    const CHILD: &str = "JD_WAVE6C_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert!(std::env::var(LOOPBACK_VAR).unwrap().parse::<u16>().unwrap() > 0);
        downloads();
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = std::thread::spawn(move || server(&listener));
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hosts_wave6_c::tests::loopback", "--nocapture"])
        .env(CHILD, "1")
        .env(LOOPBACK_VAR, port.to_string())
        .status()
        .unwrap();
    assert!(result.success());
    thread.join().unwrap();
}
