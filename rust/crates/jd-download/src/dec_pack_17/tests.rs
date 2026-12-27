use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "http://wikifeet.com/A#pid=2",
    "https://en.wikifeetx.com/B",
    "https://wittytv.it/show/item",
    "https://wnacg.org/photos-index-aid-2.html",
    "https://wolfstream.tv/u/Ab1",
    "https://aparat.cam/u/Ab1",
    "https://wolfstream.top/u/Ab1",
    "https://worldstarhiphop.com/video2.php?v=abc",
    "https://worldstar.com/embed/2",
    "https://hoerbuch.in/blog.php?id=3",
    "https://hi10anime.com/?page_id=1",
    "https://scene-rls.com/a-b/",
    "https://nfo.scene-rls.net/title",
    "https://cgpersia.com/2021/12/item.html",
    "https://app.wunschgutschein.de/merchantcode/0123456789abcdef0123456789abcdef",
    "https://app.wunschgutschein.at/merchantcode/0123456789abcdef0123456789abcdef",
    "https://www.x-art.com/videos/a",
    "https://en.xchina.co/photo/id-ab.html",
    "https://xporn.to/video/a-b/",
    "http://xxxaporn.com/2/a.html",
    "http://www.ex.ua/get/1/2",
    "https://xiaoshenke.net/videox/abc",
    "https://yande.re/post?tags=red",
    "https://v.youku.com/v_show/id_XYZ=",
    "https://video.tudou.com/v/ABC",
    "https://tudou.com/programs/view/abc-1",
    "https://younow.com/test",
    "https://www.youtv.de/videorekorder",
    "https://yumpu.com/mag/de/issue/12-issue/read",
    "https://zaycev.net/artist/123?page=2",
    "https://zscans.com/comics/test",
    "https://zeroscans.com/comics/test/9",
    "https://zophar.net/roms/test.html",
    "https://go.zovo.ink/abc12",
    "https://zovo2.top/abc34",
    "http://zzup.com/content/a/b_c/d/page-3.html",
];
const INVALID: &[&str] = &[
    "https://pics.wikifeet.com/1.jpg",
    "https://wikifeet.com/photos",
    "https://thumbs.wikifeetx.com/A",
    "https://scene-rls.net/category/a",
    "https://scene-rls.com/wp-json/test",
    "https://www.xporn.to/video/a",
    "https://xxxaporn.com/2/a.html",
    "https://ex.ua/get/1/2",
    "http://ex.ua/view/2",
    "https://yande.re/post/show/2",
    "https://zophar.net/download_file/a.html",
    "https://roms.zophar.net/roms/test.html",
    "https://www.zovo2.top/abc34",
    "https://zzup.com/viewimage/a/b/c/4.html",
    "https://zscans.com.evil.test/comics/a",
    "https://u:p@zscans.com/comics/a",
    "https://wolfstream.tv:123/u/abc",
    "https://wunschgutschein.de/merchantcode/0123456789abcdef0123456789abcdef",
];

