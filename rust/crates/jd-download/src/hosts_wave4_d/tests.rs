use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    thread,
};

const CASES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "turbostream.tv/download_page.php?video_id=ABC",
        "streamflash.sx/watch.php?v=ABC",
        "streamflash.sx",
        "ABC",
        "Clip.mp4",
    ),
    (
        "de.eroprofile.com/p/videos/view/foo",
        "www.eroprofile.com/m/videos/view/foo",
        "eroprofile.com",
        "foo",
        "Clip.mp4",
    ),
    (
        "f2h.nana42.co.il/he/abc",
        "f2h.io/he/abc",
        "f2h.io",
        "he/abc",
        "File.zip",
    ),
    (
        "fyptt.to/71/test-clip/",
        "fyptt.to/71/test-clip/",
        "fyptt.to",
        "71",
        "test clip.mp4",
    ),
    (
        "cdn.loadvid.com/videos/play/abcdefghijklmnop",
        "cdn.loadvid.com/videos/play/abcdefghijklmnop",
        "loadvid.com",
        "abcdefghijklmnop",
        "Clip.mp4",
    ),
    (
        "download.ru/files/a1234567",
        "download.ru/files/a1234567",
        "download.ru",
        "a1234567",
        "File.zip",
    ),
    (
        "imdb.com/videoplayer/vi123",
        "www.imdb.com/video/screenplay/vi123",
        "imdb.com",
        "123",
        "123_Clip.mp4",
    ),
    (
        "definebabes.com/video/abcd/test/",
        "definebabes.com/video/abcd/test/",
        "definebabe.com",
        "abcd",
        "Clip.mp4",
    ),
    (
        "uploadg.com/drive/s/123456789012345678901234567890",
        "uploadg.com/drive/s/123456789012345678901234567890",
        "uploadg.com",
        "123456789012345678901234567890",
        "File.zip",
    ),
    ("vids.st/e/9", "vids.st/v/9", "vids.st", "9", "Clip.mp4"),
    (
        "megaup.live/download/abcdefghijklmnopqrstuvwxyz",
        "megaup.live/download/abcdefghijklmnopqrstuvwxyz",
        "megaup.cc",
        "abcdefghijklmnopqrstuvwxyz",
        "Clip.mp4",
    ),
    (
        "fastshare.cz/42/test",
        "fastshare.cz/42/test",
        "fastshare.cloud",
        "42",
        "File.zip",
    ),
    (
        "swiftuploads.com/s1/file",
        "swiftuploads.com/s1/file",
        "swiftuploads.com",
        "s1",
        "File.zip",
    ),
    (
        "zapupload.top/en/z1/file",
        "zapupload.top/en/z1/file",
        "zapupload.top",
        "z1",
        "File.zip",
    ),
    (
        "365file.net/0123456789",
        "omfo.space/0123456789",
        "omfo.space",
        "0123456789",
        "File.zip",
    ),
    (
        "fantasymassagedecryptedmembers.fantasymassage.com/a.zip",
        "members.fantasymassage.com/a.zip",
        "fantasymassage.com",
        "a.zip",
        "",
    ),
    (
        "imdb.com/title/tt12/mediaviewer/rm45",
        "imdb.com/title/tt12/mediaviewer/rm45",
        "imdb.com",
        "45",
        "45_Test.jpg",
    ),
    (
        "eroprofile.com/m/photos/view/pic",
        "www.eroprofile.com/m/photos/view/pic",
        "eroprofile.com",
        "pic",
        "pic.jpg",
    ),
];

#[test]
fn urls() {
    assert_eq!(
        ALL_DOMAINS.len(),
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
    );
    for &(input, target, site, id, _) in CASES {
        let raw = format!("http://{input}");
        assert!(is_file(&raw), "{raw}");
        assert_eq!(site_host(&raw), Some(site));
        let scheme = if site == "fantasymassage.com" {
            "http"
        } else {
            "https"
        };
        assert_eq!(canonical(&raw), Ok(format!("{scheme}://{target}")));
        let key = if site == "fantasymassage.com" {
            format!("http://{target}")
        } else {
            format!("{site}://{id}")
        };
        assert_eq!(link_id(&raw), Ok(key));
        for malicious in [
            format!("http://name@{input}"),
            format!("ftp://{input}"),
            format!("https://evil.invalid.{input}"),
        ] {
            assert!(!is_file(&malicious), "{malicious}");
        }
    }
    for raw in [
        "https://loadvid.com/videos/play/abcdefghijklmnop",
        "https://vids.st/e/x",
        "https://megaup.cc/download/test",
        "https://f2h.io.evil.org/abc",
        "http://fantasymassage.com/a.zip",
        "https://download.ru/files/123456789",
    ] {
        assert!(!is_file(raw));
    }
}

