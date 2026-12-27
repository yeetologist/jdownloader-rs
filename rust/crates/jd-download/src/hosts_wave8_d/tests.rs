use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://gfile.ro/?do=fD&fI=0123456789abcdef0123456789abcdef",
        "gfile.ro",
        "gfile.ro://0123456789abcdef0123456789abcdef",
        "note.txt",
    ),
    (
        "https://videopress.com/embed/A2",
        "videopress.com",
        "videopress.com://A2",
        "Film & Co.flv",
    ),
    (
        "https://youramateurporn.com/embed/3",
        "youramateurporn.com",
        "youramateurporn.com://3",
        "Sample.mp4",
    ),
    (
        "https://news.rtl.de/cms/story.html",
        "rtl.de",
        "https://news.rtl.de/cms/story.html",
        "News - Day.mp4",
    ),
    (
        "https://filesonic.me/download.php?id=0123456789abcdef01234",
        "filesonic.me",
        "filesonic.me://0123456789abcdef01234",
        "doc.zip",
    ),
    (
        "https://anonym.ninja/download/ABC",
        "anonym.ninja",
        "anonym.ninja://ABC",
        "image.png",
    ),
    (
        "https://vivud.com/video/7/",
        "vivud.com",
        "https://vivud.com/video/7/",
        "Best.mp4",
    ),
    (
        "http://pandora.tv/my.abcd/8",
        "pandora.tv",
        "8",
        "Hello.flv",
    ),
    (
        "http://video.google.de/videoplay?docid=-9",
        "video.google.com",
        "http://video.google.com/videoplay?docid=-9",
        "Demo.flv",
    ),
    (
        "https://r1.googlevideo.com/videoplayback?id=abc&itag=22",
        "video.google.com",
        "https://r1.googlevideo.com/videoplayback?id=abc&itag=22",
        "contentongoogle_abc_22.mp4",
    ),
    (
        "https://jizzbunker.com/de/11/a-test.html",
        "jizzbunker.com",
        "jizzbunker.com://11",
        "a test.mp4",
    ),
    (
        "https://en.luxuretv.com/videos/clip-12.html",
        "luxuretv.com",
        "luxuretv.com://12",
        "Source.mp4",
    ),
    (
        "https://homemoviestube.com/videos/13/other.html",
        "homemoviestube.com",
        "homemoviestube.com://13",
        "other.mp4",
    ),
    (
        "http://rghost.ru/abc.view",
        "rghost.net",
        "rghost.net:///abc",
        "example.zip",
    ),
    (
        "https://boyztube.com/en/watch/test-one.html",
        "boyztube.com",
        "boyztube.com://test-one",
        "test one.mp4",
    ),
    (
        "https://www.boxca.com/abcdefghijkl/example/",
        "boxca.com",
        "boxca.com://abcdefghijkl",
        "my doc.txt",
    ),
    (
        "https://ironfiles.net/file/download/id/16/key/ab",
        "ironfiles.net",
        "16/key/ab",
        "file.bin",
    ),
    (
        "https://www.vox.de/news.html",
        "vox.de",
        "https://www.vox.de/news.html",
        "Voices.mp4",
    ),
    (
        "https://www.kochbar.de/meal.html",
        "kochbar.de",
        "https://www.kochbar.de/meal.html",
        "Meal.mp4",
    ),
];
#[test]
fn identity() -> Test {
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(link_id(raw)?, id);
        let canonical = canonical(raw)?;
        assert!(canonical.starts_with("https://"));
        assert_eq!(super::canonical(&canonical)?, canonical);
    }
    for site in ["frauenzimmer.de", "vip.de", "wetter.de", "sport.de"] {
        assert_eq!(
            site_host(&format!("https://www.{site}/cms/page.html")),
            Some(site)
        );
    }
    for (raw, expected) in [
        ("http://rgho.st/file/foo.zip", "https://rghost.net/file"),
        (
            "http://a.rghost.ru/private/A1/0123456789abcdef0123456789abcdef/file.zip",
            "https://rghost.net/private/A1/0123456789abcdef0123456789abcdef",
        ),
        (
            "http://video.google.de/googleplayer.swf?autoplay=1&fs=true&fs=true&docId=-9",
            "https://video.google.com/videoplay?docid=-9",
        ),
        (
            "http://pandora.tv/my.abcd/8",
            "https://en.channel.pandora.tv/channel/video.ptv?ch_userid=abcd&prgid=8&ref=cate",
        ),
    ] {
        assert_eq!(canonical(raw)?, expected);
    }
    for path in [
        "r1.drive.google.com/videoplayback?x=1",
        "lh3.googleusercontent.com/path.jpg",
    ] {
        assert_eq!(
            site_host(&format!("https://{path}")),
            Some("video.google.com")
        );
    }
    assert_eq!(
        link_id("https://youramateurporn.com/video/title-3.html")?,
        CASES[2].2
    );
    for bad in [
        "ftp://videopress.com/v/abc",
        "https://anonym.ninja:80/download/1",
        "https://evil@rghost.net/x",
        "https://translate.googleusercontent.com/file",
        "https://vipissy.com/updates/video-test/",
        "https://bad.vox.de/a.html",
        "https://x.y.rtl.de/a.html",
        "https://boxca.com/short",
        "https://gfile.ro/?do=fD&fI=abc",
        "https://rghost.net.invalid/path",
        "https://filesonic.me/download.php?id=1",
        "https://vivud.com/video/7",
        "https://jizzbunker.com/xx/test.html",
        "https://videopress.com/v/A/test",
        "https://ironfiles.net/file/download/id/a",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str, post: &[u8], headers: &str) -> &'static str {
    match path {
        "/?do=fD&fI=0123456789abcdef0123456789abcdef" => {
            r#"0123456789abcdef0123456789abcdef '1');">note.txt</a>"https://cdn.gfile.ro/file.php?x=1""#
        }
        "/rest/v1.1/videos/A2" => {
            r#"{"title":"Film &amp; Co","original":"https://videos.files.wordpress.com/data.flv"}"#
        }
        "/video/dummy-3.html" => {
            r#"<meta property="og:title" content="Sample"><source src="https://cdn.youramateurporn.com/data" type='video/mp4'>"#
        }
        "/cms/story.html" => {
            r#"<div data-player-layer-cfg='{"headline1":"News","headline2":"Day","mp4url":"https://rtl.de/data.mp4"}'>"#
        }
        "/news.html" => r#"onclick="Playerlayer.open({id:'2',time: 10})""#,
        "/video/playerlayer/show/format/html/id/2/time/10"
            if headers.contains("xmlhttprequest") =>
        {
            r#"{"headline1":"Voices","mp4url":"/data"}"#
        }
        "/meal.html" => "kbvideo:2 playlist:'top'",
        "/video/playerlayer/show/format/html/contensobject/0/kbvideo/2/start/00:00:00:00/farbwelt//playlist/top/modul/" => {
            r#"{"headline2":"Meal","mp4url":"/data"}"#
        }
        "/download.php?id=0123456789abcdef01234" => {
            r#"0123456789abcdef01234 /file_icon.png">doc.zip< File Size: <strong>(4 B)<br>"#
        }
        "/download/ABC" => r#"/images/icons/png.png" alt="image.png" Download File (4 B)"#,
        "/video/7/" => {
            r#"{"videoTitle":"Best","urls_CDN":{"360p":"/low","720p":"/data.mp4","1080p":"/stream.m3u8"}}"#
        }
        "/channel/video.ptv?ch_userid=abcd&prgid=8&ref=cate" => {
            r#"nextVodInfo = {"flvInfo":{"title":"H\u0065llo","filesize":"4","flv":"http://cdn.pandora.tv/x/_user////test.flv"}};"#
        }
        p if p.starts_with("/channel/cryptKey.ptv?dummy=") => {
            r#""0123456789abcdef0123456789abcdef0123456789abcdef01234567""#
        }
        p if p.starts_with("/flvorgx.pandora.tv/x/_user/a/b/abcd/test.flv?key1=")
            && p.contains("&key2=")
            && p.ends_with("&ft=FC&class=normal&country=KR&skip=0&method=differ")
            && headers.contains("pcid=")
            && headers.contains("rc=") =>
        {
            r#""https://cdn.pandora.tv/data.flv""#
        }
        "/videoplay?docid=-9" => "<title>Demo</title>googleplayer.swf",
        "/videofeed?fgvns=1&fai=1&docid=-9" => {
            r#"<media:content url="http://a.googlevideo.com/data.flv">"#
        }
        "/de/11/a-test.html" => {
            r#"sources: [{"file":"/low","label":360},{"file":"/data","label":"720p"},{"file":"/stream.m3u8","label":1080}]"#
        }
        "/videos/clip-12.html" => r#"<title>Source at Luxuretv</title><source src="/data">"#,
        "/videos/13/other.html" => {
            r#"flashvars = "config=https://homemoviestube.com/playerConfig.php?id=13""#
        }
        "/playerConfig.php?id=13" => "flvMask:https://homemoviestube.com/data%7C",
        "/abc" => {
            r#"abuses?file=/abc<title>example.zip — RGhost — file sharing</title><i class="nowrap">(4 B)</i>"/download/abc""#
        }
        "/en/watch/test-one.html" if headers.contains("hasacceptedwarning=1") => {
            r#"<source type="video/mp4" src="https://boyztube.com/data">"#
        }
        "/abcdefghijkl/example/" => {
            r#"<td class="detail-name"><a href="x">my doc.txt</a><td class="detail-size"><span>Size</span>4 B</td>"#
        }
        "/create_dw_link/"
            if headers.contains("x-csrftoken: token")
                && headers.contains("origin: https://www.boxca.com")
                && headers.contains("xmlhttprequest")
                && rx!(r"^dw_id=[a-z0-9]{12}&file_code=abcdefghijkl$")
                    .is_match(&String::from_utf8_lossy(post)) =>
        {
            "{}"
        }
        p if rx!(r"^/download/[a-z0-9]{12}/my%20doc.txt$").is_match(p) => "data",
        "/api/fileInfo/file/16/key/ab" => r#"{"result":true,"filename":"file.bin","size":"4"}"#,
        "/file.php?x=1"
        | "/data"
        | "/data.mp4"
        | "/data.flv"
        | "/s1_download.php?id=0123456789abcdef01234"
        | "/download/file/request/ABC"
        | "/videoplayback?id=abc&itag=22"
        | "/download/abc" => "data",
        _ => errors(path),
    }
}
fn errors(path: &str) -> &'static str {
    match path {
        "/?do=fD&fI=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" => {
            "Te rug&#259;m s&#259; re&#238;ncerci peste <span> 3 </span> minute"
        }
        "/?do=fD&fI=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" => {
            r#"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb<form action="file_download">"#
        }
        "/pass" => r#"abuses?file=/pass id="password_field""#,
        "/gone" => "abuses?file=/gone >File is deleted",
        "/download/challenge" => r#"<div class="g-recaptcha">"#,
        "/video/8/" => r#"{"urls_CDN":{"720":"/a.m3u8"}}"#,
        "/video/9/" => r#"<source src="https://bad.invalid/file" type="video/mp4">"#,
        "/video/10/" => r#"<source src="/redirect" type="video/mp4">"#,
        "/api/fileInfo/file/1" => "File with restricted access",
        "/api/fileInfo/file/2" => r#"{"result":false}"#,
        "/download.php?id=aaaaaaaaaaaaaaaaaaaaa" => ">404 File not found",
        "/empty.html" | "/download/stale" => "missing",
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
    let mut headers = String::new();
    let mut partial = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        headers.push_str(&h.to_ascii_lowercase());
        partial |= h.trim().eq_ignore_ascii_case("range: bytes=1-2");
        if let Some(n) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().unwrap_or(0);
        }
    }
    let mut post = vec![0; length];
    reader.read_exact(&mut post)?;
    let body = fixture(path, &post, &headers);
    let code = if offline {
        "404 Missing"
    } else if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else {
        match path {
            "/abcdefghijkl/example/" => "200 OK\r\nSet-Cookie: csrftoken=token; Path=/",
            p if p.starts_with("/channel/video.ptv?") => {
                "200 OK\r\nSet-Cookie: ipCountry=KR; Domain=pandora.tv; Path=/"
            }
            "/rest/v1.1/videos/private" => "401 Unauthorized",
            "/download/bad" | "/123456789012" => "500 Error",
            "/busy" => "503 Maintenance",
            "/conflict" => "409 Conflict",
            "/download/wait" => "429 Slow\r\nRetry-After: 13",
            "/redirect" => "302 Found\r\nLocation: https://bad.invalid/file",
            _ if body.is_empty() => "404 Missing",
            _ => "200 OK",
        }
    };
    let mime = if body == "data" {
        "video/mp4"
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
            .args(["--exact", "hosts_wave8_d::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env("TZ", "UTC")
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W8D_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W8D_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, id, name) in CASES {
        let url = Url::parse(raw)?;
        let result = info(&url, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{site}");
            continue;
        }
        assert!(result.is_ok(), "{site} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{site}");
        assert_eq!(meta.site, site);
        assert_eq!(meta.id, id);
        assert_eq!(meta.canonical, canonical(raw)?);
        assert_eq!(
            meta.size,
            match site {
                "ironfiles.net" => Some(4096),
                "gfile.ro" | "boyztube.com" => None,
                _ => Some(4),
            },
            "{site}"
        );
        let file = open(&url, &cancel);
        if site == "ironfiles.net" {
            assert_eq!(file.err(), Some(Error::AccountRequired));
            continue;
        }
        assert!(file.is_ok(), "{site} {:?}", file.err());
        let file = file?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), id);
        let resume = !matches!(site, "anonym.ninja" | "filesonic.me" | "homemoviestube.com");
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(100),
            if resume && !links::rtl(site) && site != "pandora.tv" {
                MAX_CHUNKS
            } else {
                1
            }
        );
        let mut bytes = Vec::new();
        download(&file)?.into_body().read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data", "{site}");
        let response = open_range(&file, 1, Some(2))?;
        assert_eq!(response.status(), if resume { 206 } else { 200 });
        bytes.clear();
        response.into_body().read_to_end(&mut bytes)?;
        assert_eq!(bytes, if resume { &b"at"[..] } else { &b"data"[..] });
    }
    if mode == "online" {
        restrictions(&cancel)?;
    }
    Ok(())
}
fn restrictions(cancel: &CancelToken) -> Test {
    use Error::{AccountRequired, CaptchaRequired, InvalidUrl, NotFound, Restricted, Unsupported};
    for (path, err) in [
        ("members.vipissy.com/updates/video-1/", AccountRequired),
        ("ironfiles.net/file/download/id/1", Restricted),
        ("ironfiles.net/file/download/id/2", NotFound),
        (
            "gfile.ro/?do=fD&fI=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            wait(180),
        ),
        (
            "gfile.ro/?do=fD&fI=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            Restricted,
        ),
        ("rgho.st/pass", Restricted),
        ("rghost.net/gone", NotFound),
        ("rghost.net/conflict", NotFound),
        ("rghost.ru/busy", Error::RateLimited(None)),
        ("videopress.com/v/private", Restricted),
        ("anonym.ninja/download/challenge", CaptchaRequired),
        ("anonym.ninja/download/bad", NotFound),
        ("anonym.ninja/download/wait", wait(13)),
        ("boxca.com/123456789012", NotFound),
        ("vivud.com/video/8/", Unsupported),
        ("vivud.com/video/9/", InvalidUrl),
        (
            "filesonic.me/download.php?id=aaaaaaaaaaaaaaaaaaaaa",
            NotFound,
        ),
        ("vip.de/empty.html", NotFound),
    ] {
        let url = Url::parse(&format!("https://{path}"))?;
        assert_eq!(open(&url, cancel).err(), Some(err), "{path}");
    }
    assert_eq!(
        info(&Url::parse("https://videopress.com/v/private")?, cancel)?.name,
        "private.mp4"
    );
    for (path, err) in [
        ("anonym.ninja/download/stale", wait(300)),
        ("vivud.com/video/10/", InvalidUrl),
    ] {
        let f = open(&Url::parse(&format!("https://{path}"))?, cancel)?;
        assert_eq!(download(&f).err(), Some(err));
    }
    let stop = CancelToken::default();
    let file = open(&Url::parse(CASES[0].0)?, &stop)?;
    assert_eq!(open_range(&file, 2, Some(1)).err(), Some(Error::Protocol));
    stop.cancel();
    assert_eq!(download(&file).err(), Some(Error::Cancelled));
    Ok(())
}