#[test]
fn java_patterns() -> Result<()> {
    let mut domains = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        assert!(is_container(&u), "{raw}");
        domains.insert(site_host(&u).ok_or(Error::InvalidUrl)?);
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(link_id(&u), link_id(&v), "{raw}");
        assert_eq!(canonical(&v), Some(v));
    }
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    for raw in INVALID {
        assert_eq!(
            link_id(&Url::parse(raw).map_err(|_| Error::InvalidUrl)?),
            None,
            "{raw}"
        );
    }
    assert_eq!(
        link_id(&url(CASES[0])?).as_deref(),
        Some("https://wikifeet.com/A#pid=2")
    );
    assert_eq!(
        link_id(&url(CASES[35])?).as_deref(),
        Some("https://zzup.com/content/a/b_c/d/index.html")
    );
    Ok(())
}
#[test]
fn local() -> Result<()> {
    for (kind, target) in [
        ("h", "https://mydaddy.cc/video/abc/"),
        ("videotr", "https://www.porntrex.com/embed/abc"),
        ("x", "https://sxyprn.com/post/abc.html"),
    ] {
        assert_eq!(
            check(&format!("https://xiaoshenke.net/video{kind}/abc"))?.items[0]
                .url
                .as_str(),
            target
        );
    }
    for i in [16, 27] {
        assert_eq!(check(CASES[i]), Err(Error::AccountRequired));
    }
    assert_eq!(
        check("https://x-art.com/files/a.zip")?.items[0]
            .name
            .as_deref(),
        Some("a.zip")
    );
    assert_eq!(
        check("https://younow.com/test/7")?.items[0].url.path(),
        "/test/7"
    );
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&url(CASES[0])?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
fn check(raw: &str) -> Result<Output> {
    crawl(&url(raw)?, &Options::default(), &CancelToken::default())
}

fn respond(stream: &mut TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(&mut *stream);
    let mut req = String::new();
    reader.read_line(&mut req)?;
    let path = req
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| io::Error::other("path"))?;
    let mut len = 0;
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        headers.push_str(&line);
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().map_err(io::Error::other)?;
        }
    }
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let (status, body) = fixture(path, &headers, &String::from_utf8_lossy(&data));
    let location = if path.contains("issue/") || path.contains("document/read") {
        String::from("Set-Cookie: yn_caT=guest; Path=/\r\n")
    } else if status == 302 {
        format!("Location: {body}\r\n")
    } else {
        String::new()
    };
    write!(
        stream,
        "HTTP/1.1 {status} Test\r\n{location}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn loopback() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("JD_PACK_17_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        pages()?;
        collections()?;
        apis()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_17::tests::loopback"])
        .env("JD_PACK_17_TEST_CHILD", "1")
        .env(LOOPBACK_VAR, listener.local_addr()?.port().to_string())
        .spawn()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if let Some(status) = child.try_wait()? {
            assert!(status.success());
            return Ok(());
        }
        match listener.accept() {
            Ok((mut stream, _)) => respond(&mut stream)?,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => return Err(e.into()),
        }
    }
    child.kill()?;
    child.wait()?;
    Err(io::Error::other("loopback timed out").into())
}

