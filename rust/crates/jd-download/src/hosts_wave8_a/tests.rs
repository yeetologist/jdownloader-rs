use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://www.badjojo.com/1/sample",
        "badjojo.com",
        "www.",
        "Film.flv",
    ),
    (
        "https://volafile.io/get/Ab-2/doc",
        "volafile.org",
        "",
        "Notes.txt",
    ),
    (
        "https://www.tmz.com/videos/abc-3",
        "tmz.com",
        "abc-3",
        "A & B.mp4",
    ),
    (
        "https://stock.tookapic.com/photos/4",
        "tookapic.com",
        "",
        "Sky.jpg",
    ),
    (
        "https://media.xxxaporn.com/video/5",
        "xxxaporn.com",
        "",
        "clip.mp4",
    ),
    (
        "https://www.givemegay.com/6/test-film.html",
        "givemegay.com",
        "",
        "test film.mp4",
    ),
    (
        "https://embeds.tubous.com/embed/7",
        "tubous.com",
        "",
        "Clip.webm",
    ),
    (
        "https://videos.sapo.cv/abcdefghijklmnopqrst",
        "videos.sapo.pt",
        "",
        "Ocean.mp4",
    ),
    (
        "https://www.younow.com/user/9",
        "younow.com",
        "",
        "user_9 - Show.mp4",
    ),
    (
        "https://streamembed.com/watch?v=X10",
        "mp4player.site",
        "X10",
        "Song.mp4",
    ),
    (
        "https://sigmatv.com/shows/news/episodes/11",
        "sigmatv.com",
        "",
        "News.flv",
    ),
    (
        "https://mediasetinfinity.mediaset.it/video/show/news_FD12345678901234",
        "mediasetplay.mediaset.it",
        "FD12345678901234",
        "Report.mp4",
    ),
    (
        "https://palcomix.com/book/imagepages/image3.html",
        "palcomix.com",
        "",
        "book - image3.jpg",
    ),
    (
        "https://xbooru.com/index.php?page=post&s=view&id=14",
        "xbooru.com",
        "",
        "14_Red.png",
    ),
    (
        "https://javynow.com/player/15/",
        "javynow.com",
        "15",
        "Demo.mp4",
    ),
    (
        "https://temp.sh/A16/test%20file.zip",
        "temp.sh",
        "A16",
        "test file.zip",
    ),
    (
        "https://xxxaporn.com/17/normal.html",
        "xxxaporn.com",
        "",
        "Normal.mp4",
    ),
];
#[test]
fn links_and_aliases() -> Test {
    for &(raw, site, id, _) in CASES {
        assert!(is_file(raw), "{raw}");
        assert_eq!(canonical(raw)?, raw);
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(
            link_id(raw)?,
            if id.is_empty() {
                raw.to_owned()
            } else {
                format!("{site}://{id}")
            }
        );
        assert!(!is_file(&raw.replacen("://", "://user@", 1)));
    }
    for (raw, index) in [
        ("http://m.tmz.com/videos/abc-3?x=1", 2),
        ("http://www.younowdecrypted.com/user/9", 8),
        ("http://xxxaporndecrypted.com/17/normal.html", 16),
        ("https://streamembed.com/watch?v=X10&ref=a", 9),
    ] {
        assert_eq!(canonical(raw)?, CASES[index].0);
    }
    for raw in [
        "https://dl2.volafile.org/redir/get/AB/a.zip",
        "https://volafile.org/download/X/file",
        "https://tubous.com/videos/3/sample",
        "https://mp4player.site/watch?v=XYZ",
        "https://mediasetplay.mediaset.it/video/test/t_FD01234567890123",
        "https://javynow.com/video.php?id=ABC",
        "https://javynow.com/video/ABC/slug",
    ] {
        assert!(is_file(raw), "{raw}");
    }
    for cc in ["pt", "cv", "ao", "mz", "tl"] {
        assert_eq!(
            site_host(&format!("http://x.videos.sapo.{cc}/abcdefghijklmnopqrst")),
            Some("videos.sapo.pt")
        );
    }
    for raw in [
        "https://temp.sh:8888/Ab/file",
        "https://temp.sh.evil.test/Ab/file",
        "https://temp.sh/Ab/file/more",
        "https://videos.sapo.pt/short",
        "https://javynow.com/player/abc",
        "https://www.tookapic.com/photos/1",
        "https://tubous.com/embed/7",
        "https://dl1.volafile.io/get/X/file",
        "https://mp4player.site/watch?v=abc-2",
        "https://xbooru.com/index.php?id=1",
        "https://mediasetplay.mediaset.it/video/show/t_FD123",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/1/sample" => {
            r#"<title>Film - badjojo.com</title>addVariable("content_video", "files/movie.flv")"#
        }
        "/get/Ab-2/doc" if h.contains("allow-download=1") => "data",
        "/get/Ab-2/doc" => {
            "<title>Download Notes.txt - Volafile.org Live Filesharing & Chat</title>"
        }
        "/videos/abc-3" => {
            r#"<meta property="og:title" content="A &amp; B">{"contentUrl":"https:\/\/cdn.tmz.com\/abc.mp4"}"#
        }
        "/photos/4" => {
            r#"<title>Sky - Tookapic</title><img class="zoom-in" data-src="https://tookapic.com/s.jpg|https://tookapic.com/full.jpg">"#
        }
        "/media/player/config_embed.php?vkey=5" => {
            "<share>http://xxxaporn.com/video/5/clip</share><src>http://media.xxxaporn.com/movie.mp4</src>"
        }
        "/17/normal.html" => {
            r#"<div class="video-info"> <h1>Normal</h1><source src="https://xxxaporn.com/movie.mp4" type='video/mp4'>"#
        }
        "/6/test-film.html" if h.contains("jwplayer.mute=true") => "page",
        "/?action=show_download_link&gallery_id=6" if h.contains("vplv=6%3agallery") => {
            r#"{"data":{"filesize":"4 B","download_url":"https://cdn.givemegay.com/gallery.mp4"}}"#
        }
        "/embed/7" => {
            r#"<title>Clip - Free Tubous Video</title><video src="https://cdn.tubous.com/clip.webm">"#
        }
        "/bbbbbbbbbbbbbbbbbbbb" | "/book/imagepages/image3.html" => "page",
        "/bbbbbbbbbbbbbbbbbbbb/rss2?hide_comments=true" => {
            r#"<lastBuildDate>Mon, 01 Jan 2024 00:00:00 +0000</lastBuildDate><item><title>Stream</title><media:content url="http://rd1.videos.sapo.pt/test/pic"/></item>"#
        }
        "/abcdefghijklmnopqrst" => r#"<div class="tit">Ocean</div>"#,
        "/abcdefghijklmnopqrst/rss2?hide_comments=true" => {
            "<sapo:videoFile>http://rd1.videos.sapo.pt/ocean.mp4</sapo:videoFile>"
        }
        "/php/api/broadcast/videoPath/broadcastId=9" => {
            r#"{"videoAvailable":true,"profileUrlString":"user","broadcastTitle":"Show","hls":"stream.m3u8"}"#
        }
        "/watch?v=X10" => {
            r#"<meta name="og:title" content="Song.mp4">https:\/\/streamembed.com\/m3u8\/1\/foo"#
        }
        "/shows/news/episodes/11" => {
            r#"<div class="title_episodiu">News</div><source type="video/flash" src="//cdn.sigmatv.com/news.flv" />"#
        }
        "/f/PR1GhC/mediaset-prod-ext-programs/guid/-/FD12345678901234" => {
            r#"{"title":"Report","media":[{"publicUrl":"test.mpd"}]}"#
        }
        "/index.php?page=post&s=view&id=14" => {
            r#"<title>Xbooru - Red | 14</title><img src="https://img.xbooru.com/pic.png" id="image">"#
        }
        "/player/15/" => "<title>Demo JavyNow</title>eval(function(p,a,c,k,e,d){})",
        "/A16/test%20file.zip" => {
            r#"<th>File Size</th><td>4 B</td><form action="/send" method="post"><input name="token" value="test"><button>Click here to download</button></form>"#
        }
        "/send" if h.contains("token=test") => return ("303 See Other\r\nLocation: /test.zip", ""),
        "/test/mov/1?player=INTERNO&time=1704067200&token=689ce60d67ac7449942a9078c5c420b7"
        | "/files/movie.flv"
        | "/abc.mp4"
        | "/full.jpg"
        | "/movie.mp4"
        | "/gallery.mp4"
        | "/clip.webm"
        | "/ocean.mp4"
        | "/news.flv"
        | "/book/images/page03.jpg"
        | "/pic.png"
        | "/test.zip" => "data",
        "/photos/500" | "/Z/fail" => return ("500 Internal Server Error", ""),
        "/videos/captcha" => "g-recaptcha",
        "/videos/deny" => "access denied",
        "/videos/account" => "account required",
        "/videos/wait" => "please wait 12 seconds",
        "/videos/busy" => return ("429 Too Many Requests", ""),
        "/videos/evil" => r#"<meta name="VideoURL" content="https://evil.test/abc.mp4">"#,
        "/videos/list" => r#"<meta name="VideoURL" content="https://cdn.tmz.com/master.m3u8">"#,
        "/videos/missing" => "no source",
        "/videos/42" => r#"<video src="https://tubous.com/invalid">"#,
        "/2/unavailable" => "images/unavailablevideo.jpg",
        "/shows/news/episodes/42" => r#"<div class="player restricted">"#,
        "/watch?v=BAD" => ">Video is not found",
        "/php/api/broadcast/videoPath/broadcastId=247" => r#"{"errorCode":247}"#,
        "/php/api/broadcast/videoPath/broadcastId=263" => r#"{"errorCode":263}"#,
        "/player/42" => r#"<div id="deleted">"#,
        "/media/player/config_embed.php?vkey=42" => "Invalid video key!",
        "/aaaaaaaaaaaaaaaaaaaa" => "Est&aacute; a tentar aceder a um v&iacute;deo privado.",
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
            .args(["--exact", "hosts_wave8_a::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W8A_TEST", mode)
            .env("JD_SAPO_PLAYBACK_PREFIX", "fixture")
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
    let Ok(mode) = std::env::var("JD_W8A_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(raw)?;
        if mode == "offline" {
            assert_eq!(check(&url, &cancel), Err(Error::NotFound), "{site}");
            assert_eq!(open(&url, &cancel).err(), Some(Error::NotFound), "{site}");
            continue;
        }
        let result = info(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{site}");
        assert_eq!(meta.site, site);
        assert_eq!(meta.id, link_id(raw)?);
        assert_eq!(meta.canonical, raw);
        if matches!(
            site,
            "younow.com" | "mp4player.site" | "mediasetplay.mediaset.it" | "javynow.com"
        ) {
            assert_eq!(
                open(&url, &cancel).err(),
                Some(Error::Unsupported),
                "{site}"
            );
            continue;
        }
        let file = open(&url, &cancel)?;
        assert_eq!(file.info(), &meta);
        assert_eq!(
            file.size(),
            if matches!(site, "volafile.org" | "tookapic.com") {
                None
            } else {
                Some(4)
            },
            "{site}"
        );
        let resume = !matches!(
            site,
            "xxxaporn.com" | "xbooru.com" | "palcomix.com" | "temp.sh"
        );
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(1000),
            if resume && site != "volafile.org" {
                MAX_CHUNKS
            } else {
                1
            }
        );
        let mut data = Vec::new();
        download(&url, &cancel)?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{site}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let response = open_range(&file, &headers)?;
        assert_eq!(response.status().as_u16(), if resume { 206 } else { 200 });
        data.clear();
        response.into_body().read_to_end(&mut data)?;
        let expected: &[u8] = if resume { b"at" } else { b"data" };
        assert_eq!(data, expected, "{site}");
    }
    if mode == "online" {
        errors(&cancel)?;
    }
    Ok(())
}
fn errors(cancel: &CancelToken) -> Test {
    for (raw, e) in [
        ("tmz.com/videos/captcha", Error::CaptchaRequired),
        ("tmz.com/videos/deny", Error::Restricted),
        ("tmz.com/videos/account", Error::AccountRequired),
        ("tmz.com/videos/wait", wait(12)),
        ("tmz.com/videos/busy", Error::RateLimited(None)),
        ("tmz.com/videos/evil", Error::InvalidUrl),
        ("tmz.com/videos/list", Error::Unsupported),
        ("tmz.com/videos/missing", Error::NotFound),
        ("stock.tookapic.com/photos/500", Error::NotFound),
        ("temp.sh/Z/fail", Error::NotFound),
        ("tubous.com/videos/42", wait(600)),
        ("badjojo.com/2/unavailable", Error::NotFound),
        ("sigmatv.com/shows/news/episodes/42", Error::Restricted),
        ("mp4player.site/watch?v=BAD", Error::NotFound),
        ("younow.com/a/247", Error::Restricted),
        ("younow.com/a/263", Error::NotFound),
        ("javynow.com/player/42", Error::NotFound),
        ("media.xxxaporn.com/video/42", Error::NotFound),
        ("videos.sapo.pt/aaaaaaaaaaaaaaaaaaaa", Error::NotFound),
    ] {
        assert_eq!(
            open(&Url::parse(&format!("https://{raw}"))?, cancel).err(),
            Some(e),
            "{raw}"
        );
    }
    assert_eq!(
        check(&Url::parse("https://younow.com/a/247")?, cancel)?.name,
        "247.mp4"
    );
    let replay = Url::parse("https://videos.sapo.pt/bbbbbbbbbbbbbbbbbbbb")?;
    assert_eq!(open(&replay, cancel)?.name(), "Stream.mp4");
    cancel.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
