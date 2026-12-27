use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, bool, usize)] = &[
    (
        "motherless.com/A1",
        "motherless.xxx",
        "Film_ A1.mp4",
        true,
        1,
    ),
    ("motherless.xxx/A2", "motherless.xxx", "A2.png", false, 1),
    ("myzuka.ru/Song/15", "myzuka.club", "Song.mp3", true, 1),
    (
        "tour.naughtyamerica.com/scene/clip-12",
        "naughtyamerica.com",
        "clip-12.mp4",
        false,
        1,
    ),
    ("nhentai.net/g/8/1/", "nhentai.to", "8_1.webp", false, 1),
    (
        "ooe.orf.at/radio/stories/9/",
        "orf.at",
        "News.mp3",
        false,
        1,
    ),
    (
        "oncam.me/embed/12",
        "oncam.me",
        "Title.mp4",
        true,
        MAX_CHUNKS,
    ),
    (
        "www.123pan.com/s/ABC#fileID=4",
        "123pan.com",
        "item.bin",
        true,
        2,
    ),
    ("download.oxy.st/d/XYZ", "oxy.cloud", "test.zip", true, 1),
    (
        "e.pcloud.link/#page=publink&code=abc",
        "pcloud.com",
        "report.pdf",
        true,
        MAX_CHUNKS,
    ),
    ("paste2.org/P2", "paste2.org", "P2.txt", false, 1),
    (
        "www.pastebin.com/raw.php?i=PB",
        "pastebin.com",
        "PB.txt",
        false,
        1,
    ),
    (
        "members.pervcity.com/trailers/good-day.html",
        "pervcity.com",
        "good day.mp4",
        true,
        MAX_CHUNKS,
    ),
    (
        "app.photobucket.com/u/a/a/b-c/p/d-e",
        "photobucket.com",
        "photo.jpg",
        true,
        1,
    ),
    (
        "next.photobucket.com/u/a/a/b-c/p/f-a",
        "photobucket.com",
        "clip.mp4",
        true,
        1,
    ),
    (
        "m.dirtymovie.com/demo/11",
        "dirtymovie.com",
        "Movie.mp4",
        true,
        MAX_CHUNKS,
    ),
    (
        "wankz.com/embed/44",
        "wankz.com",
        "44.mp4",
        true,
        MAX_CHUNKS,
    ),
];
const MET: &str = "metart.com/api/download-media/0123456789ABCDEF0123456789ABCDEF/HD";
const DIRTY: &str = "de.mydirtyhobby.de/profil/12-a/videos/34-title";
const MISS: &str = "missav.com/dm1/en/demo-2";
#[test]
fn routing() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 521);
    let unique: std::collections::HashSet<_> = ALL_DOMAINS.iter().collect();
    assert_eq!(unique.len(), ALL_DOMAINS.len());
    for d in ALL_DOMAINS {
        assert_eq!(d.to_ascii_lowercase(), *d);
        assert!(!d.contains("decrypted"));
        if links::tube(d) && !matches!(*d, "contentadult.com" | "wankz.com") {
            assert!(is_file(&format!("http://m.{d}/test/123")), "{d}");
        }
    }
    for (raw, site) in CASES.iter().map(|c| (c.0, c.1)).chain([
        (MET, "metart.com"),
        (MISS, "missav.ws"),
        (DIRTY, "mydirtyhobby.com"),
        ("offcloud.com/", "offcloud.com"),
        ("contentadult.com/contentadult/42", "contentadult.com"),
    ]) {
        let url = format!("http://{raw}");
        assert_eq!(site_host(&url), Some(site), "{raw}");
        let canon = canonical(&url)?;
        assert!(canon.starts_with("https://"));
        assert_eq!(canonical(&canon)?, canon);
        assert_eq!(link_id(&url)?, link_id(&canon)?);
    }
    for (raw, expected) in [
        ("oncam.me/embed/12", "oncam.me/12/"),
        ("wankz.com/embed/44", "wankz.com/44"),
        ("myzuka.fm/Song/12", "myzuka.club/Song/12"),
        ("pastebin.com/dl/AB", "pastebin.com/AB"),
        ("123pan.com/s/key#fileID=5", "123pan.com/s/key#fileID=5"),
        (
            "u.pcloud.link/#page=publink&code=abc",
            "u.pcloud.link/publink/show?code=abc",
        ),
    ] {
        assert_eq!(
            canonical(&format!("http://{raw}"))?,
            format!("https://{expected}")
        );
    }
    for (raw, id) in [
        (DIRTY, "mydirtyhobby://video/34"),
        ("nhentai.net/g/1/2", "nhentai.to://1_2"),
        ("123pan.com/s/Key#fileID=12", "123pan.com://Key_12"),
        ("ooe.orf.at/radio/stories/7/", "orfmediathek://audio/7"),
        ("photobucket.com/u/me/a/a/p/b", "photobucket.com://b"),
    ] {
        assert_eq!(link_id(&format!("https://{raw}"))?, id);
    }
    for bad in [
        "oncam.me:9443/12",
        "user@pastebin.com/raw/abc",
        "pastebin.com.example.org/ab",
        "123pan.com/s/key#folderID=1",
        "nhentai.to/g/12/",
        "motherless.com/G123",
        "dirtymovie.com/a/embed/1",
        "contentadult.com/foo/1",
        "offcloud.com/account",
        "naughtyamericadecrypted.example/scene/name-1",
        "photobucket.com/u/user/a/a",
        "metart.com/api/download-media/123/HD",
        "www.orf.at/radio/stories/1/",
    ] {
        assert!(!is_file(&format!("https://{bad}")), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/A1" => {
            r#"mediatype = 'video'; <div class="media-meta-title"><h1>Film</h1> __fileurl = 'https://a.motherlessmedia.com/m.mp4'"#
        }
        "/A2" => r#"mediatype = 'image'; "https://images.motherlessmedia.com/images/a.png""#,
        "/Song/15" => r#"<h1>Song</h1>1,50 Мб "/Song/dl/15" "/Song/Play/bad""#,
        "/Song/dl/15" => {
            return (
                "302 Found\r\nLocation: https://cdn.myzuka.club/file.mp3",
                "",
            );
        }
        "/scene/clip-12" => r#"file: "https://example.naughtycdn.com/preview.mp4""#,
        "/g/8/1/" => r#"<img src="https://i.nhentai.net/galleries/8/1.webp">"#,
        "/radio/stories/9/" => r#"<div role="article"><h1>News</h1> data-audio="18""#,
        "/filehandler/static-api/json/current/data.json?file=18" => {
            r#"{"url":"https://bits.orf.at/news.mp3"}"#
        }
        "/12/" => r#"<h1 class="content-title">Title</h1>var f = ['1','2','3','4','5','6']"#,
        "/s/ABC" => {
            r#"window.g_initialProps = {"reslist":{"data":{"InfoList":[{"Type":0,"FileId":4,"FileName":"a","Size":4,"S3KeyFlag":"flag","Etag":"tag"}]}}};"#
        }
        p if p.starts_with("/a/api/share/download/info?")
            && h.contains("\"FileID\":4")
            && h.contains("\"S3keyFlag\":\"flag\"") =>
        {
            r#"{"code":0,"data":{"DownloadURL":"https://cdn.123pan.com/file?filename=item.bin"}}"#
        }
        "/d/XYZ" => {
            r#"<span class="text_font_text text-block__text" data-reactid="19">File <b>test.zip</b> /d/XYZ/1/abc"#
        }
        "/d/XYZ/1/abc" => "/get/0123456789abcdef012345",
        "/showpublink?code=abc" => {
            r#"{"result":0,"metadata":{"fileid":2,"size":4,"name":"report.pdf"}}"#
        }
        "/getpublinkdownload?code=abc&forcedownload=1&fileid=2" => {
            r#"{"result":0,"hosts":["cdn.pcloud.com"],"path":"/report.pdf"}"#
        }
        "/P2" => {
            r#"<ol class="highlight code"><li id='line-1'><div>a</div></li><li id='line-2'><div>b</div></li></ol>"#
        }
        "/PB" => "/report/PB <textarea>data</textarea>",
        "/trailers/good-day.html" => r#""/trailers/demo.mp4""#,
        "/api/graphql/v2" if h.contains("GetDirectVideoLinks") => {
            r#"{"data":{"getDirectVideoLinks":["https://cdn.photobucket.com/clip.mp4"]}}"#
        }
        "/api/graphql/v2" if h.contains("GetPublicImage") && h.contains("d-e") => {
            r#"{"data":{"getPublicImage":{"originalFilename":"photo.jpg","isVideoType":false,"originalImage":{"url":"https://cdn.photobucket.com/photo.jpg"}}}}"#
        }
        "/api/graphql/v2" if h.contains("GetPublicImage") && h.contains("f-a") => {
            r#"{"data":{"getPublicImage":{"originalFilename":"clip.mp4","isVideoType":true}}}"#
        }
        "/demo/11" => {
            r#"<title>Movie</title>{"240p":"https://dirtymovie.com/wrong","1080p":"https://movies.hostedtube.com/best.mp4"}"#
        }
        "/44" => r#"{"quality":"720p","url":"https://wankz.com/best.mp4"}"#,
        "/dm1/en/demo-2" => "dvdId: 'demo-2' <title>Video</title>",
        "/profil/12-a/videos/34-title" => r#"<h1 class="page-title pull-left">Title</h1>"#,
        "/clip.mp4" | "/photo.jpg" if h.contains("referer: https://cdn.photobucket.com/") => "data",
        "/m.mp4"
        | "/images/a.png"
        | "/file.mp3"
        | "/preview.mp4"
        | "/galleries/8/1.webp"
        | "/news.mp3"
        | "/filev.php?id=1&file_id=2&server=3&hash=4&expire=5&file=6"
        | "/file?filename=item.bin"
        | "/get/0123456789abcdef012345"
        | "/report.pdf"
        | "/dl/PB"
        | "/trailers/demo.mp4"
        | "/best.mp4" => "data",
        "/demo/20" => "g-recaptcha",
        "/demo/21" => "Free Video Limit Reached",
        "/demo/22" => r#""720p":"https://evil.test/file.mp4""#,
        "/demo/23" => r#""720p":"https://dirtymovie.com/file.m3u8""#,
        "/demo/24" => return ("429 Too Many Requests", ""),
        "/demo/25" => return ("302 Found\r\nLocation: https://other.test/page", ""),
        "/demo/26" => "<h3>Access Denied</h3>",
        "/demo/27" => "please wait 15 seconds",
        "/demo/28" => "was not found on this server",
        "/showpublink?code=locked" => r#"{"result":2258}"#,
        "/showpublink?code=removed" => r#"{"result":7002}"#,
        "/showpublink?code=owner" => r#"{"result":2003}"#,
        "/Protected" => "PostPasswordVerificationForm",
        "/AB" => "The member has deleted the upload",
        "/CD" => "Subscribers Only",
        "/Song/9" => return ("403 Forbidden", ""),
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
            .args(["--exact", "hosts_wave9_d::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W9D_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W9D_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name, resume, chunks) in CASES {
        let url = Url::parse(&format!("https://{raw}"))?;
        if mode == "offline" {
            assert_eq!(check(&url, &cancel), Err(Error::NotFound), "{raw}");
            assert_eq!(open(&url, &cancel).err(), Some(Error::NotFound), "{raw}");
            continue;
        }
        eprintln!("{raw}");
        let meta = check(&url, &cancel)?;
        assert_eq!(meta.site, site);
        assert_eq!(meta.name, name);
        let file = open(&url, &cancel)?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), link_id(url.as_str())?);
        assert_eq!(file.resumable(), resume);
        assert_eq!(file.max_chunks(100), chunks);
        if site == "myzuka.club" {
            assert_eq!(meta.size, Some(1_572_864));
        } else if !matches!(site, "photobucket.com" | "oxy.cloud") {
            assert_eq!(meta.size, Some(4));
        }
        let mut data = Vec::new();
        download(&url, &cancel)?
            .into_body()
            .read_to_end(&mut data)?;
        let expected = if site == "paste2.org" {
            b"a\r\nb"
        } else {
            b"data"
        };
        assert_eq!(&data, expected);
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        let r = open_range(&file, &headers)?;
        assert_eq!(r.status().as_u16(), if resume { 206 } else { 200 });
        data.clear();
        r.into_body().read_to_end(&mut data)?;
        let ranged: &[u8] = if resume { b"at" } else { expected };
        assert_eq!(data, ranged);
    }
    if mode == "online" {
        restrictions(&cancel)?;
    }
    Ok(())
}
fn restrictions(cancel: &CancelToken) -> Test {
    for (raw, e) in [
        (MET, Error::AccountRequired),
        (DIRTY, Error::AccountRequired),
        (MISS, Error::Unsupported),
        ("offcloud.com/", Error::AccountRequired),
        ("pervcity.com/scenes/clip.html", Error::AccountRequired),
        ("dirtymovie.com/demo/20", Error::CaptchaRequired),
        ("dirtymovie.com/demo/21", wait(10800)),
        ("dirtymovie.com/demo/22", Error::InvalidUrl),
        ("dirtymovie.com/demo/23", Error::Unsupported),
        ("dirtymovie.com/demo/24", Error::RateLimited(None)),
        ("dirtymovie.com/demo/25", Error::InvalidUrl),
        ("dirtymovie.com/demo/26", Error::AccountRequired),
        ("dirtymovie.com/demo/27", wait(15)),
        ("dirtymovie.com/demo/28", Error::NotFound),
        ("pcloud.com/publink/show?code=locked", Error::Restricted),
        ("pcloud.com/publink/show?code=removed", Error::NotFound),
        ("pcloud.com/publink/show?code=owner", Error::AccountRequired),
        ("pastebin.com/Protected", Error::Restricted),
        ("motherless.com/AB", Error::NotFound),
        ("motherless.com/CD", Error::AccountRequired),
        ("myzuka.club/Song/9", wait(7200)),
    ] {
        let url = Url::parse(&format!("https://{raw}"))?;
        assert_eq!(open(&url, cancel).err(), Some(e), "{raw}");
    }
    for (raw, title) in [(MISS, "Video.mp4"), (DIRTY, "Title.mp4")] {
        assert_eq!(
            check(&Url::parse(&format!("https://{raw}"))?, cancel)?.name,
            title
        );
    }
    let url = Url::parse("https://paste2.org/P2")?;
    let file = open(&url, cancel)?;
    cancel.cancel();
    assert_eq!(check(&url, cancel), Err(Error::Cancelled));
    assert_eq!(
        open_range(&file, &HeaderMap::new()).err(),
        Some(Error::Cancelled)
    );
    Ok(())
}