fn route(path: &str) -> &'static str {
    match path {
        "/watch.php?v=ABC" => "<h5>Clip</h5>const videoId = 7",
        "/m/videos/view/foo" => "<title>Clip - EroProfile</title><source src='/bytes.mp4'>",
        "/m/photos/view/pic" => "<img class='photoPlayer' src='/bytes.jpg'>",
        "/he/abc" => {
            r#"<div class="fa fa-download" itemprop="name">File.zip</div><form method="post" action="/thanks/x"><input name="k" value="ok"></form>"#
        }
        "/thanks/x" => r#""/files/abc|File.zip""#,
        "/71/test-clip/" => r#"<iframe data-src-no-ap="/embed?fileid=x">"#,
        "/embed?fileid=x" => "player.setup({file: '/bytes.mp4'})",
        "/videos/play/abcdefghijklmnop" => {
            r#"<meta property="og:title" content="Clip.mp4">const newUrl = 'https://cdn.loadvid.com/bytes.mp4'"#
        }
        "/videos/play/zzzzzzzzzzzzzzz" => "const newUrl = 'https://cdn.loadvid.com/x.m3u8'",
        "/files/a1234567.json" => {
            r#"{"object":{"name":"File.zip","size":4,"is_dir":false,"secure_url":"/payload","inline":true}}"#
        }
        "/video/screenplay/vi123" => {
            r#"<title>Clip</title><script id="__NEXT_DATA__">{"props":{"pageProps":{"videoPlaybackData":{"video":{"playbackURLs":[{"videoMimeType":"MP4","url":"/bytes.mp4"}]}}}}}</script>"#
        }
        "/title/tt12/mediaviewer/rm45" => {
            r#"<script id="__NEXT_DATA__">{"props":[{"id":"rm45","titles":[{"titleText":{"text":"Test"}}],"url":"/bytes.jpg"}]}</script>"#
        }
        "/video/abcd/test/" => {
            r#"<div id="sp"><b>Clip</b>video_id=23 /player/get_video.php?q=1080p"#
        }
        "/drive/s/123456789012345678901234567890" => {
            r#"window.bootstrapData = {"loaders":{"shareableLinkPage":{"link":{"entry":{"name":"File.zip","file_size":4}}}},"settings":{"ads":{"turnstile_site_key":"test"}}};"#
        }
        "/v/9" => {
            r#"const playerConfig = {"videoName":"Clip.mp4","videoUrl":"/hls.m3u8"}; <a class="btn download-video-btn" href="/bytes.mp4">"#
        }
        "/v/10" => "This video does not exist or has been removed",
        "/v/11" => "<span class='g-recaptcha'>",
        "/v/12" => "Please wait 12 seconds",
        "/v/13" => "<a class='btn download-video-btn' href='/redirect'>",
        "/v/14" => "<a class='btn download-video-btn' href='/bad'>",
        "/v/15" => "<a class='btn download-video-btn' href='https://download.ru/bytes.mp4'>",
        "/v/16" => "premium only",
        "/download/abcdefghijklmnopqrstuvwxyz" => {
            r#"Filename: <span>Clip.mp4</span> Filesize: <span>1 B</span> data-url="small" Filesize: <span>4 B</span> data-url="large""#
        }
        "/dl/large/check" => "ok",
        "/42/test" => r#"<h1 title="File.zip">"https://dl.fastshare.cz/download.php?f=x""#,
        "/s1/file" | "/en/z1/file" | "/0123456789" => {
            r#"<span class="text-break h3">File.zip</span><span>(4 B)</span><form method="post" action="/step"><input name="method" value="free"></form>"#
        }
        "/step" => {
            r#"<form id="down_2Form" method="post" action="/finish"><input name="key" value="ok"></form>"#
        }
        "/finish" => r#"<meta name="csrf-token" content="token">"#,
        s if s.ends_with("/file/generate") => r#"{"download_link":"/bytes.mp4"}"#,
        _ => "",
    }
}

