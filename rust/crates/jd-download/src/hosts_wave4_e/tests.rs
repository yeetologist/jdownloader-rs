use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};

const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "upload.city/abcdefghij/preview",
        "upload.city",
        "abcdefghij",
        "city.bin",
    ),
    (
        "en.novelcool.com/chapter/Chapter-5/11-2.html",
        "novelcool.com",
        "",
        "Story - 5 - 2.webp",
    ),
    (
        "vidsonic.net/e/abcdefghijkl",
        "vidsonic.net",
        "abcdefghijkl",
        "Clip",
    ),
    (
        "bibeltv.de/mediathek/videos/show-123",
        "bibeltv.de",
        "123",
        "Show.mp4",
    ),
    ("filestore.to/?d=ABC", "filestore.to", "ABC", "store.bin"),
    (
        "slideshare.net/user/movie",
        "slideshare.net",
        "",
        "Slides.mp4",
    ),
    ("9cloud.us/download/1/2", "9cloud.us", "1/2", "nine.zip"),
    (
        "one.stackstorage.com/s/tok",
        "stackstorage.com",
        "",
        "stack.bin",
    ),
    (
        "www.idrive.com/idrive/sh/sh/abc",
        "idrive.com",
        "",
        "drive.bin",
    ),
    (
        "wrzuta.net/file/12345678901234567890",
        "wrzuta.net",
        "12345678901234567890",
        "wrzuta.zip",
    ),
    (
        "zerofs.link/f/1234567890123456/",
        "zerofs.link",
        "1234567890123456",
        "zero.zip",
    ),
    (
        "strmup.to/v/1234567890123",
        "streamup.ws",
        "1234567890123",
        "Stream.mp4",
    ),
    (
        "vizey.co/e/ABCDEFGHIJ",
        "vizey.co",
        "ABCDEFGHIJ",
        "clean_name.mp4",
    ),
    (
        "uploadcafe.com/download/Cafe",
        "uploadcafe.com",
        "Cafe",
        "cafe.bin",
    ),
    (
        "windfiles.com/share/pwd/?shareId=abcdefghijklmn",
        "windfiles.com",
        "abcdefghijklmn",
        "abc",
    ),
    (
        "videy.tv/s/abcdefgh",
        "lixstream.com",
        "abcdefgh",
        "Lix.mp4",
    ),
];

