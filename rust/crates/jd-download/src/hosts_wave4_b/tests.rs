use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    thread,
};
type Test = Result<(), Box<dyn std::error::Error>>;

const CASES: &[(&str, &str, &str, &str, &str)] = &[
    (
        "m.ok.ru/live/12-3",
        "ok.ru/video/12-3",
        "ok.ru",
        "12-3",
        "Clip.mp4",
    ),
    (
        "otr-files.de/?file=show.otr2",
        "otr-files.de/?file=show.otr2",
        "otr-files.de",
        "show.otr2",
        "show.otr2",
    ),
    (
        "www2.axfc.net/u/123&key=xyz",
        "www2.axfc.net/u/123",
        "axfc.net",
        "123",
        "ax.zip",
    ),
    (
        "hog.mobi/video/33_my_clip",
        "hog.mobi/video/33_my_clip",
        "hog.tv",
        "33",
        "my clip.mp4",
    ),
    (
        "sexu.site/44/",
        "sexu.site/44/",
        "sexu.com",
        "44",
        "Title.mp4",
    ),
    (
        "116pan.xyz/f/aB3456",
        "116pan.xyz/f/aB3456",
        "116pan.xyz",
        "aB3456",
        "item.zip",
    ),
    (
        "media2.giphy.com/media/Q2",
        "giphy.com/gifs/Q2",
        "giphy.com",
        "Q2",
        "Wave.gif",
    ),
    (
        "emload.al/v2/file/ID_2/a",
        "emload.al/v2/file/ID_2/a",
        "emload.com",
        "ID_2",
        "file.zip",
    ),
    (
        "hotpic.me/i/ABC",
        "hotpic.me/i/ABC",
        "hotpic.cc",
        "ABC",
        "photo.jpg",
    ),
    (
        "moguwp.com/file/a-B",
        "moguwp.com/file/a-B",
        "moguwp.com",
        "a-B",
        "pkg.zip",
    ),
    (
        "toplik.pl/ab12cd34/x",
        "toplik.pl/ab12cd34/x",
        "toplik.pl",
        "ab12cd34",
        "film.mp4",
    ),
    (
        "myspace.com/user/video/test/9",
        "myspace.com/user/video/test/9",
        "vids.myspace.com",
        "",
        "Sample.mp4",
    ),
    (
        "bluevideos.net/my-film.html",
        "bluevideos.net/my-film.html",
        "filmexnxx.net",
        "",
        "my film.mp4",
    ),
    (
        "sfmlab.com/project/mirror/download/a-b/",
        "sfmlab.com/project/mirror/download/a-b/",
        "sfmlab.com",
        "a-b",
        "model.zip",
    ),
    (
        "upfiles.io/AbC",
        "upfiles.com/AbC",
        "upfiles.com",
        "AbC",
        "doc.zip",
    ),
    (
        "jpg.church/img/08.Xy",
        "goonbox.cr/img/08.Xy",
        "goonbox.cr",
        "08.Xy",
        "img.jpg",
    ),
];

#[test]
fn urls() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 56);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 56);
    for &(raw, canon, site, fid, _) in CASES {
        let url = format!("http://{raw}");
        assert!(is_file(&url), "{raw}");
        assert_eq!(canonical(&url)?, format!("https://{canon}"));
        assert_eq!(site_host(&url), Some(site));
        assert_eq!(
            link_id(&url)?,
            if fid.is_empty() {
                url
            } else {
                format!("{site}://{fid}")
            }
        );
    }
    for bad in [
        "ok.ru/video/1/x",
        "user@ok.ru/video/1",
        "hg.hog.tv/video/1_x",
        "hotpic.cc.evil/i/x",
        "upfiles.io/a",
        "toplik.pl/123",
        "116pan.xyz/f/123",
        "myspace.com/video/test/9x",
        "axfc.net:42/u/1",
        "jpg.church/img/",
        "open3dlab.com/project/file/download/1/abc",
    ] {
        assert!(!is_file(&format!("https://{bad}")), "{bad}");
    }
    assert!(is_file(
        "https://mediaservices.myspace.com/services/media/embed.aspx/m=3"
    ));
    assert_eq!(
        canonical("https://mediaservices.myspace.com/services/media/embed.aspx/m=3")?,
        "https://myspace.com/video/3"
    );
    assert!(is_file("https://axfc.net/uploader/abc/so/321.zip"));
    assert_eq!(
        link_id("https://giphy.com/gifs/a-title-XYZ")?,
        "giphy.com://a-title-"
    );
    Ok(())
}