fn serve(mut socket: TcpStream) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or_default();
    let mut headers = String::new();
    loop {
        let mut s = String::new();
        if reader.read_line(&mut s)? == 0 || s == "\r\n" {
            break;
        }
        headers.push_str(&s.to_ascii_lowercase());
    }
    let len = first(rx!(r"content-length: (\d+)"), &headers)
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let valid = match path {
        "/step" => data == b"method=free",
        "/finish" => data == b"key=ok",
        "/thanks/x" => data == b"k=ok",
        s if s.ends_with("/file/generate") => {
            line.starts_with("POST ") && data == b"_token=token" && headers.contains("rqf=")
        }
        _ => true,
    };
    let (status, mime, body) = match path {
        "/redirect" => (
            "302 Found\r\nLocation: https://example.invalid/x",
            "text/html",
            "",
        ),
        "/bad" => ("200 OK", "application/octet-stream", "<html>error"),
        "/bytes.mp4"
        | "/bytes.jpg"
        | "/files/abc|File.zip"
        | "/stream.php?id=7&type=video"
        | "/player/get_video.php?q=1080p"
        | "/payload?inline=true"
        | "/dl/large/download"
        | "/download.php?f=x" => ("200 OK", "application/octet-stream", "data"),
        _ if valid && !route(path).is_empty() => ("200 OK", "text/html", route(path)),
        _ => ("404 Not Found", "text/html", "missing"),
    };
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn loopback() -> io::Result<()> {
    if std::env::var_os("JD_WAVE4_D_TEST_CHILD").is_some() {
        return exercise();
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let server = thread::spawn(move || {
        for incoming in listener.incoming() {
            let Ok(socket) = incoming else { break };
            let mut byte = [0];
            if socket.peek(&mut byte).ok() == Some(0) {
                break;
            }
            let _ = serve(socket);
        }
    });
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", "hosts_wave4_d::tests::loopback", "--nocapture"])
        .env("JD_WAVE4_D_TEST_CHILD", "1")
        .env(LOOPBACK_VAR, addr.port().to_string())
        .status()?;
    drop(TcpStream::connect(addr)?);
    server.join().unwrap();
    assert!(status.success());
    Ok(())
}

fn exercise() -> io::Result<()> {
    let cancel = CancelToken::default();
    let client = Client::new()?;
    assert!(
        std::env::var(LOOPBACK_VAR)
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .is_some_and(|p| p != 0)
    );
    offline(&cancel);
    for &(input, _, site, _, name) in CASES {
        let url = Url::parse(&format!("https://{input}")).unwrap();
        let info = check(&url, &cancel);
        if site == "fantasymassage.com" {
            assert_eq!(info, Err(Error::AccountRequired));
            assert_eq!(
                File::resolve(&url, &cancel).err(),
                Some(Error::AccountRequired)
            );
            continue;
        }
        assert_eq!(info.as_ref().map(|i| i.name.as_str()), Ok(name), "{input}");
        let resolved = File::resolve(&url, &cancel);
        if site == "uploadg.com" {
            assert_eq!(resolved.err(), Some(Error::CaptchaRequired));
            continue;
        }
        assert!(resolved.is_ok(), "{input} {:?}", resolved.as_ref().err());
        let file = resolved.unwrap();
        let info = info.unwrap();
        assert_eq!(file.name(), info.name);
        assert_eq!(file.id(), info.id);
        assert_eq!(file.max_chunks(usize::MAX), info.max_chunks);
        assert_eq!(file.resumable(), info.resumable);
        if matches!(
            site,
            "eroprofile.com"
                | "fyptt.to"
                | "imdb.com"
                | "definebabe.com"
                | "megaup.cc"
                | "download.ru"
        ) {
            assert_eq!(info.size, Some(4));
        }
        let mut bytes = Vec::new();
        file.get(&client, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data", "{input}");
    }
    for (id, error) in [
        (8, Error::NotFound),
        (10, Error::NotFound),
        (11, Error::CaptchaRequired),
        (12, delay(12)),
        (15, Error::InvalidUrl),
        (16, Error::AccountRequired),
    ] {
        let u = Url::parse(&format!("https://vids.st/e/{id}")).unwrap();
        assert_eq!(File::resolve(&u, &cancel).err(), Some(error));
    }
    for id in [13, 14] {
        let u = Url::parse(&format!("https://vids.st/e/{id}")).unwrap();
        assert!(
            File::open(&u, &cancel)
                .unwrap()
                .get(&client, &HeaderMap::new())
                .is_err()
        );
    }
    let hls = Url::parse("https://cdn.loadvid.com/videos/play/zzzzzzzzzzzzzzz").unwrap();
    assert_eq!(File::resolve(&hls, &cancel).err(), Some(Error::Unsupported));
    cancel.cancel();
    assert_eq!(File::check(&hls, &cancel), Err(Error::Cancelled));
    Ok(())
}

fn offline(cancel: &CancelToken) {
    for raw in [
        "streamflash.sx/watch.php?id=missing",
        "eroprofile.com/p/photos/view/missing",
        "f2h.io/missing",
        "fyptt.to/123/missing/",
        "cdn.loadvid.com/videos/play/abcdefghijklmn0",
        "download.ru/files/missing0",
        "imdb.com/video/vi678",
        "definefetish.com/video/42/missing/",
        "uploadg.com/drive/s/000000000000000000000000000000",
        "vids.st/e/777",
        "megaup.cc/download/00000000000000000000000000",
        "fastshare.cloud/777",
        "uploadzap.com/missing/file",
        "zapupload.top/missing/file",
        "365file.me/1234567890",
    ] {
        let url = Url::parse(&format!("https://{raw}")).unwrap();
        assert_eq!(File::check(&url, cancel), Err(Error::NotFound), "{raw}");
        assert_eq!(
            File::resolve(&url, cancel).err(),
            Some(Error::NotFound),
            "{raw}"
        );
    }
}
