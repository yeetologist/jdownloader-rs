use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://download.microsoft.com/download/bin",
        "microsoft.com",
        "",
        "item.exe",
    ),
    (
        "https://www.lololyrics.com/free-2",
        "lololyrics.com",
        "2",
        "Song.mp3",
    ),
    ("https://postimg.cc/Img", "postimages.org", "Img", "Pic.png"),
    (
        "https://www.soundclick.com/music/songInfo.cfm?songID=4",
        "soundclick.com",
        "4",
        "Pop.mp3",
    ),
    ("https://sfile.mobi/Ab5", "sfile.mobi", "Ab5", "Doc.zip"),
    (
        "https://www.72dj.com/down/6.htm",
        "72dj.com",
        "6",
        "Dance.mp3",
    ),
    (
        "http://videoboxdecrypted.com/decryptedscene/7",
        "videobox.com",
        "",
        "",
    ),
    (
        "https://files.rufox.ru/?Act=byCategory&k=abc",
        "rufox.ru",
        "",
        "Doc.pdf",
    ),
    ("https://video.rufox.ru/play/8", "rufox.ru", "", "Film.mp4"),
    (
        "https://newhit.me/Media-page-9.html",
        "primemusic.ru",
        "",
        "Hit.mp3",
    ),
    (
        "https://alphatv.gr/show/?vtype=clip&vid=10&showId=24",
        "alphatv.gr",
        "10",
        "2025-02-03_alphatv_Show.mp4",
    ),
    (
        "https://i.snipboard.io/Cap.jpg",
        "snipboard.io",
        "Cap",
        "Cap.png",
    ),
    (
        "https://nfomation.net/info/12.read.nfo",
        "nfomation.net",
        "12",
        "read.nfo",
    ),
    (
        "https://mixupload.com/en/track/item-13",
        "mixupload.org",
        "13",
        "Me - Track.mp3",
    ),
    (
        "https://megafile.cc/d/ABC14/file",
        "megafiles.io",
        "ABC14",
        "file.zip",
    ),
    ("https://hostr.co/abc15", "hostr.co", "abc15", "test.bin"),
    (
        "https://nippyfile.com/v/test16",
        "nippyfile.com",
        "test16",
        "Sample.rar",
    ),
];
#[test]
fn routes() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        33
    );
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
        assert!(!is_file(&raw.replacen("://", "://x.invalid@", 1)));
    }
    for (input, i) in [
        ("http://lololyrics.com/ftdownload.php?download&id=2", 1),
        (
            "https://soundclick.com/html5/v4/player.cfm?bandID=3&songID=4",
            3,
        ),
        ("http://72dj.com/play/6.htm", 5),
        ("http://files.rufox.ru/?k=abc", 7),
        ("http://snag.gy/Cap.jpg", 11),
        ("http://localhostr.com/abc15", 15),
    ] {
        assert_eq!(canonical(input)?, CASES[i].0);
    }
    for raw in [
        "https://download.microsoft.com/wrong/a",
        "https://postimg.cc/gallery123",
        "https://sfile.mobi/loads12",
        "https://videoboxdecrypted.com/decryptedscene/2",
        "https://rufox.ru/play/8",
        "https://hostr.co:7777/abc",
        "https://hostr.co.evil.test/abc",
        "https://localhostr.com/a/b",
        "https://nippyfile.com/v/",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(path: &str, h: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/download/bin" => {
            return (
                "200 OK\r\nContent-Disposition: attachment; filename=item.exe",
                "data",
            );
        }
        "/free-2" => {
            r#"<meta property="og:title" content="Free Song (Download)"><a href="/ftdownload.php?download&id=2">"#
        }
        "/Img" => {
            r#"<div class="imagename">Pic.jpg</div><a id="download" title="2 x 2 - PNG 4 B" href="https://i.postimg.cc/file.png?dl=1">"#
        }
        "/music/songInfo.cfm?songID=4&popup=true" => {
            r#"<div id="sclkArtist_songInfo_title">Pop</div><div class="songinfo_metaBlock_labels">MP3</div><div>MP3 4 B</div>"#
        }
        "/utils_download/download_songDeliver.cfm?songID=4&ppID=0&selectLevel=160"
            if h.contains(
                "referer: https://www.soundclick.com/utils_download/download_song.cfm?id=4",
            ) =>
        {
            "<html>no delivery</html>"
        }
        p if p.starts_with("/playerV5/panels/audioStream.cfm?songID=4&r=0.") => "data",
        "/Ab5" => r#"title: 'Download Doc.zip' <a href="/download/Ab5/go">Download File (4 B)</a>"#,
        "/download/Ab5/go" => r#""/download/51/my?x=y" '&k='+'abc'"#,
        "/play/6.htm" if !h.contains("r=23") => {
            return (
                "200 OK\r\nSet-Cookie: secret=123; Path=/\r\nSet-Cookie: token=abc; Path=/",
                "retry",
            );
        }
        "/play/6.htm" if h.contains("t=abc") => r#"var p_n="Dance"; danceFilePath="mix""#,
        "/down/6.htm" => "stream",
        "/?Act=byCategory&k=abc" => {
            r#"<h2 class="fileName">Doc.pdf</h2><tr class="info"> <td>&nbsp;</td> <td>4 Б</td>"/download/0123456789abcdef0123456789abcdef""#
        }
        "/play/8" => {
            r#"<b itemprop="name">Film</b><b class="size_video">4 Б</b>"https://video.rufox.ru/code/8""#
        }
        "/code/8" => "video_XyZ",
        "/Media-page-9.html" => "<h2>Слушать Hit онлайн</h2><b>Размер:</b>4 B</span>",
        "/Media-download-9.html" => {
            return ("302 Found\r\nLocation: https://cdn.newhit.me/item.mp3", "");
        }
        "/ajax/Isobar.AlphaTv.Components.PopUpVideo.PopUpVideo.PlayMedia/?vid=10&showId=24"
            if h.contains("x-requested-with: xmlhttprequest") =>
        {
            r#"<div id="currentVideoTitle">Show</div><div id="currentvideourl" data-plugin-player="{&quot;url&quot;:&quot;https://cdn.alphatv.gr/20250203_Show.mp4&quot;}">"#
        }
        "/info/12.read.nfo" => r#""/download/12/read.nfo""#,
        "/en/track/item-13" => "p.playTrackId(130)",
        "/player/getTrackInfo/130" => r#"{"artist":"Me","title":"Track"}"#,
        "/d/ABC14/file" => {
            r#"<h2 class="text-center">file.zip</h2><a href="/abc/download">Download (4 B)</a>"#
        }
        "/abc15" => {
            r#"<title>Download test.bin - Hostr</title><span class="filesize">4 B</span>"/file/item""#
        }
        "/v/test16" => r#"<li>Name: Sample.rar</li><li>Size: 4 B</li>"/d/abc/item""#,
        "/Cap.jpg"
        | "/ftdownload.php?download&id=2"
        | "/file.png?dl=1"
        | "/download/51/my?x=y&k=abc"
        | "/m4adj/mix.m4a"
        | "/download/0123456789abcdef0123456789abcdef"
        | "/video/video_XyZ.mp4"
        | "/item.mp3"
        | "/20250203_Show.mp4"
        | "/download/12/read.nfo"
        | "/player/play/130/0/track.mp3"
        | "/abc/download"
        | "/file/item?warning=on"
        | "/d/abc/item" => "data",
        "/v/captcha" => "g-recaptcha",
        "/v/deny" => "access denied",
        "/v/account" => "premium only",
        "/v/wait" => "please wait 12 seconds",
        "/v/busy" => "Download is temporarily unavailable",
        "/v/bad" => r#""/d/abc/bad""#,
        "/v/html" => r#""/d/abc/html""#,
        "/v/hls" => r#""/d/abc/hls""#,
        "/d/abc/bad" => return ("302 Found\r\nLocation: https://evil.test/file", ""),
        "/d/abc/html" => "<html>bad</html>",
        "/d/abc/hls" => "#EXTM3U",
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
    let (mut code, mut body) = if offline {
        ("404 Missing", "")
    } else {
        fixture(path, &h)
    };
    if body == "data" && h.contains("range: bytes=1-2") {
        code = "206 Partial Content\r\nContent-Range: bytes 1-2/4";
        body = "at";
    }
    let mime = if path == "/Cap.jpg" {
        "image/png"
    } else {
        "application/octet-stream"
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
            .args(["--exact", "hosts_wave7_b::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W7B_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W7B_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    let net = Net::new()?;
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(raw)?;
        if site == "videobox.com" {
            assert_eq!(check(&url, &cancel), Err(Error::AccountRequired));
            assert_eq!(
                File::resolve(&url, &cancel).err(),
                Some(Error::AccountRequired)
            );
            continue;
        }
        if mode == "offline" {
            assert_eq!(
                File::resolve(&url, &cancel).err(),
                Some(Error::NotFound),
                "{site}"
            );
            continue;
        }
        let result = check(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let info = result?;
        assert_eq!(info.site, site);
        assert_eq!(info.name, name, "{raw}");
        assert_eq!(info.canonical, raw);
        let key = link_id(raw)?;
        assert_eq!(info.id, key);
        let size = match site {
            "72dj.com" | "nfomation.net" | "alphatv.gr" => None,
            _ => Some(4),
        };
        assert_eq!(info.size, size, "{site}");
        let result = File::resolve(&url, &cancel);
        assert!(result.is_ok(), "{site} {:?}", result.err());
        let file = result?;
        assert_eq!(file.id(), key);
        assert_eq!(file.name(), name);
        assert_eq!(file.size(), size);
        assert_eq!(
            file.resumable(),
            !matches!(site, "megafiles.io" | "snipboard.io")
        );
        assert_eq!(file.max_chunks(1000), info.max_chunks);
        let mut data = Vec::new();
        file.fetch(&net, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut data)?;
        assert_eq!(data, b"data", "{site}");
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=1-2"));
        data.clear();
        file.get(&Client::new()?, &headers)?
            .into_body()
            .read_to_end(&mut data)?;
        let expected: &[u8] = if file.resumable() { b"at" } else { b"data" };
        assert_eq!(data, expected, "{site}");
    }
    if mode == "online" {
        errors(&net, &cancel)?;
    }
    Ok(())
}

fn errors(net: &Net, cancel: &CancelToken) -> Test {
    for (id, e) in [
        ("captcha", Error::CaptchaRequired),
        ("deny", Error::Restricted),
        ("account", Error::AccountRequired),
        ("wait", wait(12)),
        ("busy", Error::RateLimited(None)),
    ] {
        let u = Url::parse(&format!("https://nippyfile.com/v/{id}"))?;
        assert_eq!(File::resolve(&u, cancel).err(), Some(e));
    }
    for (id, e) in [
        ("bad", Error::InvalidUrl),
        ("html", Error::Protocol),
        ("hls", Error::Unsupported),
    ] {
        let u = Url::parse(&format!("https://nippyfile.com/v/{id}"))?;
        let f = File::open(net, &u, cancel)?;
        assert_eq!(f.download(net, &HeaderMap::new()).err(), Some(e));
    }
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        check(&Url::parse(CASES[0].0)?, &token),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn aliases_and_safety() -> Test {
    for (host, path, site) in [
        (
            "download.windowsupdate.com",
            "/c/update.msu",
            "microsoft.com",
        ),
        ("postlmg.cc", "/pic", "postimages.org"),
        ("postimages.org", "/pic", "postimages.org"),
        (
            "www.soundclick.com",
            "/bands/page_songInfo.cfm?songID=1",
            "soundclick.com",
        ),
        ("www.i.new-hits.ru", "/Media-page-7.html", "primemusic.ru"),
        ("megafiles.io", "/d/XYZ/slug", "megafiles.io"),
        ("mixupload.org", "/track/song-9", "mixupload.org"),
    ] {
        let raw = format!("http://{host}{path}");
        assert_eq!(site_host(&raw), Some(site));
        assert_eq!(link_id(&canonical(&raw)?)?, link_id(&raw)?);
    }
    for host in [
        "primemusic.ru",
        "primemusic.cc",
        "primemusic.me",
        "prime-music.net",
        "freshmusic.club",
        "newhit.me",
        "new-hits.ru",
    ] {
        assert_eq!(
            site_host(&format!("https://{host}/Media-page-4.html")),
            Some("primemusic.ru")
        );
    }
    for host in [
        "nippyshare.com",
        "nippyspace.com",
        "nippyfile.com",
        "yolobit.com",
    ] {
        assert_eq!(
            link_id(&format!("http://{host}/v/abc"))?,
            format!("{host}://abc")
        );
    }
    assert_eq!(
        link_id("https://alphatv.gr/show/?vtype=x&vid=123")?,
        "alphatv.gr://123"
    );
    for raw in [
        "https://mp372dj.lianzhixiu.com:37374/m4adj/file",
        "https://mp372dj.lianzhixiu.com:37373/other/file",
        "https://www.72dj.com:37373/m4adj/file",
        "https://postimg.cc/file",
    ] {
        assert_eq!(
            validate("72dj.com", &Url::parse(raw)?),
            Err(Error::InvalidUrl)
        );
    }
    assert_eq!(filename("../bad:name.bin")?, ".._bad_name.bin");
    assert_eq!(filename(".."), Err(Error::Protocol));
    Ok(())
}
