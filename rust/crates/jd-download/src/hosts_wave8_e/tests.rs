use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const COUPON: &str =
    "https://api.wunschgutschein.de/v2/redeem/merchant-code/pdf/0123456789abcdef0123456789abcdef/3";
const DIRECT: &[(&str, &str, &str, bool)] = &[
    (
        COUPON,
        "wunschgutschein.de",
        "0123456789abcdef0123456789abcdef_3.pdf",
        false,
    ),
    (
        "http://groovestreams.com/?d=ABC",
        "groovesharing.com",
        "song.zip",
        false,
    ),
    ("https://2bay.org/v/test", "2bay.org", "Bay.zip", true),
    (
        "http://members.xyou.com/en/s1/episode/2",
        "xyou.com",
        "Film.flv",
        false,
    ),
    (
        "https://winporn.com/video/3/test-name",
        "winporn.com",
        "test name.mp4",
        true,
    ),
    (
        "https://iceporn.com/embed/4",
        "iceporn.com",
        "Save.mp4",
        true,
    ),
    (
        "https://welt.de/tv/video123/Film.html",
        "welt.de",
        "2025-01-01_News_A & B.mp4",
        true,
    ),
    (
        "https://livestream.com/events/12/videos/5",
        "livestream.com",
        "5_Episode.mp4",
        true,
    ),
    (
        "https://cliphunter.com/videos/7/clip-name/",
        "cliphunter.com",
        "clip name.mp4",
        true,
    ),
    ("https://load.to/X7/", "load.to", "Docs.zip", false),
    (
        "https://imgs1.aventertainments.com/img.jpg",
        "imgs.aventertainments.com",
        "img.jpg",
        true,
    ),
    (
        "https://www.aventertainments.com/newdlsample.aspx?v=clip.mp4",
        "aventertainments.com",
        "sample.mp4",
        true,
    ),
    (
        "https://aventertainments.com/ppv/Download.aspx?file=45",
        "aventertainments.com",
        "sample.mp4",
        true,
    ),
    ("http://dl.free.fr/file_2", "dl.free.fr", "book.zip", true),
    (
        "http://dl.free.fr/getfile.pl?file=/abc",
        "dl.free.fr",
        "indirect.zip",
        true,
    ),
    (
        "https://vporn.com/embed/8/",
        "pornone.com",
        "Example.mp4",
        true,
    ),
];
#[test]
fn identities() -> Test {
    assert_eq!(
        site_host(
            "https://www.wunschgutschein.at/v2/redeem/merchant-code/pdf/0123456789abcdef0123456789abcdef/3"
        ),
        Some("wunschgutschein.at")
    );
    for &(raw, site, _, _) in DIRECT {
        assert!(is_file(raw), "{raw}");
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(&canonical(raw)?)?, canonical(raw)?);
    }
    for (url, id) in [
        (
            COUPON,
            "wunschgutschein.de://0123456789abcdef0123456789abcdef/index/3",
        ),
        ("https://01files.me/?d=FOO", "groovesharing.com://FOO"),
        ("https://byt.su/?a123", "byt.su://?a123"),
        ("https://fil.su/db/4/files/item", "fil.su://db/4/files/item"),
        ("https://vporn.com/embed/3/", "pornone.com://3"),
        (
            "https://livestream.com/path/videos/11",
            "livestream.com://11",
        ),
        (
            "http://dufile.com/down/abc.html",
            "http://dufile.com/file/abc.html",
        ),
        ("http://7tvdecrypted.de/3", "http://7tvdecrypted.de/3"),
        ("http://vvvviddecrypted.it/4", "http://vvvviddecrypted.it/4"),
        (
            "http://cliphunterdecrypted.com/5",
            "http://cliphunterdecrypted.com/5",
        ),
    ] {
        assert_eq!(link_id(url)?, id);
    }
    for domain in links::SCRIPT {
        for path in ["en/video/123/title", "embed/123"] {
            assert_eq!(
                link_id(&format!("https://www.{domain}/{path}"))?,
                format!("{domain}://123")
            );
        }
    }
    assert_eq!(
        canonical("http://groovestreams.com/?d=Z")?,
        "https://groovesharing.com/?d=Z"
    );
    assert_eq!(
        canonical("https://ppvclips2.aventertainments.com/a/b.m3u9")?,
        "https://ppvclips2.aventertainments.com/a/b.m3u8"
    );
    assert_eq!(
        site_host("https://vvvvid.it/#!show/43/name/2/3"),
        Some("vvvvid.it")
    );
    assert_eq!(
        site_host("https://www.kabeleinsdoku.ch/test"),
        Some("7tv.de")
    );
    for raw in [
        "https://2bay.org/a",
        "https://winporn.com/embed/2/slug",
        "https://winporn.com.evil.invalid/embed/4",
        "https://user@dufile.com/file/1.html",
        "http://load.to:123/Ab/",
        "https://cliphunter.com/2",
        "https://tv.nrk.no/serie/title",
        "https://welt.de/tv/article4/film.html",
        "https://xyou.com/en/s2/episode/a",
        "file:///dl.free.fr/test",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(method: &str, path: &str, h: &str, post: &str) -> &'static str {
    match path {
        p if p.starts_with("/v2/redeem/merchant-code/pdf/") => "data",
        "/?d=ABC" if method == "GET" => r#"<h2 class="remove-margin">song.zip</h2> (1.5 MB)"#,
        "/?d=ABC" if post == "downloadverify=1&d=1" && h.contains("xmlhttprequest") => {
            r#"<form method="post" action="/verify"><input name="downloadverify" value="1"></form>"#
        }
        "/verify" if post == "downloadverify=1" => {
            r#"countdown(0); "https://s.groovesharing.com/getfile.php?id=9""#
        }
        "/v/test" => r#"window.document.location="http://2bay.org/ab12""#,
        "/ab12" => r"<title>Bay.zip - size: 2 MB</title> [ 2.00 MB ] /intersheel.php?id=X",
        "/intersheel.php?id=X" => {
            r#"<input name='urlfile' type='hidden' value="cdn.2bay.org/db/123">"#
        }
        "/en/s1/episode/2" => r"Views</span>Film</h1> 'file':'https://xyou.com/file.flv'",
        "/video/3/test-name" => r#"{"vid":123,"embed":1}"#,
        "/player_config_json/?vid=123&aid=&domain_id=&embed=1&ref=&check_speed=0"
            if h.contains("xmlhttprequest") =>
        {
            r#"{"files":{"hq":"/hq.mp4","lq":"/wrong"}}"#
        }
        "/embed/66" => "<title>Expired</title> /video/download/66",
        "/embed/4" => "<title>Save</title> /video/download/4",
        "/tv/video123/Film.html" => {
            r#"<script type="application/ld+json">{"headline":"A &amp; B","datePublished":"2025-01-01T12:00:00.000Z","publisher":{"name":"News"}}</script>"https://welt.de/news_200.mp4" "https://welt.de/news_4800.mp4""#
        }
        "/events/12/videos/5" => {
            r#"window.config = {"event":{"feed":{"data":[]}}};</script>/accounts/2/events/12"#
        }
        "/accounts/2/events/12/feed.json?id=5&type=video&newer=1&older=1" => {
            r#"{"data":[{"type":"video","data":{"id":5,"caption":"Episode","secure_progressive_url":"https://livestream.com/5.mp4"}}]}"#
        }
        "/videos/7/clip-name/" if h.contains("qchange=h") => {
            r#"var gexoFiles = {"a_i.mp4":{"url":"https://cliphunter.com/wrong"},"a_hd.mp4":{"url":"https://cliphunter.com/7.mp4"}};"#
        }
        "/X7/" => r#"<div id="filename">Docs.zip</div> Size: 4 KB "https://s1.load.to/?t=42""#,
        "/?t=42" if method == "POST" => "data",
        "/img.jpg" | "/sample.mp4" if h.contains("ipcountry=en") => "data",
        "/getfile.pl?file=/abc" => {
            r#"Fichier</span> indirect.zip <br>Taille</span> 4 Ko <input type="hidden" name="file" value="/abc">"#
        }
        "/mature/x/8" => {
            r#"videoname = 'Example' <source src="https://pornone.com/wrong"><source src="https://pornone.com/8.mp4" label="2160p">"#
        }
        "/file_2"
        | "/getfile.php?id=9"
        | "/db/123"
        | "/file.flv"
        | "/hq.mp4"
        | "/video/download/save/4"
        | "/news_4800.mp4"
        | "/5.mp4"
        | "/7.mp4"
        | "/book"
        | "/8.mp4" => "data",
        "/file/a.html" => r#"<h2 class="title">Text.pdf</h2>文件大小：<b>5 MB</b>"#,
        "/file/b.html" => {
            r#"<h2 class="title">Text.pdf</h2>文件大小：<b>5 MB</b><span id="down_interval_tag">2</span>分钟<"#
        }
        "/serie/show/sesong-1/episode-2" => r#"data-program-id="ABCD00000001""#,
        "/programs/ABCD00000001" => {
            r#"{"seriesTitle":"Show","title":"Film","availability":{"status":"available"}}"#
        }
        "/playback/manifest/program/ABCD00000001?eea-portability=true" => {
            r#"{"playable":{"assets":[{"format":"HLS","url":"https://tv.nrk.no/playlist.m3u8","encrypted":false}]}}"#
        }
        "/programs/ABCD00000002" => r#"{"availability":{"status":"pending"}}"#,
        "/ppv/new_detail.aspx?ProID=99" => {
            r#"data-cast-title="Preview" <source src="https://ppvclips1.aventertainments.com/clip.m3u8" type="application/x-mpegurl" />"#
        }
        "/series" => {
            r#"property="og:published_time" content="2025-02-03" var contentResources=[{"id":1,"contentType":"full","formatName":"Film","title":"Staffel 1 Episode 2: Episode"}];"#
        }
        "/gone" => "Leider ist das Video nicht mehr verfügbar",
        "/Q/" => r#"id="filename">A</span>solvemedia.com/papi/"#,
        "/?d=NONE" => "No file found",
        "/?d=LIMIT" => "groovesharing.com/limitsfree/",
        "/bad1" => "> File not available",
        "/aaa1" => "download=\"A\"",
        "/mature/x/9" => "This video has been deleted",
        "/embed/6" => "notifications__item notifications__item-error",
        "/tv/video4/x.html" => r#""isLive":true"#,
        "/tv/video5/x.html" => "c-catch-up-error__text",
        "/blocked" => "Fichier</span> B <br>Trop de slots utilis",
        "/embed/10" => r#"{"vid":1} configUrl:'https://evil.invalid/api'"#,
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
    let mut headers = String::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        headers.push_str(&h.to_lowercase());
    }
    let n = first(rx!(r"content-length: (\d+)"), &headers)
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or_default();
    let mut bytes = vec![0; n];
    reader.read_exact(&mut bytes)?;
    let post = String::from_utf8_lossy(&bytes);
    let method = line.split_whitespace().next().unwrap_or_default();
    if !offline {
        let special = match path {
            "/getfile.pl" if post == "file=%2Fabc" => "302 Found\r\nLocation: /book",
            "/newdlsample.aspx?v=clip.mp4" | "/ppv/Download.aspx?file=45" => {
                "302 Found\r\nLocation: /sample.mp4"
            }
            "/private" | "/file/login.html" => "401 Unauthorized",
            "/file/ban.html" => "403 Forbidden",
            "/file/limit.html" => "429 Too Many Requests\r\nRetry-After: 20",
            _ => "",
        };
        if !special.is_empty() {
            return write!(
                socket,
                "HTTP/1.1 {special}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
    }
    let body = fixture(method, path, &headers, &post);
    let partial = body == "data" && headers.contains("range: bytes=1-2");
    let code = if offline || body.is_empty() {
        "404 Not Found"
    } else if partial {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else {
        "200 OK"
    };
    let mime = if body == "data" {
        match path {
            "/file_2" | "/book" | "/?t=42" => {
                "application/octet-stream\r\nContent-Disposition: attachment; filename=\"book.zip\""
            }
            _ => "application/octet-stream",
        }
    } else {
        "text/html"
    };
    let body = if partial { "at" } else { body };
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
            .args(["--exact", "hosts_wave8_e::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W8E_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W8E_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name, resume) in DIRECT {
        let url = Url::parse(raw)?;
        let result = info(&url, &cancel);
        if mode == "offline" {
            if raw == COUPON {
                assert_eq!(download(&open(&url, &cancel)?).err(), Some(Error::NotFound));
            } else {
                assert_eq!(result, Err(Error::NotFound), "{raw}");
            }
            continue;
        }
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{raw}");
        assert_eq!(meta.site, site);
        assert_eq!(meta.id, link_id(raw)?);
        let expected = match site {
            "groovesharing.com" => Some(1_500_000),
            "2bay.org" => Some(2_000_000),
            "load.to" => Some(4000),
            "dl.free.fr" if raw.contains("getfile") => Some(4000),
            "winporn.com" | "iceporn.com" | "wunschgutschein.de" => None,
            _ => Some(4),
        };
        assert_eq!(meta.size, expected, "{raw}");
        let opened = open(&url, &cancel);
        assert!(opened.is_ok(), "{raw} {:?}", opened.as_ref().err());
        let f = opened?;
        assert_eq!(f.info(), &meta);
        assert_eq!(f.resumable(), resume);
        assert_eq!(
            f.max_chunks(100),
            if !resume || matches!(site, "2bay.org" | "dl.free.fr" | "iceporn.com") {
                1
            } else {
                MAX_CHUNKS
            }
        );
        let mut bytes = Vec::new();
        download(&f)?.into_body().read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data", "{raw}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let r = open_range(&f, &headers)?;
        assert_eq!(r.status().as_u16(), if resume { 206 } else { 200 });
        assert_eq!(length(&r), Some(4));
        bytes.clear();
        r.into_body().read_to_end(&mut bytes)?;
        let expected: &[u8] = if resume { b"at" } else { b"data" };
        assert_eq!(bytes, expected);
    }
    if mode == "online" {
        gates(&cancel)?;
    }
    Ok(())
}
fn gates(cancel: &CancelToken) -> Test {
    let expired = open(&Url::parse("https://proporn.com/embed/66")?, cancel)?;
    assert_eq!(download(&expired).err(), Some(wait(3600)));
    for (path, name) in [
        (
            "tv.nrk.no/serie/show/sesong-1/episode-2",
            "Show_S01E02 - Film.mp4",
        ),
        ("dufile.com/down/a.html", "Text.pdf"),
        (
            "www.sat1.ch/series",
            "2025-02-03_sat1_Film_Film_S01E02 - Episode.mp4",
        ),
        (
            "aventertainments.com/ppv/new_detail.aspx?ProID=99",
            "Preview.mp4",
        ),
    ] {
        let url = Url::parse(&format!("https://{path}"))?;
        assert_eq!(info(&url, cancel)?.name, name);
    }
    for (path, err) in [
        (
            "tv.nrk.no/serie/show/sesong-1/episode-2",
            Error::Unsupported,
        ),
        (
            "tv.nrk.no/serie/show/ABCD00000002/sesong/2/episode/3",
            Error::Restricted,
        ),
        ("dufile.com/down/a.html", Error::CaptchaRequired),
        (
            "dufile.com/down/b.html",
            Error::RateLimited(Some(Duration::from_millis(120_120))),
        ),
        ("dufile.com/file/login.html", Error::AccountRequired),
        ("dufile.com/file/ban.html", Error::Restricted),
        ("dufile.com/file/limit.html", wait(20)),
        ("www.sat1.ch/series", Error::Unsupported),
        ("prosieben.de/gone", Error::NotFound),
        ("7tvdecrypted.de/3", Error::NotFound),
        ("vvvviddecrypted.it/3", Error::Unsupported),
        ("cliphunterdecrypted.com/3", Error::Unsupported),
        (
            "aventertainments.com/ppv/new_detail.aspx?ProID=99",
            Error::Unsupported,
        ),
        (
            "ppvclips1.aventertainments.com/stream.m3u9",
            Error::Unsupported,
        ),
        ("load.to/Q/", Error::CaptchaRequired),
        ("load.to/faq/", Error::NotFound),
        ("groovesharing.com/?d=NONE", Error::NotFound),
        ("01files.me/?d=LIMIT", Error::RateLimited(None)),
        ("fil.su/bad1", Error::NotFound),
        ("byt.su/aaa1", wait(120)),
        ("pornone.com/embed/9", Error::NotFound),
        ("viptube.com/embed/6", Error::NotFound),
        ("yeptube.com/embed/10", Error::InvalidUrl),
        ("welt.de/tv/video4/x.html", Error::NotFound),
        ("welt.de/tv/video5/x.html", Error::Restricted),
        ("dl.free.fr/private", Error::Restricted),
        (
            "dl.free.fr/blocked",
            Error::RateLimited(Some(Duration::from_millis(600_600))),
        ),
    ] {
        let url = Url::parse(&format!("https://{path}"))?;
        assert_eq!(open(&url, cancel).err(), Some(err), "{path}");
    }
    Ok(())
}
