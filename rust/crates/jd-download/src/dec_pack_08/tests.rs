use super::*;
use crate::probe::{Body, Response};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Write},
    net::TcpListener,
    process::Command,
    sync::Mutex,
};

const CASES: &[&str] = &[
    "reactor.cc/post/123",
    "julesjordan.com/trial/movies/scene.html",
    "jumpshare.com/folder/R/F",
    "katholisch.de/video/15-news",
    "keepshield.org/katf/deadbeef",
    "downloads.khinsider.com/game/album/name",
    "kinos.to/Stream/Show.html",
    "kinoy.tv/12-film.html",
    "kindgirls.com/gallery.php?id=1",
    "leechpub.com/1234567890abcdef1234567890abcdef",
    "leit.link/Ab9",
    "forum.lewdweb.net/threads/set-a.5/",
    "lezlezlez.com/mediaswf.php?type=vid&name=movie.flv",
    "lhtranslation.net/manga/book/chapter-12-2/",
    "libgen.rs/edition.php?id=99",
    "linkinpork.com/?s=abc",
    "linkspy.cc/red/xyz",
    "liteapks.com/download/app-91",
    "liveme.com/live.html?videoid=11",
    "livemixtapes.com/mixtape/one-two",
    "livestream.com/host/events/23",
    "x.linkto.net/?a9.12345678",
    "lockmy.link/l/abc/",
    "magenta-musik-360.de/show/artist-1234567890",
    "majorgeeks.com/files/details/app.html",
    "jmp.sh/X7",
    "livemixtap.es/abc",
];
fn url(s: &str) -> Result<Url> {
    Url::parse(&format!("https://{s}")).map_err(|_| Error::InvalidUrl)
}
#[test]
fn annotations_and_aliases() -> Result<()> {
    assert_eq!(ALL_DOMAINS.len(), 166);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 166);
    for raw in CASES {
        let mut u = url(raw)?;
        u.set_scheme("http").map_err(|()| Error::InvalidUrl)?;
        assert!(is_container(&u), "{u}");
        let canonical_url = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(canonical_url.scheme(), "https");
        assert_eq!(canonical(&canonical_url), Some(canonical_url.clone()));
        assert_eq!(link_id(&u), Some(canonical_url.into()));
    }
    assert_eq!(
        link_id(&url(CASES[7])?).as_deref(),
        Some("https://kinox.fast/12-film.html")
    );
    assert_eq!(
        link_id(&url(CASES[14])?).as_deref(),
        Some("https://libgen.li/edition.php?id=99")
    );
    for d in ALL_DOMAINS {
        assert!(
            CASES.iter().any(|s| {
                let Ok(mut u) = url(s) else { return false };
                let Some(origin) = site_host(&u) else {
                    return false;
                };
                let h = u.host_str().unwrap_or_default().replace(origin, d);
                u.set_host(Some(&h)).is_ok() && site_host(&u) == Some(*d)
            }),
            "{d}"
        );
    }
    Ok(())
}
#[test]
fn non_containers_and_helper() -> Result<()> {
    for raw in [
        "linkcrawlerdeephelper/test",
        "jmp.sh/v/id",
        "jumpshare.com/share/abc",
        "kinox.to/12-movie.html",
        "magentamusik.de/artists/test",
        "downloads.khinsider.com/game/album/a?bad",
        "khinsider.com/game/album/a",
        "www.forum.lewdweb.net/threads/test.1/",
        "user@reactor.cc/post/2",
        "reactor.cc.evil.test/post/1",
        "reactor.cc:7443/post/2",
        "liteapks.com/download/app-91/1",
        "livestream.com/a/events/2/videos/1",
    ] {
        let u = url(raw)?;
        assert!(!is_container(&u), "{raw}");
        assert_eq!(canonical(&u), None);
        assert_eq!(site_host(&u), None);
        assert_eq!(link_id(&u), None);
    }
    Ok(())
}
struct Replay<'a>(Mutex<VecDeque<(&'a str, &'a str)>>);
impl Replay<'_> {
    fn reply(&self, u: &Url, method: &str) -> io::Result<Response> {
        let (expected, body) = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("extra request"))?;
        assert!(
            format!("{method} {u}").contains(expected),
            "{method} {u} expected {expected}"
        );
        let mut builder = http::Response::builder();
        if let Some(loc) = body.strip_prefix("redirect ") {
            builder = builder.status(302).header("location", loc);
        }
        if let Ok(status) = body.parse::<u16>() {
            builder = builder.status(status);
        }
        builder
            .body(Box::new(io::Cursor::new(body.as_bytes().to_vec())) as Body)
            .map_err(io::Error::other)
    }
}
impl Api for Replay<'_> {
    fn get(&self, u: &Url, _: &HeaderMap, _: Option<HeaderValue>) -> io::Result<Response> {
        self.reply(u, "GET")
    }
    fn post(
        &self,
        u: &Url,
        _: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.reply(u, &format!("POST {body}"))
    }
}
fn check(s: &str, steps: &[(&str, &str)]) -> Result<Output> {
    let api = Replay(Mutex::new(steps.iter().copied().collect()));
    let result = run(&url(s)?, &Options::default(), &CancelToken::default(), &api);
    assert!(api.0.lock().map_err(|_| Error::Io)?.is_empty(), "{s}");
    result
}
#[test]
fn restrictions_and_cancellation() -> Result<()> {
    for i in [1, 9] {
        assert_eq!(check(CASES[i], &[]), Err(Error::AccountRequired));
    }
    assert_eq!(check(CASES[18], &[]), Err(Error::Unsupported));
    for (i, b, e) in [
        (0, "404", Error::NotFound),
        (2, "folder-unlock-form", Error::PasswordRequired),
        (4, "password_submit", Error::PasswordRequired),
        (4, "captcha-form", Error::CaptchaRequired),
        (
            0,
            "Контент только для зарегистрированных пользователей",
            Error::AccountRequired,
        ),
        (24, "missing", Error::NotFound),
    ] {
        assert_eq!(check(CASES[i], &[("GET", b)]), Err(e));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&url(CASES[0])?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn short_links_and_decoders() -> Result<()> {
    let goal = "https://file.test/a";
    for (s, steps) in [
        ("l4s.cc/aHR0cHM6Ly9maWxlLnRlc3QvYQ", vec![]),
        (
            CASES[16],
            vec![(
                "GET",
                r#"<a class="skipButton" href="https://linkspy.cc/red/aHR0cHM6Ly9maWxlLnRlc3QvYQ==">"#,
            )],
        ),
        (
            CASES[10],
            vec![
                ("Ab9", "redirect /next"),
                (
                    "next",
                    r#"<input type="text" placeholder="https://file.test/a">"#,
                ),
            ],
        ),
        (CASES[25], vec![("X7", "redirect https://file.test/a")]),
        (
            CASES[26],
            vec![
                ("abc", "redirect https://livemixtapes.com/go"),
                ("/go", "redirect https://file.test/a"),
            ],
        ),
        (
            CASES[15],
            vec![("GET", r#"<a class="dwnl-btn" href="https://file.test/a">"#)],
        ),
        (
            CASES[21],
            vec![("GET", r#"<iframe id="iframe"  src="https://file.test/a">"#)],
        ),
        (
            CASES[22],
            vec![
                ("GET", "ok"),
                (
                    "POST url=",
                    r#"<a target="_blank" href="https://file.test/a">"#,
                ),
            ],
        ),
    ] {
        assert_eq!(check(s, &steps)?.items[0].url.as_str(), goal);
    }
    assert_eq!(
        check(CASES[12], &[])?.items[0].url.as_str(),
        "https://www.lezlezlez.com/vidz/movie.mp4"
    );
    Ok(())
}
#[test]
fn collections_and_chapters() -> Result<()> {
    use std::fmt::Write as _;
    let mut html = String::new();
    for i in 0..100 {
        write!(
            html,
            r#"<li class="file" data-id="{i}" data-gridname="Doc" data-size="42">"#
        )
        .map_err(|_| Error::Io)?;
    }
    let jump = check(
        CASES[2],
        &[
            ("/folder/R/F", &html),
            (
                "?page=2",
                r#"{"status":1,"items":"<li class='bucket-li' data-type='folder' data-id='B'>"}"#,
            ),
        ],
    )?;
    assert_eq!(jump.items.len(), 101);
    assert_eq!(jump.items[0].size, Some(42));
    assert_eq!(jump.items[100].url.path(), "/folder/R/B");
    let thread = check(
        CASES[11],
        &[
            (
                "set-a",
                r#"<a class="file-preview js-lbImage" href="/attachments/img.jpg.7/">"#,
            ),
            ("page-2", "404"),
        ],
    )?;
    assert_eq!(thread.items[0].name.as_deref(), Some("7-img.jpg"));
    let chapters = check(
        "lhtranslation.net/manga/book/",
        &[
            ("GET", "ok"),
            ("POST", r#"<a href="/manga/book/chapter-1/">"#),
        ],
    )?;
    assert_eq!(chapters.items[0].url.path(), "/manga/book/chapter-1/");
    let pages = check(
        CASES[13],
        &[(
            "GET",
            r#"<img id="image-1" data-src="https://file.test/a.png">"#,
        )],
    )?;
    assert_eq!(pages.items[0].name.as_deref(), Some("book_12-2_1.png"));
    Ok(())
}
#[test]
fn media_metadata() -> Result<()> {
    let tape = check(
        CASES[19],
        &[
            ("GET", r#"{"buildId":"foo"}"#),
            (
                "/_next/data/foo/mixtape/one-two.json?slug=one-two",
                r#"{"pageProps":{"initialMixtape":{"data":{"id":99,"artist":"A","title":"B"},"included":{"tracks":[{"id":2,"duration":5,"title":"Song"}]}}}}"#,
            ),
        ],
    )?;
    assert_eq!(tape.items[0].size, Some(160_000));
    assert_eq!(tape.items[0].name.as_deref(), Some("A - B.zip"));
    assert_eq!(tape.items[1].name.as_deref(), Some("01. Song.mp4"));
    assert_eq!(tape.items[1].size, Some(60_000));
    let feed = check(
        CASES[20],
        &[
            (
                "GET",
                "<title>News on Livestream</title>/accounts/8/events/23",
            ),
            (
                "feed.json?type=video",
                r#"{"total":2,"data":[{"type":"video","data":{"id":1,"caption":"One"}}]}"#,
            ),
            (
                "feed.json?id=1&",
                r#"{"total":2,"data":[{"type":"video","data":{"id":2,"caption":"Two"}}]}"#,
            ),
        ],
    )?;
    assert_eq!(feed.package.as_deref(), Some("News"));
    assert_eq!(feed.items[1].url.path(), "/host/events/23//videos/2");
    let hls = check(
        CASES[23],
        &[
            (
                "/player/58935/1234567890/Main%20Movie",
                r#"{"content":{"feature":{"metadata":{"title":"A","originalTitle":"B"},"representations":[{"type":"HlsStreaming","quality":"VR"},{"type":"HlsStreaming","contentPackages":[{"media":{"href":"/player.xml"}}]}]}}}"#,
            ),
            (
                "/player.xml",
                r#"<video src="https://cdn.test/video.m3u8"/>"#,
            ),
        ],
    )?;
    assert_eq!(hls.package.as_deref(), Some("A-B"));
    assert_eq!(hls.items[0].url.path(), "/video.m3u8");
    let track = check(
        "downloads.khinsider.com/game/album/name/01",
        &[(
            "GET",
            r#"<a href="https://cdn.test/01.mp3"><span class="songDownloadLink">(2.00 MB)"#,
        )],
    )?;
    assert_eq!(track.items[0].size, Some(2_000_000));
    Ok(())
}
#[test]
fn mirrors_and_captcha() -> Result<()> {
    let show = r#"<li id="Hoster_5">Mirror=3</li>"#;
    let movie = check(
        CASES[7],
        &[(
            "kinox.fast",
            r#"<a data-link="https://youtube.com/trailer"><a data-link="https://cdn.test/full">"#,
        )],
    )?;
    assert_eq!(movie.items.len(), 1);
    assert_eq!(movie.items[0].url.path(), "/full");
    let mirror = check(
        CASES[6],
        &[
            ("GET", show),
            (
                "/aGET/Mirror/Show&Hoster=5&Mirror=3",
                r#"{"Stream":"<iframe src='https://video.test/full'>"}"#,
            ),
        ],
    )?;
    assert_eq!(mirror.items[0].url.host_str(), Some("video.test"));
    assert_eq!(
        check(
            CASES[6],
            &[
                ("GET", show),
                ("Mirror=", r#"{"Stream":"<a href='/redirect/123'>"}"#)
            ]
        ),
        Err(Error::CaptchaRequired)
    );
    Ok(())
}
#[test]
fn files_and_gallery() -> Result<()> {
    let lib = check(
        CASES[14],
        &[(
            "libgen.li/json.php?object=e&addkeys=*&ids=99",
            r#"{"99":{"files":{"1":{"md5":"0123456789abcdef0123456789abcdef"}}}}"#,
        )],
    )?;
    assert_eq!(lib.items[0].url.path(), "/ads.php");
    let files = check(
        CASES[24],
        &[(
            "GET",
            r#"/SoftwareApplication itemprop="fileSize" content="2 MB" href="/mg/getmirror/a,2.html" href="/mg/getmirror/a,3.html""#,
        )],
    )?;
    assert_eq!(files.items.len(), 1);
    assert_eq!(files.items[0].size, Some(2_000_000));
    let gallery = check(
        CASES[8],
        &[(
            "GET",
            r#"<img src="https://gals.kindgirls.com/a/b/thumb/file_1.jpg">"#,
        )],
    )?;
    assert_eq!(gallery.items[0].url.path(), "/a/b/file_1.jpg");
    assert_eq!(gallery.items[0].name.as_deref(), Some("file_01.jpg"));
    Ok(())
}
fn local_checks() -> Result<()> {
    let request = |s: &str| crawl(&url(s)?, &Options::default(), &CancelToken::default());
    let post = request(CASES[0])?;
    assert_eq!(post.package.as_deref(), Some("One & Two"));
    assert_eq!(post.items.len(), 2);
    assert_eq!(post.items[1].url.path(), "/webm/v.webm");
    let files = request("liteapks.com/app.html")?;
    assert_eq!(files.items[0].name.as_deref(), Some("Test_1.apk"));
    assert_eq!(files.items[0].size, Some(5_000_000));
    let protected = request(CASES[4])?;
    assert_eq!(protected.items.len(), 1);
    assert_eq!(protected.items[0].url.path(), "/file");
    let video = request(CASES[3])?;
    assert_eq!(video.items[0].url.path(), "/a.m3u8");
    Ok(())
}
#[test]
fn loopback() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("JD_PACK_08_CHILD").is_some() {
        local_checks()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let server = std::thread::spawn(move || -> io::Result<()> {
        for (path, body) in [
            (
                "/post/123",
                r#"<title>One &amp; Two</title><img data-src="https://cdn.test/mp4/v.mp4">"#,
            ),
            ("/app.html", r#"<a href="/download/app-91">"#),
            (
                "/download/app-91",
                r#"<title>Test Download</title><a href="/download/app-91/1"><span class="text-muted d-block ml-auto">5M</span>"#,
            ),
            (
                "/katf/deadbeef",
                r#"var allLinks = ["https://cdn.test/file","https://cdn.test/file"];"#,
            ),
            (
                "/video/15-news",
                r"<title>A - katholisch.de</title>file: 'https://cdn.test/a.m3u8'",
            ),
        ] {
            let (mut socket, _) = listener.accept()?;
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line)?;
            assert!(line.starts_with(&format!("GET {path} ")), "{line}");
            loop {
                line.clear();
                if reader.read_line(&mut line)? == 0 || line == "\r\n" {
                    break;
                }
            }
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
        }
        Ok(())
    });
    let status = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_08::tests::loopback"])
        .env("JD_PACK_08_CHILD", "1")
        .env(LOOPBACK_VAR, port.to_string())
        .status()?;
    assert!(status.success());
    server.join().map_err(|_| io::Error::other("server"))??;
    Ok(())
}
