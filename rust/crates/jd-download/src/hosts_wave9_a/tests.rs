use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const FREE: &[(&str, &str, &str)] = &[
    (
        "https://cdn.ardmediathek.de/show.mp4",
        "ardmediathek.de",
        "show.mp4",
    ),
    ("https://ndr.de/show.xml", "ndr.de", "show.xml"),
    (
        "https://www2.adrive.com/public/ABC",
        "adrive.com",
        "doc.pdf",
    ),
    (
        "https://amazon.de/clouddrive/share/ABC",
        "amazon.de",
        "Report.xlsx",
    ),
    (
        "https://amazon.com/clouddrive/share?s=abc",
        "amazon.com",
        "Notes.txt",
    ),
    ("https://anotepad.com/notes/a1", "anotepad.com", "A & B.txt"),
    ("https://aparat.com/v/AbC", "aparat.com", "Film_720p.mp4"),
    (
        "https://archivebate.com/watch/8",
        "archivebate.com",
        "Title.mp4",
    ),
    (
        "https://badoinkvr.com/videos/some_name-9/",
        "badoinkvr.com",
        "9_some name.mp4",
    ),
    (
        "https://povr.com/members/vr/preview-99",
        "povr.com",
        "99_preview.mp4",
    ),
    ("https://videosz.com/video/10/clip", "bang.com", "Clip.mp4"),
    (
        "https://bangbrothers.net/video11/new",
        "bangbros.com",
        "Preview.mp4",
    ),
    (
        "https://baseshare.com/songs/embed/id/12",
        "baseshare.com",
        "A - Song.mp3",
    ),
    (
        "https://www.blockfilestore.com/api/download?id=ab-14",
        "blockfilestore.com",
        "File.zip",
    ),
    (
        "https://pics.booru.org/index.php?page=post&s=view&id=15",
        "booru.org",
        "15_Test.png",
    ),
    (
        "https://camelstyle.net/video/some-video",
        "burningcamel.com",
        "_video_some video.mp4",
    ),
    (
        "https://bzzhr.to/abcdefghijkl",
        "buzzheavier.com",
        "Notes.zip",
    ),
    (
        "https://fuckingfast.net/abcdefghijkm",
        "fuckingfast.net",
        "Notes.zip",
    ),
];
const PAID: &[(&str, &str)] = &[
    ("https://abbywinters.com/a/b/c/video/ABC", "abbywinters.com"),
    (
        "https://adultempire.com/unlimited/4/title.html",
        "adultempire.com",
    ),
    (
        "https://adultempire.com/gw/player/?item_id=4",
        "adultempire.com",
    ),
    ("https://members.mygf.com/product/3/movie/4", "mygf.com"),
    (
        "https://members.bangbros.com/product/3/movie/4",
        "bangbros.com",
    ),
    ("https://bentbox.co/box_view?Box13", "bentbox.co"),
    (
        "https://camvault.to/cloud/file/ABC+%2F/123==",
        "camvault.xyz",
    ),
];
#[test]
fn routing() -> Test {
    let domains = ALL_DOMAINS.iter().collect::<std::collections::HashSet<_>>();
    assert_eq!(domains.len(), 53);
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    for d in domains {
        assert_eq!(d.to_ascii_lowercase(), *d);
        assert!(!d.contains("decrypted"));
    }
    for (raw, site) in FREE
        .iter()
        .map(|&(r, s, _)| (r, s))
        .chain(PAID.iter().copied())
    {
        assert_eq!(site_host(raw), Some(site), "{raw}");
        assert_eq!(canonical(&raw.replace("https:", "http:"))?, raw);
        assert_eq!(canonical(&format!("{raw}#fragment"))?, raw);
    }
    assert_eq!(canonical("http://archivebate.cc/embed/8")?, FREE[7].0);
    assert_eq!(
        canonical("https://blockfilestore.com/down/ab-14")?,
        FREE[13].0
    );
    assert_eq!(link_id(FREE[2].0)?, "adrivecom://ABC");
    assert_eq!(link_id(FREE[8].0)?, "badoinkvr.com://video/9");
    assert_eq!(
        link_id(FREE[12].0)?,
        link_id("https://baseshare.com/a/songs/b/12/")?
    );
    assert_eq!(link_id(FREE[14].0)?, "booru.org://15");
    assert!(is_file("https://burningcamel.com/2026/01/01/clip/"));
    for raw in [
        "https://amazondecrypted.com/123",
        "https://camvault.xyz/cloud/",
        "https://aparat.com/playlist/2",
        "https://user@aparat.com/v/abc",
        "https://bzzhr.co/short",
        "https://booru.org/index.php?page=post&s=list&id=1",
        "https://blockfilestore.com/folder/aa",
        "https://anotepad.com:555/notes/1",
        "https://evil.aparat.com/v/abc",
        "https://bangbrosold.com/video1/clip",
        "https://ardmediathek.de/video/episode",
    ] {
        assert!(!is_file(raw), "{raw}");
    }
    Ok(())
}
fn fixture(path: &str) -> (&'static str, &'static str) {
    let body = match path {
        "/public/DEF" => r#"<iframe src="https://www2.adrive.com/public/DEF.html">"#,
        "/public/DEF.html" => r#"<a id="startdownload" href="/public/view/abc">"#,
        "/geo.mp4" => {
            return (
                "200 OK\r\nETag: \"cc135f46ae35ba958d6f753790a1a76b:1507796934\"",
                "data",
            );
        }
        "/public/ABC" => r#"<iframe src="https://www2.adrive.com/public/view/abc">"#,
        "/public/view/abc" => {
            return (
                "200 OK\r\nContent-Disposition: attachment; filename=\"doc.pdf\"",
                "data",
            );
        }
        "/drive/v1/shares/ABC?shareId=ABC&resourceVersion=V2&ContentType=JSON&asset=ALL" => {
            r#"{"nodeInfo":{"kind":"FILE","name":"Report.xlsx","tempLink":"https://files.amazon.de/data","contentProperties":{"size":4}}}"#
        }
        "/clouddrive/share?s=abc" => {
            r#"fileName = "Notes.txt" fSize = "4" downloadUrl: encodeURI("/data")"#
        }
        "/notes/a1" => {
            r#"<span class="note_title"> A &amp; B </span><div class="plaintext">data</div>"#
        }
        "/api/fa/v1/video/video/show/videohash/AbC?pr=1&mf=1" => {
            r#"{"data":{"type":"VideoShow","attributes":{"title":"Film","file_link_all":[{"profile":"360p","urls":["/wrong"]},{"profile":"720p","urls":["https://cdn.aparat.cloud/data"]}]}}}"#
        }
        "/watch/8" => "<title>Title, Archivebate</title>",
        "/embed/8" => {
            r#"<source src="https://archivebate.com/test.m3u8" type="application/x-mpegURL">"#
        }
        "/videos/some_name-9/" => "9/trailer/",
        "/videos/some_name-9/trailer/" => {
            r#"<source src="/wrong" type="video/mp4"><source src="/data" type="video/mp4">"#
        }
        "/members/vr/preview-99" => "https://cdn.povr.com/show.mp4",
        "/video/10/clip" => {
            r#"<script type="application/ld+json">{"@type":"VideoObject","name":"Clip","contentUrl":"/data"}</script>"#
        }
        "/video11/new" => {
            "<h1 class=\"desTxt-hed\">Preview</h1>var videoLink = 'https://bangbros.com/data';"
        }
        "/songs/embed/id/12" => r#"<a href="https://baseshare.com/a/songs/b/12/">"#,
        "/a/songs/b/12/" => r#"<h1>A</h1><h2>Song</h2><audio src="/uploads/songs/song.mp3">"#,
        "/api/file/get-public-file?fileId=ab-14" => {
            r#"{"result":{"name":"File.zip","size":4,"url":"/data"}}"#
        }
        "/index.php?page=post&s=view&id=15" => {
            r#"<html><head><title>Test</title></head><body><img src="https://img.booru.org/test.png" id="image"></body></html>"#
        }
        "/video/some-video" => {
            r#"createPlayer("https://burningcamel.com/media/videos/movie.mp4","http://burningcamel.com/poster","abc")"#
        }
        "/abcdefghijkl" | "/abcdefghijkm" => {
            r#"<meta name="title" content="Notes.zip">Size - 4 B | Views - 7"#
        }
        "/abcdefghijkl/download" => return ("200 OK\r\nHx-Redirect: /data", ""),
        "/abcdefghijkm/download" => r#"<a hx-get="/data/download">"#,
        "/br-fernsehen-tafel_E.mp4"
        | "/data"
        | "/data/download"
        | "/show.mp4"
        | "/show.xml"
        | "/uploads/songs/song.mp3"
        | "/test.png"
        | "/media/videos/movie.mp4?start=0&id=videoplayer&client=FLASH%20WIN%2010,3,181,26&version=4.2.95&width=662&token=abc" => {
            "data"
        }
        "/notes/hidden" => "This note either is private or has been deleted",
        "/watch/9" => ">This video has been deleted",
        "/notes/captcha" => "g-recaptcha",
        "/notes/wait" => "please wait 12 seconds",
        "/notes/deny" => "access denied",
        "/notes/busy" => return ("429 Too Many Requests", ""),
        "/api/file/get-public-file?fileId=a" => r#"{"result":null}"#,
        "/api/file/get-public-file?fileId=b" => {
            r#"{"result":{"name":"evil","url":"https://evil.test/file"}}"#
        }
        "/api/file/get-public-file?fileId=c" => r#"{"result":{"name":"bad","url":"/list.m3u8"}}"#,
        "/api/file/get-public-file?fileId=d" => r#"{"result":{"name":"gone","url":"/missing"}}"#,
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
        fixture(path)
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
            .args(["--exact", "hosts_wave9_a::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W9A_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W9A_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, name) in FREE {
        let url = Url::parse(raw)?;
        if mode == "offline" {
            assert_eq!(check(&url, &cancel), Err(Error::NotFound), "{raw}");
            assert_eq!(open(&url, &cancel).err(), Some(Error::NotFound), "{raw}");
            continue;
        }
        let result = info(&url, &cancel);
        assert!(result.is_ok(), "{raw} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{raw}");
        assert_eq!(meta.site, site);
        assert_eq!(meta.id, link_id(raw)?);
        assert_eq!(meta.canonical, raw);
        if site == "archivebate.com" {
            assert_eq!(open(&url, &cancel).err(), Some(Error::Unsupported));
            continue;
        }
        assert_eq!(
            meta.size,
            if matches!(site, "baseshare.com" | "anotepad.com" | "ndr.de") {
                None
            } else {
                Some(4)
            },
            "{raw}"
        );
        let file = open(&url, &cancel)?;
        assert_eq!(file.name(), name);
        assert_eq!(file.id(), meta.id);
        let resume = !matches!(site, "anotepad.com" | "booru.org" | "ndr.de");
        assert_eq!(file.resumable(), resume);
        assert_eq!(
            file.max_chunks(100),
            if !resume {
                1
            } else if matches!(site, "adrive.com" | "ardmediathek.de") {
                10
            } else {
                MAX_CHUNKS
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
    for &(raw, _) in PAID {
        let url = Url::parse(raw)?;
        assert_eq!(check(&url, &cancel), Err(Error::AccountRequired));
        assert_eq!(open(&url, &cancel).err(), Some(Error::AccountRequired));
    }
    if mode == "online" {
        errors(&cancel)?;
    }
    Ok(())
}
fn errors(cancel: &CancelToken) -> Test {
    for (raw, err) in [
        ("anotepad.com/notes/hidden", Error::NotFound),
        ("archivebate.com/watch/9", Error::NotFound),
        ("anotepad.com/notes/captcha", Error::CaptchaRequired),
        ("anotepad.com/notes/wait", wait(12)),
        ("anotepad.com/notes/deny", Error::Restricted),
        ("anotepad.com/notes/busy", Error::RateLimited(None)),
        ("blockfilestore.com/down/a", Error::NotFound),
        ("blockfilestore.com/down/b", Error::InvalidUrl),
        ("blockfilestore.com/down/c", Error::Unsupported),
        ("blockfilestore.com/down/d", wait(300)),
        ("wdr.de/video.mpd", Error::Unsupported),
        ("wdr.de/geo.mp4", Error::Restricted),
        ("wdr.de/br-fernsehen-tafel_E.mp4", Error::Restricted),
    ] {
        let url = Url::parse(&format!("https://{raw}"))?;
        assert_eq!(download(&url, cancel).err(), Some(err), "{raw}");
    }
    assert_eq!(
        check(&Url::parse("https://adrive.com/public/DEF")?, cancel)?.name,
        "doc.pdf"
    );
    let stopped = CancelToken::default();
    stopped.cancel();
    assert_eq!(
        check(&Url::parse(FREE[0].0)?, &stopped),
        Err(Error::Cancelled)
    );
    Ok(())
}