fn route(path: &str, body: &str) -> &'static str {
    match path {
        "/video/12-3" => {
            r#"<div data-module='OKVideo' data-options='{"flashvars":{"metadata":{"movie":{"title":"Clip"},"videos":[{"name":"mobile","url":"/bad"},{"name":"hd","url":"/media"}]}}}'></div>"#
        }
        "/?file=show.otr2" => {
            r#"<a href="/index.php?option=com_content&amp;task=view&amp;id=1&amp;Itemid=2&amp;server=3&amp;f=show.otr2">"#
        }
        "/index.php?option=com_content&task=view&id=1&Itemid=2&server=3&f=show.otr2" => {
            r#""https://otr-files.net/dl-slot/1/key/show.otr2""#
        }
        "/u/123" => {
            r#"<h2>Download 123.zip (ax.zip)</h2><form action="/dl2.pl" method="post"><input name="keyword"></form>"#
        }
        "/dl2.pl" if body == "keyword=xyz" => r#"<a href="/next">＜ Download"#,
        "/next" => r#"<a href="/media">To start download"#,
        "/video/33_my_clip" => {
            r#"sources:[{"file":"/bad","label":"240p"},{"file":"/media","label":720}]"#
        }
        "/44/" => "<title>Title</title>",
        "/api/video-info" if body == "videoId=44" => r#"{"downloadUrl":"/media"}"#,
        "/f/aB3456" => {
            r#"<meta name="csrf-token" content="t"><div data-page="{&quot;props&quot;:{&quot;file&quot;:{&quot;file_name&quot;:&quot;item&quot;,&quot;file_extension&quot;:&quot;zip&quot;,&quot;file_short_url&quot;:&quot;aB3456&quot;,&quot;file_size&quot;:4}}}">"#
        }
        "/f/aB3456/generate-download"
            if body.contains(r#""captcha":"sample""#) && body.contains(r#""_token":"t""#) =>
        {
            r#"{"download_url":"/media"}"#
        }
        "/gifs/Q2" => "landing",
        "/services/oembed?url=https%3A%2F%2Fgiphy.com%2Fgifs%2FQ2" => {
            r#"{"title":"Wave - Find & Share on GIPHY","url":"https://media.giphy.com/media"}"#
        }
        "/v2/file/ID_2/a" => {
            r#"<div class="filename wordwrap">file.zip</div><span class="filesize">4 B</span><a data-srv="https://emload.com/" data-dl="key">"#
        }
        "/i/ABC" => r#"<title>photo</title><a id="download-button" data-media="/photo.jpg">"#,
        "/file/a-B" => r#"<span id="filename">pkg.zip</span>comm_link: 'https://moguwp.com/media'"#,
        "/ab12cd34/x" => r#"<h4>film.mp4</h4><source src="/media?preview=1" type="video/mp4">"#,
        "/user/video/test/9" => {
            r#"<meta property="og:title" content="Sample Video by user">"mp4StreamUrl":"/media""#
        }
        "/my-film.html" => r#"<source src="/media" type="video/mp4">"#,
        "/project/mirror/download/a-b/" => {
            r#"<h3>You are about to download "model.zip"</h3>window.location = "https://sfmlab.com/media""#
        }
        "/AbC" if body.is_empty() => {
            r#"<div class="file-title text">doc.zip</div><meta name="csrf-token" content="token">"#
        }
        "/AbC" if body == "_token=token&download_type=free" => {
            r#"<script id="app-config">{}</script>"#
        }
        "/AbC" if body == "_token=token&action=captcha" => {
            r#"<input name="view_form_data" value="key"><span class="timer-value">0</span>"#
        }
        "/api/images/Xy" => {
            r#"{"image":{"original_filename":"img.jpg","original_url":"/media","size_bytes":4}}"#
        }
        "/i/unsafe" => r#"<title>a/b</title><a id="main-image" src="/redirect">"#,
        "/i/html" => r#"<a id="main-image" src="/bad">"#,
        "/video/777" => "Access to this video has been restricted",
        "/video/888" => {
            r#"<div data-module='OKVideo' data-options='{"flashvars":{"metadata":{"hlsManifestUrl":"/a.m3u8"}}}'></div>"#
        }
        "/file/limited" => "Your bandwidth quota exceeded",
        "/deadbeef" => {
            r#"<form><input name="csrf_token"><span class="cf-turnstile"></span></form>"#
        }
        "/file/paid" => "This link only for premium",
        "/api/images/Gone" => r#"{"is_deleted":true}"#,
        "/bad" => "<html>Error</html>",
        _ => "",
    }
}

