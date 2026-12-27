use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str)] = &[
    (
        "https://app.pluralsight.com/course-player?clipId=a-b",
        "pluralsight.com",
        "a-b.mp4",
    ),
    ("https://www.pornhub.com/photo/2", "pornhub.com", "2.jpg"),
    (
        "https://www.pornhub.com/gif/31",
        "pornhub.com",
        "Demo_31.webm",
    ),
    (
        "https://pornozavr.net/video-4-blue-sky.html",
        "pornozavr.net",
        "blue sky.mp4",
    ),
    (
        "https://www.redgifs.com/watch/Blue",
        "redgifs.com",
        "Example - Blue.mp4",
    ),
    (
        "https://romhustler.net/rom/test/game",
        "romhustler.org",
        "Game_1_demo.zip",
    ),
    (
        "https://de.spankbang.party/7/video/film?quality=720p",
        "spankbang.com",
        "Clip_720p.mp4",
    ),
    (
        "https://www.srf.ch/play/tv/test?urn=urn:srf:video:a1",
        "srf.ch",
        "2020-01-01_SRF_News_720.mp4",
    ),
    (
        "https://stileproject.com/embed/12",
        "stileproject.com",
        "blue sky.mp4",
    ),
    (
        "https://pornrabbit.com/videos/12/blue-sky/",
        "pornrabbit.com",
        "blue sky.mp4",
    ),
    (
        "https://swisstransfer.com/d/abc",
        "swisstransfer.com",
        "Notes.txt",
    ),
    (
        "https://swisstransfer.com/d/zip",
        "swisstransfer.com",
        "swisstransfer_folder.zip",
    ),
    (
        "https://swisstransfer.com/dl/xyz",
        "swisstransfer.com",
        "New.txt",
    ),
    (
        "https://site-ma.brazzers.com/trailer/55",
        "brazzers.com",
        "Preview.mp4",
    ),
    (
        "https://spankbang.com/abc/embed/",
        "spankbang.com",
        "abc_480p.mp4",
    ),
];
const GATED: &[(&str, &str)] = &[
    (
        "https://pornbox.com/application/watch-page/3",
        "pornbox.com",
    ),
    ("https://site-ma.brazzer.com/scene/55/test", "brazzers.com"),
    (
        "https://www.save.tv/STV/M/obj/archive/VideoArchiveDetails.cfm?TelecastId=22",
        "save.tv",
    ),
    ("https://streamrecorder.io/clip/hello", "streamrecorder.io"),
    (
        "https://streamrecorder.io/userrecordings/recording/1",
        "streamrecorder.io",
    ),
    (
        "https://suicidegirls.com/videos/14/test/",
        "suicidegirls.com",
    ),
    ("https://dubox.com/s/X15", "terabox.com"),
];
#[test]
fn routing() -> Test {
    let unique = ALL_DOMAINS.iter().collect::<std::collections::HashSet<_>>();
    assert_eq!(unique.len(), ALL_DOMAINS.len());
    assert_eq!(unique.len(), 104);
    for d in unique {
        assert_eq!(d.to_ascii_lowercase(), *d);
        assert!(!d.contains("decrypted"));
    }
    for (raw, site) in CASES
        .iter()
        .map(|&(raw, s, _)| (raw, s))
        .chain(GATED.iter().copied())
        .chain([
            ("https://ronemo.net/video/ab/test", "ronemo.com"),
            (
                "https://tvnow.at/serien/film/staffel-1/episode-2",
                "tvnow.de",
            ),
            ("https://www.pornportal.com/video/234", "pornportal.com"),
            ("https://rts.ch/audio/sound?id=ab-c", "rts.ch"),
            (
                "https://terabox.app/sharing/link?surl=X&fsid=44",
                "terabox.com",
            ),
        ])
    {
        assert_eq!(site_host(raw), Some(site), "{raw}");
        assert_eq!(canonical(&format!("{raw}#part"))?, raw);
        assert_eq!(link_id(raw)?, link_id(&canonical(raw)?)?);
    }
    assert_eq!(
        canonical("http://v3.gifdeliverynetwork.com/watch/Blue?x=5")?,
        CASES[4].0
    );
    assert_eq!(canonical("http://www.pornhub.com/embedgif/31")?, CASES[2].0);
    assert_eq!(canonical("http://dl.save.tv/12_22_sample")?, GATED[2].0);
    assert_eq!(
        link_id("https://ronemo.net/video/ab/title")?,
        "ronemo.com://ab"
    );
    assert_eq!(
        link_id("https://stileproject.com/video/name-12.html")?,
        link_id(CASES[8].0)?
    );
    assert_eq!(
        link_id("https://terabox.app/sharing/link?surl=X&fsid=44")?,
        "terabox.com://44"
    );
    for raw in [
        "https://redgifs.com.evil.test/watch/aa",
        "https://user@redgifs.com/watch/aa",
        "ftp://redgifs.com/watch/aa",
        "https://redgifs.com:9090/watch/aa",
        "https://pornhubdecrypted/123",
        "https://pornhub.com/view_video.php?viewkey=abc",
        "https://swisstransfer.com/d/abc/extra",
        "https://tvnow.de/serien/name/staffel-1",
        "https://streamrecorder.io/userrecordings",
        "https://spankbang.com/a/playlist/film",
        "https://site-ma.romhustler.org/rom/x/y",
        "https://stileproject.com/videos/123",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/abc/embed/" => {
            return (
                "200 OK\r\nSet-Cookie: sb_csrf_session=example; Path=/",
                r#"data-streamkey="sample""#,
            );
        }
        "/api/videos/stream"
            if h.contains("x-csrftoken: example")
                && h.contains("id=sample&sb_csrf_session=example") =>
        {
            r#"{"480p":["/data.mp4"]}"#
        }
        "/photo/10" => return ("429 Busy", ""),
        "/login" => r#"window.__JUAN.rawInstance = {"jwt":"example"};"#,
        "/v2/releases/55" if h.contains("instance: example") => {
            r#"{"result":{"title":"Preview","videos":{"mediabook":{"files":[{"format":"720p","sizeBytes":4,"urls":{"download":"https://cdn.brazzers.com/data.mp4?filename=Preview.mp4"}}]}}}}"#
        }
        "/data.mp4?filename=Preview.mp4" if !h.contains("instance:") => "data",
        "/video/clips/v3/viewclip"
            if h.contains("x-team: video-services") && h.contains("1280x720") =>
        {
            r#"{"error":{"message":"1280x720.mp4 encoding not found"}}"#
        }
        "/video/clips/v3/viewclip" if h.contains("1024x768") => {
            r#"{"urls":[{"url":"https://cdn.pluralsight.com/data.mp4"}]}"#
        }
        "/photo/2" => {
            r#"<div id="photoImageSection"><img src="https://i.phncdn.com/data.jpg"></div>"#
        }
        "/gif/31" => r#"data-gif-title="Demo" data-gif="/31.gif" data-webm="/data31.webm""#,
        "/video-4-blue-sky.html" => r#"<meta property="og:video:url" content="/data.mp4">"#,
        "/v2/auth/temporary" => r#"{"token":"temporary"}"#,
        "/v2/gifs/Blue?views=yes&users=yes&niches=yes"
            if h.contains("authorization: bearer temporary") =>
        {
            r#"{"gif":{"id":"Blue","userName":"Example","urls":{"hd":"https://media.redgifs.com/data.mp4","sd":"/missing"}}}"#
        }
        "/rom/test/game" => r#"<h1 itemprop="name">Game</h1><a href="/roms/download/guest/42">"#,
        "/roms/download/guest/42" => {
            r#"<a href="https://dl.romhustler.org/files/guest/game">demo.zip - (4 B)</a>"#
        }
        "/7/video/film?quality=720p" => {
            r#"<h1 title="Clip">var stream_data = {"1080p":"/missing","720p":["/data.mp4"]}"#
        }
        "/integrationlayer/2.0/mediaComposition/byUrn/urn:srf:video:a1.json?onlyChapters=false&vector=portalplay" => {
            r#"{"chapterList":[{"date":"2020-01-01T00:00:00Z","vendor":"SRF","title":"News","podcastHdUrl":"https://cdn.srgssr.ch/data.mp4"}]}"#
        }
        "/embed/12" => r#"<a href="/video/blue-sky-12.html">"#,
        "/video/blue-sky-12.html" => r#"<source src="/data.mp4" type='video/mp4'>"#,
        "/videos/12/blue-sky/" => "var desktopFile = '/data.mp4'",
        "/api/links/abc" => {
            r#"{"data":{"downloadCounterCredit":2,"downloadHost":"dl.swisstransfer.com","container":{"files":[{"UUID":"f","fileName":"Notes.txt","fileSizeInBytes":4}]}}}"#
        }
        "/api/links/zip" => {
            r#"{"data":{"downloadCounterCredit":1,"downloadHost":"dl.swisstransfer.com","containerUUID":"folder","container":{"sizeUploaded":4,"files":[{},{}]}}}"#
        }
        "/dl/xyz" => {
            r#"<script data-page="app">{"props":{"transfer":{"files":[{"path":"dir/New.txt","id":"y","size":4}]}}}</script>"#
        }
        "/api/1/links/xyz/files/y" => {
            r#"{"result":"success","data":{"url":"https://dl.swisstransfer.com/data.txt"}}"#
        }
        "/api/video/load-video-info?idVideo=ab" => {
            r#"{"data":{"name":"A &amp; B"},"link":"https://ronemo.com/list.m3u8"}"#
        }
        "/videos/14/test/" => r#"<h2 class="title">SuicideGirls: Example</h2>"#,
        "/api/links/gone" => r#"{"data":{"type":"expired"}}"#,
        "/api/links/locked" => r#"{"data":{"type":"need_password"}}"#,
        "/api/links/limit" => r#"{"data":{"downloadCounterCredit":0}}"#,
        "/photo/4" => "profile/private-lock.png",
        "/photo/5" => "g-recaptcha",
        "/photo/6" => return ("429 Busy\r\nRetry-After: 12", ""),
        "/photo/7" => r#"name="twitter:image:src" content="https://evil.test/x.jpg""#,
        "/photo/8" => r#"name="twitter:image:src" content="/stream.m3u8""#,
        "/photo/9" => r#"name="twitter:image:src" content="/redirect""#,
        "/redirect" => return ("302 Found\r\nLocation: https://evil.test/x.jpg", ""),
        "/data.mp4"
        | "/data.jpg"
        | "/data31.webm"
        | "/files/guest/game"
        | "/api/download/abc/f"
        | "/api/download/zip"
        | "/data.txt"
            if !h.contains("authorization:") =>
        {
            "data"
        }
        _ => return ("404 Missing", ""),
    };
    ("200 OK", body)
}
fn serve(mut socket: TcpStream, offline: bool) -> io::Result<()> {
    let mut reader = BufReader::new(&socket);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let path = line.split_whitespace().nth(1).unwrap_or_default();
    let mut h = String::new();
    loop {
        let mut row = String::new();
        if reader.read_line(&mut row)? == 0 || row == "\r\n" {
            break;
        }
        h.push_str(&row.to_ascii_lowercase());
    }
    if line.starts_with("POST ") {
        let n = first(rx!(r"content-length: ([0-9]+)"), &h)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut bytes = vec![0; n];
        reader.read_exact(&mut bytes)?;
        h.push_str(&String::from_utf8_lossy(&bytes));
    }
    let (mut code, mut body) = if offline {
        ("404 Missing", "")
    } else {
        fixture(path, &h)
    };
    if body == "data" && h.contains("range: bytes=1-2") {
        code = "206 Partial Content\r\nContent-Range: bytes 1-2/4";
        body = "at";
    }
    let mime = if matches!(body, "data" | "at") {
        "application/octet-stream"
    } else {
        "text/html"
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
            .args(["--exact", "hosts_wave9_e::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W9E_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W9E_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name) in CASES {
        let url = Url::parse(raw)?;
        if mode == "offline" {
            assert_eq!(check(&url, &cancel), Err(Error::NotFound), "{raw}");
            assert_eq!(open(&url, &cancel).err(), Some(Error::NotFound), "{raw}");
            continue;
        }
        let result = info(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.site, site);
        assert_eq!(meta.name, name, "{raw}");
        assert_eq!(meta.canonical, raw);
        assert_eq!(meta.id, link_id(raw)?);
        if !matches!(site, "redgifs.com" | "srf.ch" | "pluralsight.com") {
            assert_eq!(meta.size, Some(4), "{raw}");
        }
        let file = open(&url, &cancel)?;
        let resume = !matches!(name, "2.jpg" | "swisstransfer_folder.zip");
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(500),
            if resume && !matches!(site, "redgifs.com" | "romhustler.org" | "pluralsight.com") {
                MAX_CHUNKS
            } else {
                1
            }
        );
        assert_eq!(file.id(), meta.id);
        assert_eq!(file.name(), meta.name);
        let mut data = Vec::new();
        download(&url, &cancel)?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let response = open_range(&file, &headers)?;
        assert_eq!(response.status().as_u16(), if resume { 206 } else { 200 });
        data.clear();
        response.into_body().read_to_end(&mut data)?;
        let expected: &[u8] = if resume { b"at" } else { b"data" };
        assert_eq!(data, expected);
    }
    if mode == "online" {
        restrictions(&cancel)?;
    }
    Ok(())
}
fn restrictions(cancel: &CancelToken) -> Test {
    for &(raw, _) in GATED {
        assert_eq!(
            open(&Url::parse(raw)?, cancel).err(),
            Some(Error::AccountRequired),
            "{raw}"
        );
    }
    for (raw, e) in [
        ("swisstransfer.com/d/gone", Error::NotFound),
        ("swisstransfer.com/d/locked", Error::Restricted),
        ("swisstransfer.com/d/limit", Error::NotFound),
        ("pornhub.com/photo/10", Error::RateLimited(None)),
        ("pornhub.com/photo/4", Error::Restricted),
        ("pornhub.com/photo/5", Error::CaptchaRequired),
        ("pornhub.com/photo/6", wait(12)),
        ("pornhub.com/photo/7", Error::InvalidUrl),
        ("pornhub.com/photo/8", Error::Unsupported),
        ("ronemo.net/video/ab/test", Error::Unsupported),
        ("tvnow.de/filme/test", Error::Unsupported),
    ] {
        assert_eq!(
            open(&Url::parse(&format!("https://{raw}"))?, cancel).err(),
            Some(e),
            "{raw}"
        );
    }
    assert_eq!(
        download(&Url::parse("https://pornhub.com/photo/9")?, cancel).err(),
        Some(Error::InvalidUrl)
    );
    assert_eq!(
        check(&Url::parse("https://ronemo.com/video/ab")?, cancel)?.name,
        "A & B.mp4"
    );
    assert_eq!(
        check(
            &Url::parse("https://suicidegirls.com/videos/14/test/")?,
            cancel
        )?
        .name,
        "Example.mp4"
    );
    let u = Url::parse(CASES[0].0)?;
    let file = open(&u, cancel)?;
    cancel.cancel();
    assert_eq!(check(&u, cancel), Err(Error::Cancelled));
    assert_eq!(
        open_range(&file, &HeaderMap::new()).err(),
        Some(Error::Cancelled)
    );
    Ok(())
}
