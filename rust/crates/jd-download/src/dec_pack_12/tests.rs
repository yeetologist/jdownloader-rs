use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "http://pro.sh/abc",
    "http://propstoreauction.com/search?q=test",
    "http://protect-stream.com/PS_SM_12",
    "http://protected.to/f-0123456789abcdef",
    "http://proxer.me/watch/3/4/engsub",
    "http://peeplink.in/abcdef",
    "http://alfalink.to/abcdef",
    "http://alfalink.info/abcdef",
    "http://protected.socadvnet.com/?a-b",
    "http://psa.wf/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/x",
    "http://publicfeet.com/posts/test",
    "http://putlockerhd.io/film/test",
    "http://q32.pw/5/c/a-b",
    "http://q32.link/5/c/a-b",
    "http://q32.ru/5/c/a-b",
    "http://rghost.net/123.view",
    "http://rghost.ru/123.view",
    "http://rgho.st/123.view",
    "http://urlcash.net/abc",
    "http://bat5.com/abc",
    "http://urlcash.org/abc",
    "http://clb1.com/abc",
    "http://celebclk.com/abc",
    "http://smilinglinks.com/abc",
    "http://peekatmygirlfriend.com/abc",
    "http://looble.net/abc",
    "http://tor-x.rpnet.biz/files/a/b",
    "http://rapidgator.net/folder/1/a.html",
    "http://rapidgator.asia/folder/1/a.html",
    "http://rg.to/folder/1/a.html",
    "http://rappers.in/album/abc",
    "http://reactor.cc/post/2",
    "http://joyreactor.cc/post/2",
    "http://recordbate.com/performer/x/2/",
    "http://recu.me/performer/a-b",
    "http://recurbate.me/performer/a-b",
    "http://recurbate.com/performer/a-b",
    "http://recurbate.xyz/performer/a-b",
    "http://recurbate.cc/performer/a-b",
    "http://redbull.com/de-de/episodes/abc",
    "http://reddxxx.com/r/example",
    "http://reverbnation.com/artist/songs",
    "http://revivelink.com/?ABC",
    "http://rinku.me/aB3",
];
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
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().map_err(io::Error::other)?;
        }
    }
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let (status, body) = fixture(path, &String::from_utf8_lossy(&data));
    let location = if status == 302 {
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
    if std::env::var_os("JD_PACK_12_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        links()?;
        files()?;
        media()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_12::tests::loopback"])
        .env("JD_PACK_12_TEST_CHILD", "1")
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

#[test]
fn java_patterns() -> Result<()> {
    let mut domains = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        assert!(is_container(&u), "{raw}");
        assert!(domains.insert(site_host(&u).ok_or(Error::InvalidUrl)?));
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(v.scheme(), "https");
        assert_eq!(link_id(&u), link_id(&v));
        assert_eq!(canonical(&v), Some(v));
    }
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    assert_eq!(domains.len(), 44);
    for raw in [
        "https://pro.sh/1/2",
        "https://q32.pw/a-b",
        "https://urlcash.net/promote",
        "https://urlcash.net/foo.php",
        "https://protected.to/f-123",
        "https://redbull.com/en-us/films/foo",
        "https://rg.to/file/12",
        "https://recordbate.com/videos/x",
        "https://recu.me/performer/x/page/2",
        "https://fakepro.sh/aaa",
        "https://rpnet.biz/files/a/b",
        "https://pro.sh:1234/foo",
    ] {
        assert!(!is_container(&url(raw)?), "{raw}");
    }
    assert_eq!(
        link_id(&url("http://rghost.ru/abc/file.jpg")?).as_deref(),
        Some("https://rghost.net/abc")
    );
    assert_eq!(
        link_id(&url("https://recurbate.xyz/performer/a")?).as_deref(),
        Some("https://recu.me/performer/a")
    );
    assert_eq!(
        check("https://www.reddxxx.com/r/a?q=b")?.items[0]
            .url
            .as_str(),
        "https://www.reddit.com/r/a?q=b"
    );
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&url(CASES[0])?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/go" => (302, "https://cdn.test/file"),
        "/abc" => (200, r#"<a href="https://cdn.test/a">Redirect me</a>"#),
        "/?code=a" => (200, r#"location.replace("https://cdn.test/b")"#),
        "/?code=b" => (302, "https://protected.to/?code=c"),
        "/watch/3/4/engsub" => (200, r#"{"replace":"https:\/\/cdn.test\/#","code":"a#"}"#),
        "/watch/3/4/gersub" => (200, r#"<div id="checkCaptcha">"#),
        "/abc123" => (
            200,
            "<form method='post' action='/unlock'><input name='pwd'><button value='Enter Access Password'></button></form>",
        ),
        "/unlock" if body.contains("pwd=a%26b") => (
            200,
            "https://ad.test/ <article>https://cdn.test/b https://peeplink.in/123</article>",
        ),
        "/f-0123456789abcdef" => (
            200,
            "<form method='post' action='/folder'><button>Continue to folder</button></form>",
        ),
        "/folder" => (
            200,
            r#"<h3 class="Encrypted-folder">Files [1.0 MB]</h3><div class="well Encrypted-box"><a href='https://cdn.test/c'>C</a></div></div>var token = "a&b"; data-slug="0123456789abcdef""#,
        ),
        "/admin/Main/GetInFo"
            if body == "token=a%26b&folder=0123456789abcdef&link=0123456789abcdef" =>
        {
            (200, "redirect: https://cdn.test/b")
        }
        "/5/c/a-b" => (
            200,
            r##"<a class="link" href="#"><h3>https://cdn.test/c</h3>"##,
        ),
        "/cash" => (
            200,
            "<!-- linkDestUrl = 'https://ad.test/' -->linkDestUrl = 'https://cdn.test/d'",
        ),
        "/VID_sample" => (200, r#"var k="a&b";"#),
        "/secur2.php" if body == "k=a%26b" => (
            200,
            r#"<a href="https://ad.test/"></a><a class="button" href="https://cdn.test/movie">"#,
        ),
        _ => other_fixture(path),
    }
}
fn other_fixture(path: &str) -> (u16, &'static str) {
    match path {
        "/posts/test" => (
            200,
            r#"<div class="gallery_name"><h1>Test</h1>"https://cdn.test/storage/app/a.mp4" "https://cdn.test/public/media/front/post/img/1.jpg""#,
        ),
        "/post/2" => (
            200,
            r#"<img src="//img.joyreactor.cc/pics/post/full/one.png">"#,
        ),
        "/film/test/watching.html" => (
            200,
            r#"<iframe src="//gogoplay4.com/videos/a"></iframe><a href="https://ad.test/">"#,
        ),
        "/search?q=test" => (
            200,
            r#"<title>Sale</title><li class="image-slide"><a href="/a-23.jpg">"#,
        ),
        "/123" => (
            200,
            "<title>a.zip — RGhost — file sharing</title>abuses?file=/123 2 MB",
        ),
        "/drive" => (
            200,
            r#"<a href="https://drive.google.com/a"><i class="fab fa-google-drive">"#,
        ),
        "/files/t/$/" => (
            200,
            r#"href="../">parent</a></td><td>-</td>href="dir/">dir</a></td><td>-</td>"#,
        ),
        "/files/t/$/dir/" => (200, r#"href="a.zip">a</a></td><td>2K</td>"#),
        "/files/t/a" => (200, "data"),
        "/folder/1/a.html" => (
            200,
            r#"<title>Download file Test</title>"/file/12/a.zip.html">2 KB<td><a href="/folder/2/b.html"> /folder/1/a.html?page=2"#,
        ),
        "/folder/1/a.html?page=2" => (
            200,
            r#""/file/12/a.zip.html">2 KB "/file/13/b.zip.html">3 MB"#,
        ),
        "/performer/a" => (
            200,
            r#""/videos/first" "/performer/a/20" class="page-link" data-ci-pagination-page="2">"#,
        ),
        "/performer/a/20" => (200, r#""/videos/first" "/videos/second""#),
        "/performer/b" => (
            200,
            r#""/video/1/play"><div class="video-info-sub">2024-01-02 12:30</div>/performer/b/page/2"#,
        ),
        "/performer/b/page/2" => (429, ""),
        "/album/abc" => (
            200,
            r#"class="al_artist"><a>Artist</a><a data-load="album/abc">Album</a>playSong('a') playSong('a') playSong('b')"#,
        ),
        "/track/a" => (
            200,
            r#"var songsObject = [{"name":"One","url":"https://cdn.test/a"}];"#,
        ),
        "/track/b" => (
            200,
            r#"<script type="application/ld+json">{"name":"Two","contentUrl":"https://cdn.test/b"}</script>"#,
        ),
        "/artist/songs" => (
            200,
            r#"var config = {"SONGS_WITH_PAGINATION":{"results":[{"homepage_url":"/song/1","name":"One","artist":{"name":"A"},"duration":2,"bitrate":128}]}};"#,
        ),
        v if v.starts_with("/v3/api/graphql/") && v.contains("episode-videos") => {
            (200, r#"{"data":{"translations":[{"id":"123"}]}}"#)
        }
        "/rbcom/episodewithplaylist?videoId=123" => (
            200,
            r#"{"title":"Race","subHeading":"Start","seasonNumber":1,"episodeNumber":2,"videoUrl":"https://cdn.redbull.tv/index.m3u8"}"#,
        ),
        "/index.m3u8" => (
            200,
            "#EXTM3U\n#EXT-X-STREAM-INF:RESOLUTION=1280x720\none.m3u8\n#EXT-X-STREAM-INF:RESOLUTION=1920x1080\ntwo.m3u8",
        ),
        "/?ABC" => (200, r#"class="QapTcha""#),
        "/?a-b" | "/aB3" => (200, "<form></form>"),
        "/performer/locked" => (401, ""),
        "/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/x" => (
            200,
            "<form name='redirect' action='/continue' method='post'></form>",
        ),
        "/continue" => (200, r#"<meta content="0;url=https://external.test/step">"#),
        _ => (404, ""),
    }
}
fn links() -> Result<()> {
    assert_eq!(
        check("https://protect-stream.com/VID_sample")?.items[0]
            .url
            .path(),
        "/movie"
    );
    for (raw, path) in [
        ("https://pro.sh/go", "/file"),
        (CASES[0], "/a"),
        ("https://protected.to/?code=a", "/b"),
        (CASES[4], "/a"),
        (CASES[12], "/c"),
        ("https://urlcash.net/cash", "/d"),
    ] {
        assert_eq!(check(raw)?.items[0].url.path(), path, "{raw}");
    }
    for (raw, error) in [
        ("https://protected.to/?code=b", Error::NotFound),
        ("https://proxer.me/watch/3/4/gersub", Error::CaptchaRequired),
        ("https://peeplink.in/abc123", Error::PasswordRequired),
        ("https://recu.me/performer/locked", Error::AccountRequired),
        ("https://pro.sh/missing", Error::NotFound),
        (CASES[8], Error::CaptchaRequired),
        (CASES[9], Error::Unsupported),
        (CASES[42], Error::CaptchaRequired),
        (CASES[43], Error::CaptchaRequired),
    ] {
        assert_eq!(check(raw), Err(error), "{raw}");
    }
    let options = Options {
        password: Some("a&b".into()),
        ..Options::default()
    };
    let out = crawl(
        &url("https://peeplink.in/abc123")?,
        &options,
        &CancelToken::default(),
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].url.path(), "/b");
    let folder = check(CASES[3])?;
    assert_eq!(folder.package.as_deref(), Some("Files"));
    assert_eq!(folder.items.len(), 2);
    Ok(())
}
fn files() -> Result<()> {
    let ghost = check(CASES[15])?;
    assert_eq!(ghost.items[0].name.as_deref(), Some("a.zip"));
    assert_eq!(ghost.items[0].size, Some(2_000_000));
    assert_eq!(
        check("https://rgho.st/drive")?.items[0].url.host_str(),
        Some("drive.google.com")
    );
    let dir = check("https://tor-x.rpnet.biz/files/t/$/")?;
    assert_eq!(dir.items[0].subdir.as_deref(), Some("dir"));
    assert_eq!(dir.items[0].size, Some(2000));
    assert_eq!(
        check("https://tor-x.rpnet.biz/files/t/a")?.items[0].size,
        Some(4)
    );
    let folder = check(CASES[27])?;
    assert_eq!(folder.items.len(), 3);
    assert_eq!(folder.items[0].size, Some(2000));
    assert_eq!(folder.items[2].name.as_deref(), Some("b.zip"));
    let options = Options {
        max_pages: 1,
        max_items: 1,
        ..Options::default()
    };
    assert_eq!(
        crawl(&url(CASES[27])?, &options, &CancelToken::default())?
            .items
            .len(),
        1
    );
    let profile = check("https://recordbate.com/performer/a")?;
    assert_eq!(profile.items[1].name.as_deref(), Some("second.mp4"));
    let partial = check("https://recurbate.com/performer/b")?;
    assert_eq!(partial.partial, Some(Error::RateLimited(None)));
    assert_eq!(partial.items[0].name.as_deref(), Some("2024-01-02_b_1.mp4"));
    Ok(())
}
fn media() -> Result<()> {
    assert_eq!(check(CASES[1])?.items[0].url.path(), "/a.jpg");
    let gallery = check(CASES[10])?;
    assert_eq!(gallery.items.len(), 2);
    assert!(gallery.items[0].url.path().ends_with("1.jpg"));
    assert_eq!(check(CASES[11])?.items.len(), 1);
    assert_eq!(
        check(CASES[31])?.items[0].url.path(),
        "/pics/post/full/one.png"
    );
    let album = check(CASES[30])?;
    assert_eq!(album.package.as_deref(), Some("Artist - Album"));
    assert_eq!(album.items[0].name.as_deref(), Some("1.One.mp3"));
    assert_eq!(album.items[1].name.as_deref(), Some("2.Two.mp3"));
    let episode = check(CASES[39])?;
    assert_eq!(
        episode.items[1].name.as_deref(),
        Some("Race - S01E02 - Start_1080p.mp4")
    );
    assert_eq!(episode.package.as_deref(), Some("Race - S01E02 - Start"));
    assert_eq!(check(CASES[41])?.items[0].size, Some(32768));
    Ok(())
}
