use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "music.163.com/#/song?id=42",
        "music.163.com",
        "42",
        "-.-_Artist - Album - Track.mp3",
    ),
    (
        "www.flyfile.app/v/0123456789",
        "flyfile.app",
        "0123456789",
        "fly.mp4",
    ),
    ("pornhost.com/embed/43", "pornhost.com", "43", "Clip.mp4"),
    (
        "en.scribd.com/document/44/test",
        "scribd.com",
        "44",
        "44-Book.pdf",
    ),
    (
        "filemirage.com/file/ab12cd34",
        "filemirage.com",
        "ab12cd34",
        "a_b.bin",
    ),
    (
        "upskirt.tv/play/45/a-clip",
        "upskirt.tv",
        "45",
        "a clip.mp4",
    ),
    (
        "goloady.com/file/A-b/test",
        "jumploads.com",
        "A-b",
        "jump.bin",
    ),
    (
        "cloudfam.io/abcdef12",
        "cloudfam.io",
        "abcdef12",
        "cloud.bin",
    ),
    ("en.linkbox.zone/file/fp12", "linkbox.to", "fp12", "box.zip"),
    (
        "upclouds.to/s/test-abcdef",
        "upclouds.to",
        "test-abcdef",
        "up.bin",
    ),
    (
        "www.furaffinity.net/view/46/",
        "furaffinity.net",
        "46",
        "pic.jpg",
    ),
    (
        "download.bbupload.cc/download?v=ABC12345",
        "bbupload.to",
        "ABC12345",
        "bb.bin",
    ),
    (
        "zdrive.to/abcdef123456",
        "zincdrive.com",
        "abcdef123456",
        "zinc",
    ),
    (
        "loadme.cc/file/0123456789abcdef0123",
        "loadme.cc",
        "0123456789abcdef0123",
        "load.bin",
    ),
    (
        "domesy.lol/Abcdef1234",
        "jioupload.com",
        "Abcdef1234",
        "jio.bin",
    ),
    ("bigshare.io/watch/47", "bigshare.io", "47", "big.mp4"),
];

#[test]
fn links_and_aliases() {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 29);
    for &(raw, site, fid, _) in CASES {
        let url = format!("http://{raw}");
        assert!(is_file(&url), "{url}");
        assert_eq!(site_host(&url), Some(site));
        let id = if site == "music.163.com" {
            fid.into()
        } else {
            format!("{site}://{fid}")
        };
        assert_eq!(link_id(&url), Ok(id.clone()));
        let canonical_url = canonical(&url).unwrap();
        assert!(canonical_url.starts_with("https://"));
        assert_eq!(canonical(&canonical_url), Ok(canonical_url.clone()));
        assert_eq!(link_id(&canonical_url), Ok(id));
        assert!(!is_file(&format!("https://bad@{raw}")));
        assert!(!is_file(&format!("https://invalid.{raw}")));
    }
    for d in ALL_DOMAINS {
        let &(raw, site, _, _) = CASES
            .iter()
            .find(|(_, s, _, _)| links::pages(s)(d))
            .unwrap();
        let path = raw.split_once('/').unwrap().1;
        let prefix = if site == "bbupload.to" {
            "download."
        } else {
            ""
        };
        assert_eq!(
            site_host(&format!("https://{prefix}{d}/{path}")),
            Some(site)
        );
    }
    assert_eq!(
        canonical("https://linkbox.to/file/fp12").unwrap(),
        "https://www.linkbox.to/f-detail/ZnAxMg==0"
    );
    assert_eq!(
        link_id("https://pornhost.com/12/34.html").unwrap(),
        "pornhost.com://12/34.html"
    );
    assert!(is_file("decrypted://music.163.comcover22"));
    for bad in [
        "https://bbupload.to/download?v=12345678",
        "https://pornhost.com/embed/1/2.html",
        "https://cloudfam.io/1234567",
        "https://zdrive.to/1234567890123",
        "https://bigshare.io.evil/watch/1",
        "https://upclouds.to/s/test-abcdef/",
        "https://filemirage.com:8888/file/12345678",
    ] {
        assert!(!is_file(bad));
    }
}