#[test]
fn links_and_aliases() {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        83
    );
    for &(input, site, key, _) in CASES {
        let raw = format!("http://{input}#fragment");
        assert!(is_file(&raw));
        assert_eq!(site_host(&raw), Some(site));
        let path = match site {
            "upload.city" => "upload.city/abcdefghij/file",
            "vidsonic.net" => "vidsonic.net/d/abcdefghijkl",
            "streamup.ws" => "streamup.ws/1234567890123",
            "windfiles.com" => "windfiles.com/share/abcdefghijklmn",
            _ => input,
        };
        let expected = format!("https://{path}");
        assert_eq!(canonical(&raw).unwrap(), expected);
        assert_eq!(
            link_id(&raw).unwrap(),
            if key.is_empty() {
                expected
            } else {
                format!("{site}://{key}")
            }
        );
        assert!(!is_file(&format!("https://evil.{site}/")));
        assert!(!is_file(&format!("https://evil@{input}")));
    }
    for &d in ALL_DOMAINS.iter().skip_while(|s| **s != "lixstream.com") {
        assert_eq!(
            site_host(&format!("https://www.{d}/e/ABCDEFGH")),
            Some("lixstream.com")
        );
    }
    assert_eq!(
        link_id("https://lixstream.com/s/abcdefgh?p=1&f=01234567890123456789012345678901").unwrap(),
        "lixstream.com://01234567890123456789012345678901"
    );
    assert_eq!(
        link_id("https://stackstorage.com/fileid/17").unwrap(),
        "stackstorage://file/17"
    );
    for bad in [
        "vidsonic.net/e/toolong123456",
        "upload.city/123/file",
        "9cloud.us/download/1/a",
        "slideshare.net/category/test",
        "lixstream.com/e/abcdefgh?p=3",
        "streamup.ws.evil.org/1234567890123",
        "filestore.to/?d=lower",
        "vizey.co:123/e/1234567890",
    ] {
        assert!(!is_file(&format!("https://{bad}")), "{bad}");
    }
}
type Reply = (&'static str, &'static str, &'static str);
fn route(method: &str, path: &str, request: &str) -> Reply {
    let html = match (method, path) {
        ("GET", "/abcdefghij/file") => {
            assert!(request.contains("adb=0"));
            r#"<span class="text-break h3">city.bin</span><span>(4 B)</span><form action="/free" method="post"><input name="method" value="free"></form>"#
        }
        ("POST", "/free") => {
            assert!(request.ends_with("method=free"));
            r#"<form id="down_2Form">"#
        }
        ("GET", "/chapter/Chapter-5/11-2.html") => {
            r#"cur_book_id = "9";cur_chapter_id = "11";<span class="ifont-arrow-left ifont-white ifont-small"></span>Story</a><img id="manga_picid_1" src="https://img.novelcool.com/data">"#
        }
        ("GET", "/d/abcdefghijkl") => r#"<p class="video-title">Clip</p>"#,
        ("GET", "/e/abcdefghijkl") => "const _0x1 = '38|75|33|6d';",
        ("GET", "/mediathek/videos/show-123") => {
            r#"<meta property="og:title" content="Show | Bibel TV">{"video":{"id":456}}"#
        }
        ("POST", "/mediathek/videos/show-123") => {
            assert!(request.contains("next-action:") && request.ends_with(r#"[456,"123"]"#));
            r#"1:{"video":{"editions":[{"videoUrls":[{"width":1,"type":"video/mp4","url":"/low"},{"width":2,"type":"video/mp4","src":"/data"}]}]}}"#
        }
        ("GET", "/?d=ABC") => {
            r#"<div class="file">store.bin</div><div class="size">4 B</div><form method="post" action="/first"><button>Download</button></form>"#
        }
        ("POST", "/first") => {
            r#"<form method="post" action="/second" data-wait="0"><button>Download starten</button></form>"#
        }
        ("POST", "/second") => r#"<iframe class="downframe" src="/data">"#,
        ("GET", "/user/movie") => {
            r#"slideshare_object, {"slideshow":{"title":"Slides","type":"video"}});embed_code/key/K"#
        }
        ("GET", "/slideshow/embed_code/key/K") => r#""//vcdn.slidesharecdn.com/v-SD.mp4""#,
        ("HEAD", "/v-HD.mp4") => return ("403 Forbidden", "", ""),
        ("GET", "/download/1/2") => r#">Filename: nine.zip<>Size: 4 B<"/download/fetch-buttons/2""#,
        ("GET", "/download/fetch-buttons/2") => r#""https://slow.9cloud.us/data""#,
        ("POST", "/api/v2/share/tok") => {
            return (
                "200 OK",
                "X-Sharetoken: test\r\nX-Csrf-Token: csrf\r\n",
                "{}",
            );
        }
        ("GET", "/api/v2/share/tok") => {
            assert!(
                request.contains("x-sharetoken: test") && request.contains("ShareSession=test")
            );
            r#"{"id":17,"size":4,"name":"stack.bin","dir":false}"#
        }
        ("GET", "/idrive/sh/sh/abc") => {
            r#"var share_Response = {"shareid":"abc"};var evsTokenUrl="https://files.idrive.com/token";"#
        }
        ("HEAD", "/token") => {
            return (
                "200 OK",
                "Set-Cookie: EVSID=test; Domain=idrive.com; Path=/\r\n",
                r#"var share_Response = {"shareid":"abc"};"#,
            );
        }
        ("POST", "/idrive/home/shareProperties") => {
            r#"{"serverAddress":"files.idrive.com","contents":[{"name":"drive.bin","resourcePath":"/drive.bin","size":4,"resourceType":"1"}]}"#
        }
        ("GET", s) if s.starts_with("/apiJD2/link.php?link=") => {
            r#"{"status":"ok","FileName":"wrzuta.zip","size":"4 B"}"#
        }
        ("GET", "/file/12345678901234567890") => "<form></form>",
        ("GET", "/f/1234567890123456/") => "Name:</b></span>zero.zip<Size:</b></span>4 B<li>",
        ("GET", "/1234567890123") => {
            "<title>Stream</title> streaming_url: \"https://streamup.ws/v.m3u8\"                                                   "
        }
        ("GET", "/api/videos/public?id=ABCDEFGHIJ&noCount=true") => {
            r#"{"success":true,"video":{"filename":"clean/name.mp4","size":4,"url":"/data"}}"#
        }
        ("GET", "/download/Cafe") => {
            "const fileId = 1;<title>Uploadcafe - Download cafe.bin</title>"
        }
        ("GET", "/share/abcdefghijklmn") => {
            r#"<table><th>File Name</th><th class="encn">ZGVm</th></table>"/download/slow/test""#
        }
        ("GET", "/download/slow/test") => {
            r#"<form action="/download/jump" method="post"><input name="ticket" value="ok"></form>"#
        }
        ("POST", "/v2/s/home/resources/abcdefgh") => {
            r#"{"suid":"1","files":[{"display_name":"Lix.m3u8","size":4,"id":"x"}]}"#
        }
        ("GET", "/v2/s/home/resource/4/01234567890123456789012345678901") => {
            r#"{"suid":"4","files":[{"display_name":"Sample.mp4","size":4,"id":"y"}]}"#
        }
        ("GET", "/v2/s/assets/f?id=y&uid=4") => r#"{"url":"ZW5jcnlwdGVk"}"#,
        ("GET", "/v2/s/assets/f?id=x&uid=1") => r#"{"url":"https://sm.luxsmab.com/data"}"#,
        _ => return final_route(method, path, request),
    };
    ("200 OK", "Content-Type: text/html\r\n", html)
}
fn final_route(method: &str, path: &str, request: &str) -> Reply {
    if request.contains("range: bytes=1-2") {
        assert_eq!((method, path), ("GET", "/data"));
        return (
            "206 Partial Content",
            "Content-Type: application/octet-stream\r\nContent-Range: bytes 1-2/4\r\n",
            "AT",
        );
    }
    match (method, path) {
        ("POST", "/download/jump") => {
            assert!(request.ends_with("ticket=ok"));
            return ("302 Found", "Location: /data\r\n", "");
        }
        ("GET", "/evs/downloadFile?version=0&p=%2Fdrive.bin") => {
            assert!(request.contains("EVSID=test"));
        }
        (
            "GET",
            "/api/v2/share/tok/files/17/download/stack.bin?contentDisposition=1&CSRF-Token=csrf",
        ) => assert!(request.contains("ShareSession=test")),
        ("GET" | "HEAD", "/data" | "/v-SD.mp4") => (),
        _ => panic!("unexpected request {method} {path}"),
    }
    (
        "200 OK",
        "Content-Type: application/octet-stream\r\n",
        "DATA",
    )
}
fn serve(mut socket: TcpStream, offline: bool) {
    let mut reader = BufReader::new(&mut socket);
    let mut req = String::new();
    while !req.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut req).unwrap() > 0);
    }
    let len = first(rx!(r"content-length: (\d+)"), &req).map_or(0, |n| n.parse().unwrap());
    let mut data = vec![0; len];
    reader.read_exact(&mut data).unwrap();
    req.push_str(&String::from_utf8(data).unwrap());
    let mut parts = req.split_ascii_whitespace();
    let method = parts.next().unwrap();
    let path = parts.next().unwrap();
    let (code, h, b) = if offline {
        ("404 Not Found", "", "")
    } else {
        route(method, path, &req)
    };
    write!(
        socket,
        "HTTP/1.1 {code}\r\nConnection: close\r\n{h}Content-Length: {}\r\n\r\n{}",
        b.len(),
        if method == "HEAD" { "" } else { b }
    )
    .unwrap();
}
#[test]
fn loopback() {
    for mode in ["offline", "download"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            for socket in listener.incoming() {
                let socket = socket.unwrap();
                if socket.peek(&mut [0]).unwrap() == 0 {
                    break;
                }
                serve(socket, mode == "offline");
            }
        });
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "hosts_wave4_e::tests::replay", "--nocapture"])
            .env(LOOPBACK_VAR, port.to_string())
            .env("JD_W4E_REPLAY", mode)
            .output()
            .unwrap();
        drop(TcpStream::connect(("127.0.0.1", port)));
        server.join().unwrap();
        assert!(
            result.status.success() && String::from_utf8_lossy(&result.stdout).contains("1 passed"),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
}
#[test]
fn replay() {
    let Ok(mode) = std::env::var("JD_W4E_REPLAY") else {
        return;
    };
    assert!(std::env::var(LOOPBACK_VAR).unwrap().parse::<u16>().unwrap() > 0);
    let cancel = CancelToken::default();
    let client = Client::new().unwrap();
    if mode == "download" {
        let folder =
            Url::parse("https://lixstream.com/s/abcdefgh?p=4&f=01234567890123456789012345678901")
                .unwrap();
        assert_eq!(
            File::resolve(&folder, &cancel).err(),
            Some(Error::Unsupported)
        );
    }
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(&format!("https://{raw}")).unwrap();
        let result = File::check(&url, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{site}");
            continue;
        }
        let info = result.unwrap_or_else(|e| panic!("{site}: {e}"));
        assert_eq!(info.name, name, "{site}");
        match site {
            "novelcool.com" => assert_eq!(info.id, "novelcool://book/9/chapter/11/page/2"),
            "stackstorage.com" => assert_eq!(info.id, "stackstorage://file/17"),
            "idrive.com" => assert_eq!(info.id, "idrive.com://shareid/abc/path//drive.bin"),
            _ => (),
        }
        let resolved = File::resolve(&url, &cancel);
        let blocked = match site {
            "upload.city" | "uploadcafe.com" | "zerofs.link" => Some(Error::CaptchaRequired),
            "wrzuta.net" => Some(Error::AccountRequired),
            "vidsonic.net" | "streamup.ws" => Some(Error::Unsupported),
            _ => None,
        };
        if blocked.is_some() {
            assert_eq!(resolved.err(), blocked, "{site}");
            continue;
        }
        let f = resolved.unwrap_or_else(|e| panic!("{site}: {e}"));
        assert_eq!(f.name(), name);
        assert_eq!(f.id(), info.id);
        assert_eq!(f.max_chunks(20), info.max_chunks.min(20));
        assert_eq!(f.resumable(), site != "idrive.com");
        let mut out = Vec::new();
        f.get(&client, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(out, b"DATA", "{site}");
        if site == "vizey.co" {
            let mut headers = HeaderMap::new();
            headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
            let mut partial = f.get(&client, &headers).unwrap();
            assert_eq!(partial.status(), 206);
            out.clear();
            partial.body_mut().read_to_end(&mut out).unwrap();
            assert_eq!(out, b"AT");
        }
    }
}
#[test]
fn limits_and_cancel() {
    for (body, error) in [
        (
            "You cannot download until 3&nbsp;minutes from now",
            delay(180),
        ),
        ("1 Min 4 Seconds", delay(64)),
        ("cf-turnstile", Error::CaptchaRequired),
        ("premium-only", Error::AccountRequired),
        ("name=\"pwd\"", Error::Restricted),
    ] {
        assert_eq!(web::restrictions(body), Err(error));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        check(&Url::parse("https://filestore.to/?d=ABC").unwrap(), &cancel),
        Err(Error::Cancelled)
    );
}

