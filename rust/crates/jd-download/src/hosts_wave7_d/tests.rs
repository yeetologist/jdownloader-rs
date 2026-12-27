use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    process::Command,
};
type Test = Result<(), Box<dyn std::error::Error>>;
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "https://eu.docs.wps.com/d/A1",
        "docworkspace.com",
        "A1",
        "plan.pdf",
    ),
    (
        "https://secure-hold.net/wget/?key=K2",
        "secure-hold.net",
        "K2",
        "safe.zip",
    ),
    (
        "https://free-mp3-download.net/download.php?id=3",
        "free-mp3-download.net",
        "3",
        "example.mp3",
    ),
    (
        "https://sextube-6.com/video/clip.html",
        "sextube-6.com",
        "",
        "Clip.mp4",
    ),
    (
        "https://gaskrank.tv/tv/bikes/test-run.htm",
        "gaskrank.tv",
        "test-run",
        "test run.mp4",
    ),
    (
        "https://www.odrive.com/s/abc6",
        "odrive.com",
        "abc6",
        "note.txt",
    ),
    (
        "https://wushare.com/file/A7",
        "wushare.com",
        "A7",
        "test.bin",
    ),
    (
        "https://2shared.com/file/id8/test.html",
        "2shared.com",
        "",
        "test.dat",
    ),
    (
        "https://en.subscene.com/subtitles/movie/french/9",
        "subscene.com",
        "",
        "Film_french_9.zip",
    ),
    (
        "https://iesdouyin.com/share/video/10",
        "douyin.com",
        "10",
        "1970-01-02_User_10.mp4",
    ),
    (
        "https://rarclouds.com/down2/abc11",
        "rarwp.com",
        "abc11",
        "one.rar",
    ),
    (
        "https://xingyaopan.com/fs/abc12",
        "xingyaodisk.com",
        "abc12",
        "two.rar",
    ),
    (
        "https://expfile.com/file-13.html",
        "expfile.com",
        "13",
        "book.pdf",
    ),
    (
        "https://500px.com/photo/14/sunset",
        "500px.com",
        "14",
        "User - Sunset - 14.jpg",
    ),
    (
        "https://docplayer.net/15-test-sheet.html",
        "docplayer.net",
        "15",
        "test sheet.pdf",
    ),
    (
        "https://pscp.tv/w/ABC16",
        "pscp.tv",
        "ABC16",
        "User - Live.mp4",
    ),
];
#[test]
fn identities() -> Test {
    assert_eq!(
        ALL_DOMAINS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        20
    );
    for &(raw, site, id, _) in CASES {
        assert_eq!(site_host(raw), Some(site));
        assert_eq!(canonical(&raw.replace("https:", "http:"))?, raw);
        assert_eq!(
            link_id(raw)?,
            if id.is_empty() {
                raw.to_owned()
            } else if site == "odrive.com" {
                id.to_owned()
            } else {
                format!("{site}://{id}")
            }
        );
        assert!(!is_file(&raw.replace("https://", "https://x@")));
    }
    assert_eq!(
        canonical("http://2shared.com/photo/id8/test.html")?,
        CASES[7].0
    );
    assert_eq!(link_id("http://odrivedecrypted/s/abc6")?, "abc6");
    for (alt, i) in [
        ("https://de.docworkspace.com/l/A1", 0),
        ("https://douyin.com/video/10", 9),
        ("https://rarwp.com/down/abc11", 10),
        ("https://xingyaodisk.com/down/abc12", 11),
        ("https://expfile.com/down2-13.html", 12),
    ] {
        assert_eq!(link_id(alt)?, link_id(CASES[i].0)?);
    }
    for bad in [
        "https://www.docworkspace.com/d/A",
        "https://docworkspace.com/d/A",
        "https://secure-hold.net/wget/?key=",
        "https://500px.com:123/photo/2",
        "https://a.b.subscene.com/subtitles/x/y/1",
        "https://xingyaopan.com/down2/abc",
        "https://douyin.com/video/x",
        "https://fake.pscp.tv/w/abc",
        "https://expfile.com/down-x.html",
        "https://wushare.com.invalid/file/7",
    ] {
        assert!(!is_file(bad), "{bad}");
    }
    Ok(())
}
fn fixture(path: &str, post: &[u8], headers: &str) -> &'static str {
    match path {
        "/d/A1" => {
            r#"var data = {"file_info":{"file":{"name":"plan.pdf","group_id":1,"id":2,"size":4}}}; "#
        }
        "/api/v3/groups/1/files/2/download?isblocks=false" => {
            r#"{"fileinfo":{"url":"https://cdn.wps.com/data"}}"#
        }
        "/wget/?key=K2" => "<b>File Name: safe.zip</b><b>File Size: 4 B</b>var sid = 'abc';",
        "/download.php?id=3" if headers.contains("referer: https://free-mp3-download.net/") => {
            r#"<p>Name: example</p><input name="format-type" id="flac"><label class="quality-label">FLAC (8 B)</label><input id="mp3-320" name="format-type"><label class="quality-label">MP3 (4 B)</label>"#
        }
        "/dl.php?" | "/dl.php" if post == br#"{"f":"mp3-320","h":"","i":3}"# => {
            "https://free-mp3-download.net/data"
        }
        "/video/clip.html" => "/flplayer.php?id=4",
        "/flplayer.php?id=4" => {
            r#"<title>Clip SexTube6</title>atob("UEhOdmRYSmpaU0IwYVhSc1pUMGlOekl3Y0NJZ2MzSmpQU0pvZEhSd2N6b3ZMM05sZUhSMVltVXROaTVqYjIwdmRpNXRNM1U0SWo0PQ==")"#
        }
        "/tv/bikes/test-run.htm" => {
            r#"{src:"https://movies.gaskrank.tv/low.mp4", quality:"480p"}<source src="https://movies.gaskrank.tv/data.mp4" label="hd1080p">"#
        }
        "/rest/weblink/list_folder?weblinkUri=%2Fabc6&password="
            if headers.contains("xmlhttprequest") =>
        {
            r#"{"data":{"items":[{"fileType":"file","name":"note.txt","size":4,"downloadUrl":"https://cdn.odrive.com/data"}]}}"#
        }
        "/file/A7" if post == b"action=free_download" => r#"{"status":"ok"}"#,
        "/file/A7" => r#"<span class="fn">test.bin</span> (<span class="cb">4</span>)"#,
        "/file/id8/test.html" => {
            r#"<h1>test.dat</h1> download<span class="size">File size:</span>4 B&nbsp; &nbsp;"http://cdn.2shared.com/download/id8/test.dat?tsid=A""#
        }
        "/subtitles/movie/french/9" => {
            r#"<strong>Release info:</strong><div>Film</div><div>Other</div></li>"/subtitle/download?mac=ok""#
        }
        "/video/10" => {
            r#"/video/10<script id="RENDER_DATA" type="application/json">{"page":[{"statusCode":0,"detail":{"createTime":129600,"authorInfo":{"nickname":"User"},"video":{"playApi":"https://cdn.douyinvod.com/data"}}}]}</script>"#
        }
        "/down2/abc11" => {
            r#">文件下载: one<img src='images/filetype_1/rar.gif'><span class="h4">4 B</span>add_ref(11);"#
        }
        "/fs/abc12" => r#">文件下载: two.rar<span class="h4">4 B</span>add_ref(12);"#,
        "/file-13.html" => "window.location='down2-13.html'",
        "/down2-13.html" => {
            r#"13<h2>文件名：book.pdf</h2>文件大小：</span><span class="rightnone">4 B<"#
        }
        "/ajax.php" if headers.contains("xmlhttprequest") => match post {
            b"action=load_down_addr5&file_id=82" => "true|https://rarwp.com/delay",
            b"action=load_down_addr5&file_id=11" => {
                r#"true|<a href="https://rarwp.com/dl2.php?id=11">"#
            }
            b"action=load_down_addr5&file_id=12" => "true|https://xingyaodisk.com/data",
            b"action=load_down_addr1&file_id=13" => "'cd.php?id=13'",
            b"action=load_down_addr5&file_id=77" => r#"true|<a href="vip.php">"#,
            _ => "",
        },
        p if p.starts_with("/v1/photos?ids=14&image_size%5B%5D=1&") => {
            r#"{"photos":{"14":{"user":{"username":"User"},"name":"Sunset","images":[{"size":2048,"https_url":"https://drscdn.500px.org/data"},{"size":1,"url":"/small"}]}}}"#
        }
        "/15-test-sheet.html" => "doc_recaptcha_sitekey = \"abc\"",
        "/api/v2/accessVideoPublic?replay_redirect=false&broadcast_id=ABC16" => {
            r#"{"broadcast":{"user_display_name":"User","status":"Live"},"replay_url":"https://pscp.tv/list.m3u8"}"#
        }
        "/data"
        | "/data.mp4"
        | "/wget/dl/?key=K2&sid=abc"
        | "/download/id8/test.dat?tsid=A"
        | "/subtitle/download?mac=ok"
        | "/dl2.php?id=11"
        | "/cd.php?id=13" => "data",
        _ => other(path, post),
    }
}
fn other(path: &str, post: &[u8]) -> &'static str {
    match path {
        "/download.php?id=43&q=VGVzdA==" => {
            r#"<input name="format-type" id="mp3-320"><label>MP3 (8 B)</label><input name="format-type" id="flac"><label>FLAC (4 B)</label>"#
        }
        "/dl.php?" | "/dl.php" if post == br#"{"f":"mp3-320","h":"","i":43}"# => {
            "https://free-mp3-download.net/"
        }
        "/dl.php?" | "/dl.php" if post == br#"{"f":"flac","h":"","i":43}"# => {
            "https://free-mp3-download.net/data"
        }
        "/en/test/subtitle-98.aspx" => {
            r#"<span itemprop="name">Legacy</span><div class="download"><a href="/subtitle/download?mac=ok">"#
        }
        "/wget/?key=stale" => "var sid = 'stale';",
        "/wget/?key=redirect" => "var sid = 'unsafe';",
        "/fs/82" => "add_ref(82);",
        "/delay" => "var seconds_left = 17;",
        "/d/missing" => "gone",
        "/l/closed" => r#"{"file_info":{"file":{"group_id":"a","id":"b","size":4}}}; "#,
        "/api/v3/groups/a/files/b/download?isblocks=false" => {
            r#"{"result":"userNotLogin","msg":"login"}"#
        }
        "/download.php?id=42" => {
            r#"<p>Name: track</p><input name="format-type" id="mp3-320"><label>MP3 (4 B)</label><div class="g-recaptcha">"#
        }
        "/tv/bikes/bad.htm" => r#"{src:"https://invalid.example/a.mp4",quality:"720p"}"#,
        "/rest/weblink/list_folder?weblinkUri=%2Fbad&password=" => r#"{"errorCode":202}"#,
        "/rest/weblink/list_folder?weblinkUri=%2Fabc&password=" => {
            r#"{"data":{"items":[{"name":"other"},{"name":"note.txt","downloadUrl":"https://cdn.odrive.com/data"}]}}"#
        }
        "/file/large" if !post.is_empty() => r#"{"status":"oversize"}"#,
        "/file/large" => "page",
        "/file/gone" => "> Page not found",
        "/file/pass/test.html" => {
            r#"<form>password</form><td align="center">Download test.txt</td>"#
        }
        "/file/wait/test.html" => "Your free download limit is over wait <span>2 minutes</span>.",
        "/en/test/subtitle-99.aspx" => r#"<li class="deleted">"#,
        "/video/20" => "window.TTGCaptcha.init",
        "/fs/77" => "add_ref(77);",
        "/fs/78" => "<title>文件已经被删除",
        "/down/79" => "404 File does not exist",
        "/down-81.html" => "other",
        p if p.starts_with("/v1/photos?ids=99&") => r#"{"photos":{}}"#,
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
    let code = if partial && body == "data" {
        "206 Partial Content\r\nContent-Range: bytes 1-2/4"
    } else if offline {
        "404 Missing"
    } else if path == "/wget/?key=bad" || path.ends_with("broadcast_id=bad") {
        "400 Bad Request"
    } else if path == "/wget/dl/?key=redirect&sid=unsafe" {
        "302 Found\r\nLocation: https://untrusted.invalid/data"
    } else if path == "/wget/?key=wait" {
        "429 Too Many Requests\r\nRetry-After: 12"
    } else if body.is_empty() {
        "404 Missing"
    } else {
        "200 OK"
    };
    let mime = if path.starts_with("/download/id8/") {
        "application/octet-stream\r\nContent-Disposition: attachment; filename=test.dat"
    } else if body == "data" {
        "application/octet-stream"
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
            .args(["--exact", "hosts_wave7_d::tests::exercise", "--nocapture"])
            .current_dir(tmp.path())
            .env("TZ", "UTC")
            .env(LOOPBACK_VAR, addr.port().to_string())
            .env("JD_W7D_TEST", mode)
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
    let Ok(mode) = std::env::var("JD_W7D_TEST") else {
        return Ok(());
    };
    assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
    let cancel = CancelToken::default();
    for &(raw, site, _, name) in CASES {
        let url = Url::parse(raw)?;
        let result = info(&url, &cancel);
        if mode == "offline" {
            assert_eq!(result, Err(Error::NotFound), "{site}");
            continue;
        }
        assert!(result.is_ok(), "{site} {result:?}");
        let meta = result?;
        assert_eq!(meta.name, name, "{site}");
        let id = if site == "sextube-6.com" {
            "sextube-6.com://4".to_owned()
        } else {
            link_id(raw)?
        };
        assert_eq!(meta.id, id);
        let size = match site {
            "subscene.com" | "docplayer.net" | "sextube-6.com" | "pscp.tv" => None,
            _ => Some(4),
        };
        assert_eq!(meta.size, size, "{site}");
        let result = open(&url, &cancel);
        match site {
            "sextube-6.com" | "pscp.tv" => assert_eq!(result.err(), Some(Error::Unsupported)),
            "docplayer.net" | "wushare.com" => {
                assert_eq!(result.err(), Some(Error::CaptchaRequired));
            }
            _ => {
                assert!(result.is_ok(), "{site} {:?}", result.err());
                let file = result?;
                assert_eq!(file.name(), name);
                assert_eq!(file.id(), meta.id);
                assert_eq!(
                    file.max_chunks(100),
                    if matches!(site, "odrive.com" | "gaskrank.tv") {
                        MAX_CHUNKS
                    } else {
                        1
                    }
                );
                assert_eq!(
                    file.resumable(),
                    !matches!(
                        site,
                        "secure-hold.net" | "free-mp3-download.net" | "500px.com" | "subscene.com"
                    )
                );
                let mut bytes = Vec::new();
                download(&file)?.into_body().read_to_end(&mut bytes)?;
                assert_eq!(bytes, b"data", "{site}");
                let r = open_range(&file, 1, Some(2))?;
                assert_eq!(
                    r.status(),
                    if file.resumable() { 206 } else { 200 },
                    "{site}"
                );
                bytes.clear();
                r.into_body().read_to_end(&mut bytes)?;
                assert_eq!(
                    bytes,
                    if file.resumable() {
                        &b"at"[..]
                    } else {
                        &b"data"[..]
                    },
                    "{site}"
                );
            }
        }
    }
    if mode == "online" {
        restrictions(&cancel)?;
        variants(&cancel)?;
    }
    Ok(())
}
fn restrictions(cancel: &CancelToken) -> Test {
    use Error::{AccountRequired, CaptchaRequired, InvalidUrl, NotFound, Restricted, Unsupported};
    for (path, error) in [
        ("eu.docworkspace.com/d/missing", NotFound),
        ("eu.docworkspace.com/l/closed", AccountRequired),
        ("secure-hold.net/wget/?key=bad", NotFound),
        ("secure-hold.net/wget/?key=wait", wait(12)),
        ("free-mp3-download.net/download.php?id=42", CaptchaRequired),
        ("gaskrank.tv/tv/bikes/bad.htm", InvalidUrl),
        ("odrive.com/s/bad", NotFound),
        ("odrive.com/s/abc", Unsupported),
        ("wushare.com/file/large", AccountRequired),
        ("wushare.com/file/gone", NotFound),
        ("2shared.com/photo/pass/test.html", Restricted),
        ("2shared.com/audio/wait/test.html", wait(120)),
        ("subscene.com/en/test/subtitle-99.aspx", NotFound),
        ("douyin.com/video/20", CaptchaRequired),
        ("rarclouds.com/fs/77", AccountRequired),
        ("rarwp.com/fs/78", NotFound),
        ("xingyaodisk.com/down/79", NotFound),
        ("expfile.com/down-81.html", NotFound),
        ("500px.com/photo/99", NotFound),
        ("pscp.tv/w/bad", NotFound),
    ] {
        let url = Url::parse(&format!("https://{path}"))?;
        assert_eq!(open(&url, cancel).err(), Some(error), "{path}");
    }
    assert_eq!(
        open(&Url::parse("http://odrivedecrypted/opaque")?, cancel).err(),
        Some(NotFound)
    );
    let selected = open(
        &Url::parse("http://odrivedecrypted/s/abc/note.txt")?,
        cancel,
    )?;
    assert_eq!(selected.name(), "note.txt");
    Ok(())
}
fn variants(cancel: &CancelToken) -> Test {
    let url = Url::parse("https://free-mp3-download.net/download.php?id=43&q=VGVzdA==")?;
    assert_eq!(info(&url, cancel)?.name, "43_Test.mp3");
    let file = open(&url, cancel)?;
    assert_eq!(file.name(), "43_Test.flac");
    assert_eq!(file.size(), Some(4));
    let legacy = open(
        &Url::parse("https://subscene.com/en/test/subtitle-98.aspx")?,
        cancel,
    )?;
    assert_eq!(legacy.name(), "Legacy.zip");
    assert_eq!(download(&legacy)?.status(), 200);
    for (path, error) in [
        ("secure-hold.net/wget/?key=stale", wait(300)),
        ("secure-hold.net/wget/?key=redirect", Error::InvalidUrl),
        ("rarwp.com/fs/82", wait(17)),
    ] {
        let file = open(&Url::parse(&format!("https://{path}"))?, cancel)?;
        assert_eq!(download(&file).err(), Some(error), "{path}");
    }
    let stop = CancelToken::default();
    let file = open(&Url::parse(CASES[1].0)?, &stop)?;
    stop.cancel();
    assert_eq!(download(&file).err(), Some(Error::Cancelled));
    Ok(())
}