fn fixture(path: &str, headers: &str, data: &str) -> (u16, &'static str) {
    let h = headers.to_ascii_lowercase();
    let body = match path {
        "/A" => r#"tdata = {"cname":"A &amp; B","gallery":[{"pid":1},{"pid":"2"}]};</script>"#,
        "/show/item" => r#"var currentGUID = "FD123";"#,
        "/download-index-aid-2.html" => {
            r#"<p class="download_filename">a &amp; b.zip</p><a class="down_btn" href="//cdn.test/a">"#
        }
        "/u/Ab1" => r#"<form action="/x"></form><form action="/file"><input name="id"></form>"#,
        "/video2.php?v=abc" => {
            r#"<iframe src="https://player.vimeo.com/video/1"></iframe><a href="https://youtu.be/xyz">"#
        }
        "/?page_id=1" => {
            r#"<title>Book</title><b>Password:</b> abc<em>2 MB<br><a href="//files.test/x"><a href="https://files.test/a.css">"#
        }
        "/2021/12/item.html" => {
            r#"<a href="https://ignore.test/a"><pre>https://cdn.test/a.zip</pre>"#
        }
        "/photo/id-ab.html" => {
            r#"<title>Gallery</title><img src="https://img.test/a_600x0.jpg"><img src="https://img.test/a.jpg">"#
        }
        "/video/id-ab.html" => {
            r#"<meta property="og:title" content="Movie"><a href="/torrent/id-a.html">"#
        }
        "/torrent/id-a.html" => {
            r#"<i title="文件大小"></i>3 MB</div><a href="/download/id-a.html">"#
        }
        "/download/id-a.html" => r#"<div class="_download"><div><a href="https://cdn.test/movie">"#,
        "/video/a-b/" => {
            r#"<iframe src="https://other.test/a"><a href="https://a.xtremestream.co/player/index.php?data=0123456789abcdef0123456789abcdef">"#
        }
        "/2/a.html" | "/get/1/2" => return (302, "https://files.test/b"),
        "/artist/123?page=2" => {
            r#"<div itemtype="schema.org/MusicGroup" itemscope><meta content="Group"><a href="/pages/1/2.shtml" class="track-link">"#
        }
        "/artist/0" => ">0 треков<",
        "/artist/1" => ">Нет информации<",
        "/roms/test.html" => {
            r#"<a href="https://files.test/download_file/1"><b>Filesize</b></td><td align="right">2 KB</td>"#
        }
        "/post?tags=red" => {
            r#"id="p1" id="p2" id="p3" id="p4" id="p5" id="p6" id="p7" id="p8" id="p9" id="p10" id="p11" id="p12" id="p13" id="p14""#
        }
        "/post?tags=red&page=2" => r#"id="p14" id="p15""#,
        "/comics/test" => "id:42",
        "/swordflake/comic/42/chapters?sort=desc&page=1" => {
            r#"{"data":{"data":[{"id":9}],"next_page_url":"?page=2"}}"#
        }
        "/swordflake/comic/42/chapters?page=2" => r#"{"data":{"data":[{"id":9},{"id":8}]}}"#,
        "/comics/test/9" => {
            r#"<title>Chapter • Zero Scans</title>good_quality:["a.jpg","https:\/\/cdn.test\/b.jpg"]"#
        }
        "/content/a/b_c/d/index.html" => {
            r#"<a href="/viewimage/a/b/c/one.html"><a href="page-2.html">"#
        }
        "/content/a/b_c/d/page-2.html" => return (429, ""),
        "/abc34" => return (302, "https://recaptcha.cloud/c"),
        "/abc12" => {
            r#"<form id="form-continue" action="/step" method="post"><input name="t" value="a+b"></form>"#
        }
        "/step" if data == "t=a%2Bb" => {
            r#""counter_value":0,<form action="/links/go" method="post"><input name="x" value="1"></form>"#
        }
        "/links/go" if h.contains("ab=2") && h.contains("xmlhttprequest") && data == "x=1" => {
            r#"{"status":"success","url":"https://cdn.test/d"}"#
        }
        "/test" | "/mag/de/issue/12-issue/read" | "/en/document/read/12/name" => "ok",
        "/php/api/broadcast/info/user=test/curId=0" => r#"{"userId":"5"}"#,
        "/php/api/moment/profile/channelId=5/createdBefore=0/records=20" => {
            r#"{"items":[{"type":"collection","broadcastId":1,"created":123,"broadcastTitle":"Hi"}],"hasMore":true}"#
        }
        "/php/api/moment/profile/channelId=5/createdBefore=123/records=20" => {
            r#"{"items":[{"type":"collection","broadcastId":2,"created":100}],"hasMore":false}"#
        }
        "/api/v2/redeem/link/0123456789abcdef0123456789abcdef" => {
            r#"{"merchantCodes":[],"shopId":"shop","valueInCent":100}"#
        }
        "/api/v2/redeem/merchantcode" if data.contains("redeemLinkToken") => {
            r#"[{"link":"https://cdn.test/card"}]"#
        }
        "/1.0/auth/access/connect" if h.contains("bearer guest") && data.contains("fp_token") => {
            "{}"
        }
        "/1.0/documents/12/details" if h.contains("bearer guest") => {
            r#"{"success":true,"data":{"group":{"name":"News"},"title":"June","details":{"base_path":"https://cdn.test","directories":{"large":"img"},"signed_images":{"large":["1.jpg?s=abc"]}}}}"#
        }
        "/programs/view/abc-1" => return (302, "https://video.tudou.com/v/ABC"),
        "/eg.js" => r#"goldlog.Etag="fixture""#,
        s if s.starts_with("/ups/get.json?vid=ABC&ccode=0402&") => {
            r#"{"data":{"video":{"title":"Film"},"stream":[{"width":640,"height":360,"m3u8_url":"https://cdn.test/a.m3u8","segs":[{"cdn_url":"https://cdn.test/a","size":13}]}]}}"#
        }
        "/locked" => "password_required",
        _ => return (404, ""),
    };
    (200, body)
}
fn pages() -> Result<()> {
    for (i, path) in [
        (0, "/2.jpg"),
        (2, "/video/dummy/dummy2_FD123"),
        (3, "/a"),
        (4, "/file"),
        (7, "/xyz"),
        (13, "/a.zip"),
        (17, "/a.jpg"),
        (19, "/b"),
        (20, "/b"),
        (29, "/pages/1/2.shtml"),
        (32, "/download_file/1"),
        (33, "/d"),
    ] {
        let out = check(CASES[i]).inspect_err(|_| eprintln!("case {i}"))?;
        assert_eq!(out.items.len(), 1, "{i}");
        assert_eq!(out.items[0].url.path(), path, "{i}");
    }
    assert_eq!(
        check(CASES[0])?.items[0].name.as_deref(),
        Some("A & B_2.jpg")
    );
    assert_eq!(check(CASES[3])?.items[0].name.as_deref(), Some("a & b.zip"));
    let book = check(CASES[10])?;
    assert_eq!(book.items[0].password.as_deref(), Some("abc"));
    assert_eq!(book.items[0].size, Some(2_000_000));
    assert_eq!(book.items[0].referer, Some(url(CASES[10])?));
    let video = check("https://xchina.co/video/id-ab.html")?;
    assert_eq!(video.items[1].size, Some(3_000_000));
    assert_eq!(check(CASES[18])?.items[0].referer, Some(url(CASES[18])?));
    assert_eq!(check(CASES[29])?.package.as_deref(), Some("Group"));
    assert_eq!(check(CASES[32])?.items[0].size, Some(2000));
    assert_eq!(check(CASES[34]), Err(Error::CaptchaRequired));
    assert_eq!(
        check("https://scene-rls.com/locked"),
        Err(Error::PasswordRequired)
    );
    assert_eq!(check("https://zaycev.net/artist/0"), Err(Error::Empty));
    assert_eq!(check("https://zaycev.net/artist/1"), Err(Error::NotFound));
    assert_eq!(check("https://zaycev.net/artist/2"), Err(Error::NotFound));
    Ok(())
}
fn collections() -> Result<()> {
    assert_eq!(check(CASES[22])?.items.len(), 15);
    let options = Options {
        max_pages: 1,
        ..Options::default()
    };
    assert_eq!(
        crawl(&url(CASES[22])?, &options, &CancelToken::default())?
            .items
            .len(),
        14
    );
    let options = Options {
        max_items: 1,
        ..Options::default()
    };
    assert_eq!(
        crawl(&url(CASES[22])?, &options, &CancelToken::default())?
            .items
            .len(),
        1
    );
    assert_eq!(check(CASES[30])?.items[1].url.path(), "/comics/test/8");
    let chapter = check(CASES[31])?;
    assert_eq!(chapter.package.as_deref(), Some("Chapter"));
    assert_eq!(chapter.items[0].url.path(), "/storage/a.jpg");
    assert_eq!(chapter.items[1].name.as_deref(), Some("2_b.jpg"));
    let album = check(CASES[35])?;
    assert_eq!(album.package.as_deref(), Some("b c"));
    assert_eq!(album.items[0].name.as_deref(), Some("one.jpg"));
    assert_eq!(album.partial, Some(Error::RateLimited(None)));
    Ok(())
}
fn apis() -> Result<()> {
    let channel = check(CASES[26])?;
    assert_eq!(channel.items[0].name.as_deref(), Some("test_1_Hi.mp4"));
    assert_eq!(channel.items[1].url.path(), "/test/2");
    for raw in [CASES[28], "https://yumpu.com/en/document/read/12/name"] {
        let issue = check(raw)?;
        assert_eq!(issue.items[0].name.as_deref(), Some("1_News - June.jpg"));
        assert_eq!(issue.items[0].url.query(), Some("s=abc"));
    }
    assert_eq!(check(CASES[14])?.items[0].url.path(), "/card");
    let video = check(CASES[25])?;
    assert_eq!(
        video.items[0].name.as_deref(),
        Some("Film_hls_640x360_1.mp4")
    );
    assert_eq!(video.items[1].size, Some(13));
    Ok(())
}