type Step = (&'static str, &'static str);
const LANDINGS: &[Step] = &[
    (
        "GET /api/song/detail/?id=42&ids=%5B42%5D",
        r#"{"songs":[{"name":"Track","artists":[{"name":"Artist"}],"album":{"name":"Album"},"hMusic":{"extension":"mp3","size":4,"dfsId":12},"mp3Url":"https://music.163.com/data"}]}"#,
    ),
    (
        "GET /api/public/file/0123456789",
        r#"{"name":"fly.mp4","status":"READY","token":"abc","size":4,"videoSettings":{"disableDownload":false}}"#,
    ),
    (
        "GET /43",
        r#"<a class="report button"><h1 class="video-title">Clip</h1><source src="https://cdn1.dl.pornhost.com/data" type="video/mp4">"#,
    ),
    (
        "GET /document/44/test",
        r#"<script data-hypernova-key="doc_page"><!--{"wordDocument":{"title":"Book","formats":[{"extension":"pdf","filesize":"4 B"}]}}--></script>"#,
    ),
    (
        "GET /file/ab12cd34",
        r#"<span class="d-block">a/b.bin</span><span class="d-block mt-4">(4 B)</span>/file/direct/ab"#,
    ),
    ("GET /play/45/a-clip", "<html>ok"),
    (
        "GET /file/A-b/test",
        r#"<h2 class="filename">jump.bin</h2><a href="/dl/data">"#,
    ),
    (
        "GET /abcdef12",
        r#"<p title="cloud.bin">"/redirection.php?slug=abcdef12""#,
    ),
    (
        "GET /api/file/detail?platform=web&pf=web&lan=en&itemId=fp12&needUser=1&needTpInfo=1&token=",
        r#"{"status":1,"data":{"itemInfo":{"name":"box","sub_type":"zip","size":4,"url":"https://linkbox.cloud/data"}}}"#,
    ),
    (
        "GET /backend/public/api/v1/s/test-abcdef",
        r#"{"data":{"original_name":"up.bin","size_bytes":4}}"#,
    ),
    (
        "GET /view/46/",
        r#"<div data-fullview-src="//d.furaffinity.net/pic.jpg">"#,
    ),
    (
        "GET /ajax.php?action=getdownload&data=ABC12345",
        r#"{"data":{"FileName":"bb.bin","filesize":"4","downloadUrl":"https://bbupload.com/data"}}"#,
    ),
    (
        "GET /abcdef123456",
        r#"<title>Download File: zinc — ZincDrive</title><meta name="csrf-token" content="abc"><form id="zdForm" action="/zd"></form>"#,
    ),
    (
        "GET /file/0123456789abcdef0123",
        "File name:</strong>load.bin</p>/download/0123456789abcdef0123",
    ),
    (
        "GET /Abcdef1234",
        r#"<h5 class="text-secondary mb-3">About jio.bin</h5><form action="/continue"><input name="method" value="go"></form>"#,
    ),
    (
        "GET /watch/47",
        "<title>big.mp4 watch on BigShare</title>url: 'https://bigshare.io/big.mp4'",
    ),
];