#[test]
fn unsafe_targets_and_payloads() {
    let site = "vizey.co";
    for bad in [
        "http://vizey.co/data",
        "https://vizey.co.evil.test/a",
        "https://filestore.to/a",
        "https://localhost/a",
        "https://user@vizey.co/a",
        "https://vizey.co:8080/a",
    ] {
        assert_eq!(
            checked(site, &Url::parse(bad).unwrap()),
            Err(Error::InvalidUrl)
        );
    }
    for bad in [
        "https://cdn.vizey.co/master.m3u8?token=1",
        "https://vizey.co/stream.mpd",
    ] {
        assert_eq!(
            checked(site, &Url::parse(bad).unwrap()),
            Err(Error::Unsupported)
        );
    }
    for (mime, body, error) in [
        ("text/html", "<h1>premium only</h1>", Error::AccountRequired),
        (
            "application/octet-stream",
            "<!doctype html><html>",
            Error::Protocol,
        ),
        ("video/mp4", "#EXTM3U\n", Error::Unsupported),
        ("application/dash+xml", "<MPD>", Error::Unsupported),
        ("application/json", "{}", Error::Protocol),
    ] {
        let mut r = Response::new(Box::new(io::Cursor::new(body.as_bytes())));
        r.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
        assert_eq!(web::media_response(site, r).err(), Some(error));
    }
}
