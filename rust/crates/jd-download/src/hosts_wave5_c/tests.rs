use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "mooncloud.site/download?id=A1&site=test",
        "mooncloud.site",
        "mooncloud_site://A1",
        "A1.zip",
    ),
    (
        "incestflix.org/watch/a-b",
        "incestflix.com",
        "incestflix.com://a-b",
        "A_B.mp4",
    ),
    (
        "uflash.tv/video/22",
        "uflash.tv",
        "uflash.tv://22",
        "Film.mp4",
    ),
    (
        "bdsmstreak.com/embed/23",
        "bdsmstreak.com",
        "bdsmstreak.com://23",
        "Movie.mp4",
    ),
    (
        "titulky.com/idown.php?R=4&titulky=24",
        "titulky.com",
        "titulky.com://24",
        "24.srt",
    ),
    (
        "subsource.net/subtitle/clip/en/25",
        "subsource.net",
        "subsource.net://clip_en_25",
        "clip-25.zip",
    ),
    (
        "10drives.com/b/abcdefghij",
        "10drives.com",
        "10drives.com://abcdefghij",
        "file.bin",
    ),
    (
        "videq.dev/e/abcdefghijkl",
        "videq.com",
        "videq.com://abcdefghijkl",
        "Movie.mp4",
    ),
    (
        "aki-h.com/watch/Ab29/",
        "aki-h.com",
        "aki-h.com://Ab29",
        "Film.mp4",
    ),
    (
        "demo.vids.io/videos/abcdef012345678901",
        "sproutvideo.com",
        "https://demo.vids.io/videos/abcdef012345678901",
        "Clip.mp4",
    ),
    (
        "video.eyny.com/watch?v=Q-z",
        "eyny.com",
        "eyny.com://Q-z",
        "Film.mp4",
    ),
    (
        "sledujteto.cz/file/31/clip.html",
        "sledujteto.cz",
        "sledujteto.cz://31",
        "Show.mp4",
    ),
    (
        "svtplay.se/video/32",
        "svt.se",
        "https://svtplay.se/video/32",
        "2024-02-01_svtplay_Show1.mp4",
    ),
    (
        "superporn.com/en/video/a-film",
        "superporn.com",
        "superporn.com://a-film",
        "a film.mp4",
    ),
    (
        "romulation.net/rom/console/game",
        "romulation.org",
        "console/game",
        "Game.7z",
    ),
    (
        "mydaddy.cc/video/ff34",
        "mydaddy.cc",
        "mydaddy.cc://ff34",
        "ff34.mp4",
    ),
];
#[test]
fn links_and_aliases() {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 27);
    for &(raw, site, id, _) in CASES {
        let input = format!("http://{raw}");
        assert!(is_file(&input));
        assert_eq!(site_host(&input), Some(site));
        assert_eq!(link_id(&input).unwrap(), id);
        let normalized = canonical(&input).unwrap();
        assert_eq!(link_id(&normalized).unwrap(), id);
        assert_eq!(canonical(&normalized).unwrap(), normalized);
        assert!(!is_file(&format!("https://user@{raw}")));
        assert!(!is_file(&format!("https://bad.invalid.{raw}")));
    }
    for domain in ALL_DOMAINS {
        let &(raw, site, _, _) = CASES
            .iter()
            .find(|(_, s, _, _)| links::pages(s)(domain))
            .unwrap();
        let path = raw.split_once('/').unwrap().1;
        let url = match *domain {
            "sproutvideo.com" => {
                "https://videos.sproutvideo.com/embed/012345678901234567/0123456789012345".into()
            }
            "vids.io" => format!("https://demo.{domain}/{path}"),
            _ => format!("https://{domain}/{path}"),
        };
        assert_eq!(site_host(&url), Some(site), "{domain}");
    }
    assert_eq!(
        canonical(url(3).as_str()).unwrap(),
        "https://bdsmstreak.com/video/23"
    );
    assert_eq!(
        canonical(url(7).as_str()).unwrap(),
        "https://videq.com/d/abcdefghijkl"
    );
    for path in [
        "mydaddy.cc/video/abc-x",
        "10drives.com/b/short",
        "videq.co/d/abcdefghijkl2",
        "bdsmstreak.com/embed/1/slug",
        "titulky.com/idown.php?titulky=4",
        "uflash.tv:444/video/3",
        "romulation.org/rom/one",
        "eyny.com/watch?v=",
        "svt.se/",
        "superporn.com/embed/abc",
        "sproutvideo.com/embed/012345678901234567/0123456789012345",
    ] {
        assert!(!is_file(&format!("https://{path}")));
    }
}
type Step = (&'static str, &'static str);
const LANDINGS: &[Step] = &[
    ("GET /download?id=A1&site=test&userId=A1", r#"{"size":4}"#),
    (
        "GET /watch/a-b",
        "<title>A/B - incestflix.com</title><source src='/data' type='video/mp4'>",
    ),
    ("GET /video/22", "VIDEO | Film | UFLASH.TV"),
    (
        "GET /video/23",
        r#"<meta property="og:title" content="Movie">"https://bdsmstreak.com/movie.mp4""#,
    ),
    (
        "GET /idown.php?R=4&titulky=24",
        "CountDown(0) /idown.php?id=24",
    ),
    (
        "GET /v1/subtitle/clip/en/25",
        r#"{"subtitle":{"download_token":"abc","size":4}}"#,
    ),
    (
        "GET /b/abcdefghij",
        r#"<table class="table"><td>file.bin</td><td>4 B</td></table><a href="https://10drives.com/next">Continue"#,
    ),
    (
        "GET /d/abcdefghijkl",
        "<title>Movie</title>var id = 'abcdefghijkl'; 'videq_iframe', 'https://videq.com/frame/' 'length', 'ab'",
    ),
    (
        "GET /watch/Ab29/",
        r#"<meta property="og:title" content="Film - Aki-H Hentai">"#,
    ),
    (
        "GET /videos/abcdef012345678901",
        "<iframe src='https://videos.sproutvideo.com/embed/012345678901234567/0123456789012345'>",
    ),
    (
        "GET /watch?v=Q-z",
        "<title>Film - Free Videos & Sex Movies - XXX Tube - EYNY</title><source src='/data'>",
    ),
    (
        "GET /file/31/clip.html",
        r#"<meta property="og:title" content="Show 1.00 MB">init(31, 'https://cdn.sledujteto.cz/')"#,
    ),
    ("GET /video/32", r#"data-video-id="abcd""#),
    (
        "GET /en/video/a-film",
        r#"/embed/33 <source src="https://superporn.com/data" type="video/mp4">"#,
    ),
    (
        "GET /rom/console/game",
        r#"Full Name</strong></td><td>Game.7z</td>Filesize</strong></td><td>4 B</td>"/roms/newdownload/console/game""#,
    ),
    ("GET /video/ff34", "qualities"),
];
fn extra(i: usize) -> &'static [Step] {
    match i {
        2 => &[(
            "POST /ajax/getvideo",
            r#"{"video_src":"https://uflash.tv/data"}"#,
        )],
        9 => &[(
            "GET /embed/012345678901234567/0123456789012345",
            r#"const videoInfo = 'eyJ0aXRsZSI6IkNsaXAifQ=='; class='hd-download' href="https://videos.sproutvideo.com/data""#,
        )],
        12 => &[(
            "GET /video/abcd",
            r#"{"live":false,"rights":{"date":{"forDate":"2024-02-01T12:00"}},"programTitle":"Show","episodeTitle":"1","videoReferences":[{"format":"hls"}]}"#,
        )],
        _ => &[],
    }
}
fn steps(i: usize) -> &'static [Step] {
    match i {
        0 | 8 | 12 => &[],
        3 => &[("GET /movie.mp4", "media")],
        4 => &[("GET /idown.php?id=24", "media")],
        5 => &[("GET /v1/subtitle/download/abc", "media")],
        6 => &[
            (
                "GET /next",
                r#"id="lsdwnbtn" href="https://cdn.10drives.com/data""#,
            ),
            ("GET /data", "media"),
        ],
        7 => &[
            (
                "GET /frame/ab",
                r#"var baseURL = "https://embed.video-src.com"; var playerPath = '/vplayer';"#,
            ),
            ("GET /vplayer", r#"objectKey: "test.mp4""#),
            ("GET /test.mp4", "media"),
        ],
        11 => &[
            ("POST /services/add-file-link", r#"{"hash":"xyz"}"#),
            ("GET /player/index/sledujteto/xyz", "media"),
        ],
        14 => &[
            (
                "GET /roms/newdownload/console/game",
                r#""https://dl.romulation.org/files/a/data""#,
            ),
            ("GET /files/a/data", "media"),
        ],
        15 => &[("GET /1080.mp4", "media")],
        _ => &[("GET /data", "media")],
    }
}
const ERRORS: &[(usize, &str, Error)] = &[
    (1, "<p>Removed.</p>", Error::NotFound),
    (2, ">This is a private video", Error::AccountRequired),
    (3, ">This video doesn't exist", Error::NotFound),
    (4, "/captcha/captcha.php", Error::CaptchaRequired),
    (4, "Tyto titulky jsou úplně nové", Error::AccountRequired),
    (5, "429", Error::RateLimited(Some(Duration::from_secs(300)))),
    (6, "cf-turnstile", Error::CaptchaRequired),
    (9, "403", Error::AccountRequired),
    (10, ">找不到影片<", Error::NotFound),
    (11, ">Tento soubor již neexistuje", Error::NotFound),
    (12, "no video", Error::NotFound),
    (13, "<source src='/movie.m3u8'>", Error::Unsupported),
    (
        13,
        "<source src='https://uflash.tv/data'>",
        Error::InvalidUrl,
    ),
    (14, "Guest download limit reached", Error::RateLimited(None)),
    (14, "File too big for guests", Error::AccountRequired),
    (15, ">This domain has been blocked<", Error::Restricted),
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
        "POST /ajax/getvideo" => assert_eq!(data, b"vid=22"),
        "POST /services/add-file-link" => assert_eq!(data, br#"{"params":{"id":31}}"#),
        "GET /v1/subtitle/clip/en/25" => assert!(lower.contains("origin: https://subsource.net")),
        _ => (),
    }
    let qualities = format!(
        r#"{}<source src="/360.mp4"/><source src="/1080.mp4"/>"#,
        " ".repeat(500)
    );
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
        "qualities" => ("200 OK", "text/html", qualities.as_str()),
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
        serve(listener, (landing.0, "404"));
        for pass in 0..if i == 0 { 1 } else { 2 } {
            serve(listener, landing);
            for &step in extra(i) {
                serve(listener, step);
            }
            if pass == 0 && matches!(i, 1 | 2 | 3 | 5 | 10 | 13 | 15) {
                serve(listener, (steps(i)[0].0, "probe"));
            }
        }
        for &step in steps(i) {
            serve(listener, step);
        }
    }
    for &(i, body, _) in ERRORS {
        serve(listener, (LANDINGS[i].0, body));
    }
    serve(listener, LANDINGS[1]);
    for body in ["redirect", "<html>login</html>"] {
        serve(listener, ("GET /data", body));
    }
}
fn url(i: usize) -> Url {
    Url::parse(&format!("http://{}", CASES[i].0)).unwrap()
}

fn downloads() {
    let cancel = CancelToken::default();
    let client = Client::new().unwrap();
    for (i, &(_, site, _, name)) in CASES.iter().enumerate() {
        let u = url(i);
        assert_eq!(File::check(&u, &cancel), Err(Error::NotFound), "{site}");
        let info = check(&u, &cancel).unwrap();
        assert_eq!(info.name, name, "{site}");
        assert_eq!(info.site, site);
        assert_eq!(info.canonical, canonical(u.as_str()).unwrap());
        let resolved = File::resolve(&u, &cancel);
        if i == 0 {
            assert_eq!(resolved.err(), Some(Error::AccountRequired));
            continue;
        }
        if matches!(i, 8 | 12) {
            assert_eq!(resolved.err(), Some(Error::Unsupported));
            continue;
        }
        let file = resolved.unwrap();
        if i == 13 {
            assert_eq!(file.id(), "superporn.com://33");
        }
        assert_eq!(file.id(), info.id);
        assert_eq!(file.name(), name);
        assert_eq!(file.max_chunks(999), info.max_chunks);
        assert_eq!(file.resumable(), info.resumable);
        if matches!(i, 1 | 2 | 3 | 5 | 10 | 13 | 15) {
            assert_eq!(info.size, Some(4));
        } else {
            assert_eq!(file.size(), info.size);
        }
        let mut bytes = Vec::new();
        file.get(&client, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"file");
    }
    for &(i, _, e) in ERRORS {
        assert_eq!(File::open(&url(i), &cancel).err(), Some(e), "case {i}");
    }
    let file = File::open(&url(1), &cancel).unwrap();
    for e in [Error::InvalidUrl, Error::Protocol, Error::Cancelled] {
        if e == Error::Cancelled {
            cancel.cancel();
        }
        let r = file.get(&client, &HeaderMap::new()).err().unwrap();
        assert_eq!(r.get_ref().unwrap().downcast_ref::<Error>(), Some(&e));
    }
}

#[test]
fn loopback() {
    const CHILD: &str = "JD_WAVE5C_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert!(std::env::var(LOOPBACK_VAR).unwrap().parse::<u16>().unwrap() > 0);
        downloads();
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = std::thread::spawn(move || server(&listener));
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hosts_wave5_c::tests::loopback", "--nocapture"])
        .env(CHILD, "1")
        .env(LOOPBACK_VAR, port.to_string())
        .status()
        .unwrap();
    assert!(result.success());
    thread.join().unwrap();
}