fn steps(i: usize) -> &'static [Step] {
    match i {
        0 => &[("GET /", "404"), ("GET /data", "media")],
        1 => &[
            ("POST /api/download/nonce", r#"{"nonce":"example"}"#),
            (
                "POST /api/download/assign/abc",
                r#"{"url":"https://flyfile.app","token":"file"}"#,
            ),
            ("GET /download/file", "media"),
        ],
        2 | 8 | 11 => &[("GET /data", "media")],
        3 => &[],
        4 => &[("GET /file/direct/ab", "media")],
        5 => &[
            (
                "POST /hls",
                r#"{"mp4":[{"src":"https://upskirt.tv/240p.mp4"},{"src":"https://upskirt.tv/720p.mp4"}]}"#,
            ),
            ("GET /720p.mp4", "media"),
        ],
        6 => &[("GET /dl/data", "media")],
        7 => &[
            (
                "GET /redirection.php?slug=abcdef12",
                r#""/abcdef12?step=2""#,
            ),
            ("GET /abcdef12?step=2", "ok"),
            ("GET /download_handler.php?slug=abcdef12", "media"),
        ],
        9 => &[
            (
                "GET /backend/public/api/v1/s/test-abcdef/download",
                r#"{"data":{"download_url":"/data"}}"#,
            ),
            ("GET /data", "media"),
        ],
        10 => &[("GET /pic.jpg", "media")],
        12 => &[
            ("POST /zd", "ok"),
            (
                "POST /abcdef123456/gateway/proceed",
                r#"{"redirect_url":"/abcdef123456/file"}"#,
            ),
            (
                "GET /abcdef123456/file",
                r#"Please wait <span>0</span><form id="down_1Form" action="/first"></form>"#,
            ),
            (
                "POST /first",
                r#"Please wait <span>0</span><form id="down_2Form" action="/second"><input name="_dlt" value="test"></form>"#,
            ),
            ("POST /second", "Please wait <span>0</span>"),
            (
                "POST /abcdef123456/file/generate",
                r#"{"download_link":"/data"}"#,
            ),
            ("GET /data", "media"),
        ],
        13 => &[("GET /download/0123456789abcdef0123", "media")],
        14 => &[
            (
                "POST /continue",
                r#"window.location.href = "https://example.invalid/?url=https%3A%2F%2Fblog.invalid""#,
            ),
            (
                "GET /Abcdef1234",
                r#"<form id="down_2Form" action="/second"></form><script>const downloadConfig = {"captcha":0}</script>"#,
            ),
            ("POST /second", r#"<meta name="csrf-token" content="abc">"#),
            (
                "POST /Abcdef1234/file/generate",
                r#"{"download_link":"/data"}"#,
            ),
            ("GET /data", "media"),
        ],
        _ => &[("GET /big.mp4", "media")],
    }
}

const ERRORS: &[(usize, &str, Error)] = &[
    (0, r#"{"songs":[]}"#, Error::NotFound),
    (
        1,
        r#"{"status":"READY","name":"hls","videoSettings":{"disableDownload":true}}"#,
        Error::Unsupported,
    ),
    (2, "gallery not found", Error::NotFound),
    (4, "cf-turnstile", Error::CaptchaRequired),
    (6, "This link only for premium user", Error::AccountRequired),
    (
        7,
        "The file you are looking for does not exist",
        Error::NotFound,
    ),
    (
        8,
        r#"{"status":1,"data":{"itemInfo":{"name":"a","size":4}}}"#,
        Error::AccountRequired,
    ),
    (9, r#"{"error":{"code":"NOT_FOUND"}}"#, Error::NotFound),
    (10, "registered users only", Error::AccountRequired),
    (11, r#"{"data":{"FileName":null}}"#, Error::NotFound),
    (12, "<title>Download Folder:", Error::NotFound),
    (13, "File price: <b>7 USD</b>", Error::AccountRequired),
    (14, "h-captcha", Error::CaptchaRequired),
    (
        15,
        "url: 'https://other.invalid/big.mp4'",
        Error::InvalidUrl,
    ),
    (
        15,
        "url: 'https://bigshare.io/big.m3u8'",
        Error::Unsupported,
    ),
    (
        15,
        "429",
        Error::RateLimited(Some(Duration::from_secs(300))),
    ),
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
        "POST /abcdef123456/file/generate" => assert_eq!(data, b"_token=abc&_dlt=test"),
        "POST /Abcdef1234/file/generate" => assert!(lower.contains("rqf=abcdef1234")),
        "POST /hls" => assert_eq!(data, b"id=45"),
        "POST /api/download/assign/abc" => assert_eq!(
            serde_json::from_slice::<Value>(&data).unwrap()["turnstileToken"],
            "local"
        ),
        _ => (),
    }
    let (code, mime, payload) = match body {
        "media" => ("200 OK", "application/octet-stream", "file"),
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
    for (i, &(path, body)) in LANDINGS.iter().enumerate() {
        serve(listener, (path, "404"));
        serve(listener, (path, body));
        serve(listener, (path, body));
        if i == 1 {
            serve(listener, (path, body));
        }
        for &step in steps(i) {
            serve(listener, step);
        }
    }
    for &(i, body, _) in ERRORS {
        serve(listener, (LANDINGS[i].0, body));
    }
    serve(listener, LANDINGS[5]);
    serve(listener, ("POST /hls", r#"{"mp4":[],"hls":"/video.m3u8"}"#));
    serve(
        listener,
        (
            "GET /api/mv/detail?id=77&type=mp4",
            r#"{"data":{"name":"Song","artistName":"Band","brs":{"240":"/low.mp4","1080":"/high.mp4"}}}"#,
        ),
    );
    serve(listener, ("GET /high.mp4", "media"));
    serve(listener, LANDINGS[15]);
    for response in ["redirect", "<html>login</html>"] {
        serve(listener, ("GET /big.mp4", response));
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
        if i == 3 {
            assert!(matches!(resolved, Err(Error::AccountRequired)));
            continue;
        }
        let file = if i == 1 {
            assert!(matches!(resolved, Err(Error::CaptchaRequired)));
            File::with_captcha(&u, &cancel, "local").unwrap()
        } else {
            resolved.unwrap()
        };
        assert_eq!(file.id(), info.id);
        assert_eq!(file.name(), name);
        assert_eq!(file.max_chunks(999), info.max_chunks);
        assert_eq!(file.resumable(), info.resumable);
        assert_eq!(file.size(), info.size);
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
    assert_eq!(File::open(&url(5), &cancel).err(), Some(Error::Unsupported));
    let mv = Url::parse("http://music.163.com/mv?id=77").unwrap();
    let video = File::open(&mv, &cancel).unwrap();
    assert_eq!(video.name(), "-.-_Band - - - Song.mp4");
    assert_eq!(video.get(&client, &HeaderMap::new()).unwrap().status(), 200);
    let file = File::open(&url(15), &cancel).unwrap();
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
    const CHILD: &str = "JD_WAVE4C_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        assert!(std::env::var(LOOPBACK_VAR).unwrap().parse::<u16>().unwrap() > 0);
        downloads();
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let thread = std::thread::spawn(move || server(&listener));
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "hosts_wave4_c::tests::loopback", "--nocapture"])
        .env(CHILD, "1")
        .env(LOOPBACK_VAR, port.to_string())
        .status()
        .unwrap();
    assert!(result.success());
    thread.join().unwrap();
}