fn serve(mut stream: TcpStream, offline: bool) -> io::Result<()> {
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or_default();
    let mut len = 0;
    let mut cookie = false;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" {
            break;
        }
        if let Some(s) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = s.trim().parse().unwrap_or_default();
        }
        cookie |= h.contains("session=ok");
    }
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes)?;
    let body = String::from_utf8_lossy(&bytes);
    let data = route(path, &body);
    let (status, mime, content) = if offline {
        ("404 Not Found", "text/html", "missing")
    } else if matches!(
        path,
        "/media" | "/photo.jpg" | "/download.php?accesstoken=key" | "/dl-slot/1/key/show.otr2"
    ) || path == "/file/go" && cookie && body == "_token=token&view_form_data=key"
    {
        ("200 OK", "application/octet-stream", "data")
    } else if path == "/redirect" {
        (
            "302 Found\r\nLocation: https://moguwp.com/media",
            "text/html",
            "",
        )
    } else if data.is_empty() {
        ("500 Error", "text/html", "unexpected")
    } else {
        ("200 OK", "text/html", data)
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nSet-Cookie: session=ok; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{content}",
        content.len()
    )
}

#[test]
fn loopback() -> Test {
    if let Ok(mode) = std::env::var("JD_WAVE4_B_TEST_MODE") {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        return exercise(mode == "offline");
    }
    for mode in ["online_fixture", "offline"] {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?;
        let handle = thread::spawn(move || -> io::Result<()> {
            for stream in listener.incoming() {
                let stream = stream?;
                if stream.peek(&mut [0])? == 0 {
                    break;
                }
                serve(stream, mode == "offline")?;
            }
            Ok(())
        });
        let status = Command::new(std::env::current_exe()?)
            .env(LOOPBACK_VAR, address.port().to_string())
            .env("JD_WAVE4_B_TEST_MODE", mode)
            .args(["--exact", "hosts_wave4_b::tests::loopback", "--nocapture"])
            .status()?;
        drop(TcpStream::connect(address)?);
        handle
            .join()
            .map_err(|_| io::Error::other("server failed"))??;
        assert!(status.success());
    }
    Ok(())
}

fn exercise(offline: bool) -> Test {
    let cancel = CancelToken::default();
    let client = Client::new()?;
    for &(raw, _, site, _, name) in CASES {
        let url = Url::parse(&format!("https://{raw}"))?;
        let info = File::check(&url, &cancel);
        if offline {
            assert_eq!(info, Err(Error::NotFound), "{raw}");
            continue;
        }
        let info = info.map_err(|e| format!("{raw}: {e}"))?;
        assert_eq!(info.name, name, "{raw}");
        if matches!(
            site,
            "hog.tv"
                | "sexu.com"
                | "giphy.com"
                | "hotpic.cc"
                | "sfmlab.com"
                | "116pan.xyz"
                | "emload.com"
                | "goonbox.cr"
        ) {
            assert_eq!(info.size, Some(4), "{raw}");
        }
        let file = if site == "116pan.xyz" {
            assert!(matches!(
                File::resolve(&url, &cancel),
                Err(Error::CaptchaRequired)
            ));
            File::with_captcha(&url, &cancel, "sample")?
        } else {
            File::resolve(&url, &cancel).map_err(|e| format!("{raw}: {e}"))?
        };
        assert_eq!(file.id(), info.id);
        assert_eq!(file.name(), name);
        assert_eq!(file.resumable(), info.resumable);
        assert_eq!(file.max_chunks(99), info.max_chunks);
        let mut data = String::new();
        file.get(&client, &HeaderMap::new())
            .map_err(|e| format!("{raw}: {e}"))?
            .into_body()
            .read_to_string(&mut data)?;
        assert_eq!(data, "data");
    }
    if !offline {
        for (raw, err) in [
            ("ok.ru/video/777", Error::Restricted),
            ("ok.ru/video/888", Error::Unsupported),
            ("emload.com/file/paid", Error::AccountRequired),
            ("emload.com/file/limited", Error::RateLimited(None)),
            ("goonbox.cr/img/Gone", Error::NotFound),
        ] {
            assert_eq!(
                check(&Url::parse(&format!("https://{raw}"))?, &cancel),
                Err(err)
            );
        }
        assert!(matches!(
            File::resolve(&Url::parse("https://toplik.pl/deadbeef")?, &cancel),
            Err(Error::CaptchaRequired)
        ));
        for slug in ["unsafe", "html"] {
            let file = File::open(
                &Url::parse(&format!("https://hotpic.cc/i/{slug}"))?,
                &cancel,
            )?;
            assert!(!file.name().contains('/'));
            assert!(file.get(&client, &HeaderMap::new()).is_err());
        }
    }
    Ok(())
}
