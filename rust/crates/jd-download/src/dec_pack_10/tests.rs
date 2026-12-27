use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "https://myspace.com/a/photos",
    "https://mywikifeet.com/sets/3",
    "https://myzuka.club/Album/1/A-2020",
    "https://myzuka.ru/ru/Album/2",
    "https://myzuka.org/Album/2",
    "https://myzuka.fm/Album/2",
    "https://myzuka.me/Album/2",
    "https://naughtyblog.my/post",
    "https://naughtyblog.org/post",
    "https://naughtyblog.co/post",
    "https://naughtyblog.me/post",
    "https://nablog.org/post",
    "https://naughtyblog.st/post#nocaptcha",
    "https://www.naughtyamerica.com/scene/demo-2",
    "https://artist.newgrounds.com/art",
    "https://newlunarrepublic.fr/films/a",
    "https://nfo.scene-rls.com/view/1",
    "https://nfo.scene-rls.net/view/1",
    "https://nfile.cc/Ab/name",
    "https://nifteam.info/Multimedia/?Anime=Test",
    "https://nima4k.org/release/1/a",
    "https://2ch.io/example.org",
    "https://anonym.to/?example.org",
    "https://hiderefer.com/?example.org",
    "https://blankrefer.com/?example.org",
    "https://anon.click/example.org",
    "https://lolinez.com/?example.org",
    "https://nullrefer.com/?example.org",
    "https://redirect.am/?example.org",
    "https://relinker.org/example.org",
    "https://href.li/?example.org",
    "https://en.novelcool.com/novel/Test.html",
    "https://newalbumreleases.net/22/test/",
    "https://nzbking.com/details:0123456789abcdef01234567",
    "https://odrive.com/s/a-b",
    "https://oii.io/ab",
    "https://153news.net/watch_video.php?v=1",
    "https://1ink.cc/ab",
    "https://1link.live/ab",
    "https://cuturl.cc/ab",
    "https://upmovies.to/watch/test-1.html",
    "https://123enjoy.net/watch/demo-2.htm",
    "https://onefootball.com/clips/ab",
    "https://tv.onefootball.tv/en/clips/ab",
    "https://onlyspanking.video/1-demo.html",
    "https://onlyspanking.org/vfile/0123456789ab",
    "https://opendrive.com/folders?T1",
    "https://od.lk/fl/T1",
    "https://learn.oracle.com/ols/course/example/1/2/3",
    "https://dl.orangedox.com/Test",
];
#[test]
fn java_patterns() -> Result<()> {
    let mut domains = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        assert!(is_container(&u), "{raw}");
        assert!(domains.insert(site_host(&u).ok_or(Error::InvalidUrl)?));
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(canonical(&v), Some(v.clone()));
        assert_eq!(link_id(&u), Some(v.to_string()));
    }
    assert_eq!(domains.len(), 50);
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    for raw in [
        "http://myzuka.me/Album/7",
        "https://nifteam.info/link.php?file=A",
        "https://nima4k.org/go/3/x",
        "https://novelcool.com/chapter/Chapter-1/2/",
        "https://learn.oracle.com/ords/training/DL4_EKITDOCUMENT.getPDF?p_url=ABC",
        "https://www.newgrounds.com/art/view/a/b",
        "https://od.lk/s/abc?folderpath=QQ==",
    ] {
        assert!(is_container(&url(raw)?), "{raw}");
    }
    for raw in [
        "https://nfile.cc.bad/AB",
        "https://evil@nfile.cc/AB",
        "https://nfile.cc:8080/AB",
        "https://naughtyblog.my/contact-us",
        "https://nifteam.info/Multimedia/?Anime=Homepage",
        "https://scene-rls.net/view/2",
        "https://www.onefootball.com/clips/abc",
        "https://nzbking.com/details:abc",
        "https://od.lk/fl/",
        "https://oracle.com/ols/course/test/1/2/3",
        "https://orangedox.com/Test",
        "https://myspace.com/a/videos",
        "https://newgrounds.com/art/view/a/b?x=1",
        "https://oii.io/a",
        "https://onefootball.tv/en/clips/a/b",
    ] {
        assert_eq!(
            link_id(&Url::parse(raw).map_err(|_| Error::InvalidUrl)?),
            None,
            "{raw}"
        );
    }
    assert_eq!(
        link_id(&url("http://myzuka.me/Album/7#x")?).as_deref(),
        Some("https://myzuka.club/Album/7")
    );
    assert_eq!(
        link_id(&url("http://odrive.com/s/ab?password=demo")?).as_deref(),
        Some("https://odrive.com/s/ab")
    );
    Ok(())
}
fn check(raw: &str) -> Result<Output> {
    crawl(&url(raw)?, &Options::default(), &CancelToken::default())
}
#[test]
fn conversions() -> Result<()> {
    for (raw, dest) in [
        ("http://2ch.io/site.test/a", "http://site.test/a"),
        (
            "https://href.li/?http://site.test/p?a=b#part",
            "http://site.test/p?a=b#part",
        ),
        (
            "https://nifteam.info/link.php?file=Folder/A%20B",
            "https://download.nifteam.info/Download/Anime/Folder/A%20B",
        ),
    ] {
        assert_eq!(check(raw)?.items[0].url.as_str(), dest);
    }
    let token = CancelToken::default();
    token.cancel();
    let u = url(CASES[0])?;
    assert_eq!(
        crawl(&u, &Options::default(), &token),
        Err(Error::Cancelled)
    );
    assert_eq!(
        crawl(
            &u,
            &Options {
                max_items: 0,
                ..Options::default()
            },
            &CancelToken::default()
        ),
        Err(Error::Empty)
    );
    Ok(())
}
fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/a/photos" => (
            200,
            r#""hashMashter":"h"<li class="item media photo flexHeight cap size_300" data-photoId="3" data-image-url="https://cdn.test/a/1x1.jpg" data-title="A"></li>"#,
        ),
        "/ajax/a/photosStream" if body == "lastImageId=3" => (
            200,
            r#"<li class=\"item media photo flexHeight cap size_300\" data-photoId=\"4\" data-image-url=\"https:\/\/cdn.test\/b.jpg\"></li>"#,
        ),
        "/ajax/a/photosStream" if body == "lastImageId=4" => (200, ""),
        "/sets/3" => (
            200,
            r#"g.plan = {"populate":{"data":{"price":0,"model":{"name":"M"},"name":"G","photos":[{"idx":3}]}}}</script>"#,
        ),
        "/sets/4" => (
            200,
            r#"g.plan = {"populate":{"data":{"price":1}}}</script>"#,
        ),
        "/Album/1/A-2020" => (
            200,
            r#"<div id="playerDiv1" data-artist="A"><a href="/Song/3/x">T</a><span class="time">2 MB</span>"#,
        ),
        "/post" => (
            200,
            r#"<h1 class="post-title entry-title">A - B</h1>category-clips<strong>Download:</strong><a href="https://pixhost.to/gallery/1"></a><a href="https://cdn.test/z"></a></div>recaptcha_key"#,
        ),
        "/scene/sample-3" => (200, r#"file: "https://cdn.test/trailer.mp4""#),
        "/scene/demo-2" => (200, "members"),
        "/art" => (200, "profile"),
        "/art?page=1&isAjaxRequest=1" => (
            200,
            r#"{"items":{"2025":["<a title=\"Painting\" href=\"//www.newgrounds.com/art/view/a/b\">"]},"load_more":"page=2","url":"/page2"}"#,
        ),
        "/page2" => (
            200,
            r#"{"items":{"2024":["<a href=\"https://www.newgrounds.com/audio/listen/3\">"]}}"#,
        ),
        "/art/view/a/b" => (200, r#""https://art.ngfiles.com/images/a.jpg""#),
        "/films/a" => (200, r#"<title>Film</title>"/files/a.webm" "/files/a.srt""#),
        "/view/1" => (
            200,
            r#"<form method="post" action="/show"><input name="k" value="v">Click to Show Links</form>"#,
        ),
        "/show" if body == "k=v" => (200, "https://nfo.scene-rls.net/view/1 https://cdn.test/z"),
        "/Ab/name" | "/go/1/a" | "/vfile/0123456789ab" | "/exit" => (302, "https://cdn.test/z"),
        "/Multimedia/?Anime=Test" => (200, r#"<a href="/link.php?file=a">a</a>"#),
        "/release/1/a" => (
            200,
            r#"<title>NIMA4K - Demo</title><strong>Passwort:</strong> demo<br><a href="/go/1/a" class="btn btn-orange dl-button">"#,
        ),
        "/novel/Test.html" => (
            200,
            r#"BOOK_NAME="Test";BOOK_COVER="https://cdn.test/c.jpg";<a href="/chapter/Chapter-2/1/">"#,
        ),
        "/chapter/Chapter-2/1/" => (
            200,
            r#"class="ifont-arrow-left ifont-white ifont-small"></span>Test</a><option value="https://cdn.test/p">1/1</option>"#,
        ),
        "/22/test/" => (
            200,
            r#"<a href="https://newalbumreleases.net/exit">DOWNLOAD</a><iframe src="https://cdn.test/embed"></iframe>"#,
        ),
        "/details:0123456789abcdef01234567" => (200, r#"<form action="/nzb/">"#),
        _ => more_fixture(path, body),
    }
}
fn more_fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/rest/weblink/list_folder?weblinkUri=%2Fa-b&password=" => (
            200,
            r#"{"data":{"items":[{"fileType":"folder","name":"sub","linkUri":"/a-b/sub"},{"fileType":"file","name":"A","size":23,"downloadUrl":"https://cdn.test/file"}]}}"#,
        ),
        "/rest/weblink/list_folder?weblinkUri=%2Fa&password=" => (200, r#"{"errorCode":"404"}"#),
        "/rest/weblink/list_folder?weblinkUri=%2Fb&password=" => (200, r#"{"errorCode":202}"#),
        "/ab" => (200, r#"<form id="link-view"></form>"#),
        "/wait" => (
            200,
            r#"<form method="post" action="/links/go1"><input type="hidden" name="ad_form_data" value="ticket"></form>"#,
        ),
        "/links/go1" if body == "ad_form_data=ticket" => (200, r#"{"url":"https://cdn.test/z"}"#),
        "/watch_video.php?v=1" => (
            200,
            r#"<title>Demo</title><source src="https://cdn.test/video.mp4" res="720p">"#,
        ),
        "/code" => (200, r#"data: "token=a&key=b&uri=c""#),
        "/api/pass.php" if body == "token=a&key=b&uri=c" => (200, "https://cdn.test/z"),
        "/watch/test-1.html" => (
            200,
            r#"<title>Watch Demo Online For Free</title>(Base64.decode("aHR0cHM6Ly9jZG4udGVzdC96"))<a href="https://upmovies.to/watch/demo-1.html">"#,
        ),
        "/proxy-web-experience/es/tv-hub/videos/ab"
        | "/proxy-web-experience/en/tv-hub/videos/ab" => (
            200,
            r#"{"title":"Clip","videojsPlayer":{"playlist":[{"poster":"https://cdn.test/p.jpg","sources":[{"src":"https://cdn.test/v.mp4"}]}]}}"#,
        ),
        "/1-demo.html" => (200, "dle_skin og:title"),
        "/engine/ajax/getlink2.php" => (200, r#"<form name="getlink">"#),
        "/fl/T1" | "/fl/T2" => (200, r#"data-csrftoken="abc""#),
        "/ajax"
            if body.contains("folder_id=T2")
                && body.contains("offset=100")
                && body.contains("last_request_time=7") =>
        {
            (
                200,
                r#"{"Files":[{"FileId":"next","Name":"Last","Link":"https://od.lk/d/last"}]}"#,
            )
        }
        "/ajax" if body.contains("folder_id=T1") && body.contains("offset=0") => (
            200,
            r#"{"Name":"Child","Files":[{"FileId":1,"Name":"Test","Link":"https://od.lk/d/abc","Size":5}],"Folders":[{"FolderID":2,"Link":"https://od.lk/fl/T2"}]}"#,
        ),
        "/ols/course/example/1/2/3" => (200, "var globalConsData = {};"),
        "/ords/training/DL4_EKITDOCUMENT.getPDF?p_url=ABC" => {
            (200, r#"<script src="/config.js"></script>"#)
        }
        "/config.js" => (
            200,
            r#"bookConfig.largePath="/large/";page:"1",caption:"First",page:"2""#,
        ),
        "/Test" => (
            200,
            r#"<a href="/Test/a"><a href="/Test/b"><a href="/Test/b/c">"#,
        ),
        "/Drive?dl=1" => (302, "https://drive.google.com/file/d/ABC"),
        "/Locked?dl=1" => (200, r#"<input type="password" name="pwd">"#),
        "/limit" => (429, ""),
        _ => (404, ""),
    }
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
    let mut headers = String::new();
    let mut len = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        headers.push_str(&line.to_ascii_lowercase());
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = n.trim().parse().map_err(io::Error::other)?;
        }
    }
    if path == "/ajax/a/photosStream" {
        assert!(headers.contains("hash: h"));
    }
    if path == "/ajax" {
        assert!(headers.contains("x-ajax-csrf-token: abc"));
    }
    let mut data = vec![0; len];
    reader.read_exact(&mut data)?;
    let text = String::from_utf8_lossy(&data);
    let page;
    let (status, body) = if path == "/ajax"
        && text.contains("folder_id=T2")
        && text.contains("offset=0")
    {
        let files:Vec<_>=(0..100).map(|i|serde_json::json!({"FileId":i,"Name":format!("item{i}"),"Link":format!("https://od.lk/d/f{i}")})).collect();
        page = serde_json::json!({"Name":"Batch","DirUpdateTime":7,"Files":files}).to_string();
        (200, page.as_str())
    } else {
        fixture(path, &text)
    };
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
    if std::env::var_os("JD_PACK_10_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        galleries()?;
        folders()?;
        link_flows()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_10::tests::loopback"])
        .env("JD_PACK_10_TEST_CHILD", "1")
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

fn galleries() -> Result<()> {
    let photos = check(CASES[0])?;
    assert_eq!(photos.items.len(), 2, "{photos:?}");
    assert_eq!(photos.items[0].name.as_deref(), Some("a_0001_A.jpg"));
    assert_eq!(photos.items[0].url.path(), "/a/full.jpg");
    assert_eq!(
        check(CASES[1])?.items[0].name.as_deref(),
        Some("M -- G_3.jpg")
    );
    assert_eq!(
        check("https://mywikifeet.com/sets/4"),
        Err(Error::AccountRequired)
    );
    let track = check(CASES[2])?;
    assert_eq!(track.items[0].name.as_deref(), Some("A - T.mp3"));
    assert_eq!(track.items[0].size, Some(2_097_152));
    let blog = check(CASES[7])?;
    assert_eq!(blog.partial, Some(Error::CaptchaRequired));
    assert_eq!(blog.items.len(), 1);
    assert_eq!(blog.items[0].url.path(), "/z");
    assert_eq!(blog.package.as_deref(), Some("A - Clips - B"));
    assert_eq!(check(CASES[12])?.partial, None);
    assert_eq!(check(CASES[13]), Err(Error::AccountRequired));
    assert_eq!(
        check("https://tour.naughtyamerica.com/scene/sample-3")?.items[0]
            .name
            .as_deref(),
        Some("sample-3.mp4")
    );
    let profile = check(CASES[14])?;
    assert_eq!(profile.items.len(), 2);
    assert_eq!(profile.items[0].name.as_deref(), Some("Painting"));
    assert_eq!(
        check(profile.items[0].url.as_str())?.items[0].url.path(),
        "/images/a.jpg"
    );
    let film = check(CASES[15])?;
    assert_eq!(film.items.len(), 2);
    assert_eq!(film.items[1].referer, Some(url(CASES[15])?));
    let novel = check(CASES[31])?;
    assert_eq!(novel.items[0].name.as_deref(), Some("Test.jpg"));
    let chapter = check(novel.items[1].url.as_str())?;
    assert_eq!(chapter.items[0].name.as_deref(), Some("Test - 2 - 1.webp"));
    Ok(())
}
fn folders() -> Result<()> {
    let data = check(CASES[34])?;
    assert_eq!(data.items[0].subdir.as_deref(), Some("sub"));
    assert_eq!(data.items[1].size, Some(23));
    assert_eq!(
        check("https://odrive.com/s/a"),
        Err(Error::PasswordRequired)
    );
    assert_eq!(check("https://odrive.com/s/b"), Err(Error::NotFound));
    for raw in [CASES[46], CASES[47], "https://od.lk/s/T1?folderpath=QQ=="] {
        let list = check(raw)?;
        assert_eq!(list.items[0].size, Some(5));
        let path = if raw.contains("folderpath") {
            "A/Child"
        } else {
            "Child"
        };
        assert_eq!(list.items[0].subdir.as_deref(), Some(path));
        assert!(is_container(&list.items[1].url));
    }
    let batch = check("https://od.lk/fl/T2")?;
    assert_eq!(batch.items.len(), 101);
    assert_eq!(batch.items[100].name.as_deref(), Some("Last"));
    let limited = crawl(
        &url("https://od.lk/fl/T2")?,
        &Options {
            max_pages: 1,
            ..Options::default()
        },
        &CancelToken::default(),
    )?;
    assert_eq!(limited.items.len(), 100);
    assert_eq!(check(CASES[48]), Err(Error::Unsupported));
    let pdf = check("https://learn.oracle.com/ords/training/DL4_EKITDOCUMENT.getPDF?p_url=ABC")?;
    assert_eq!(pdf.package.as_deref(), Some("First"));
    assert_eq!(pdf.items[1].url.path(), "/large/2.jpg");
    assert_eq!(check(CASES[49])?.items.len(), 2);
    assert_eq!(
        check("https://dl.orangedox.com/Drive")?.items[0]
            .url
            .host_str(),
        Some("drive.google.com")
    );
    assert_eq!(
        check("https://dl.orangedox.com/Locked"),
        Err(Error::PasswordRequired)
    );
    Ok(())
}
fn link_flows() -> Result<()> {
    for raw in [
        CASES[16],
        CASES[18],
        CASES[20],
        CASES[32],
        CASES[40],
        CASES[45],
        "https://1ink.cc/code",
        "https://oii.io/wait",
    ] {
        let result = check(raw);
        assert!(result.is_ok(), "{raw} {result:?}");
        assert_eq!(result?.items[0].url.as_str(), "https://cdn.test/z", "{raw}");
    }
    assert_eq!(check(CASES[19])?.package.as_deref(), Some("Test"));
    assert_eq!(check(CASES[20])?.items[0].password.as_deref(), Some("demo"));
    assert_eq!(check(CASES[32])?.items.len(), 2);
    assert_eq!(check(CASES[33]), Err(Error::Unsupported));
    assert_eq!(check(CASES[35]), Err(Error::CaptchaRequired));
    assert_eq!(
        check(CASES[36])?.items[0].name.as_deref(),
        Some("Demo_720p.mp4")
    );
    assert_eq!(check(CASES[40])?.items.len(), 2);
    for raw in [CASES[42], CASES[43]] {
        assert_eq!(check(raw)?.items.len(), 2);
    }
    assert_eq!(check(CASES[44]), Err(Error::CaptchaRequired));
    assert_eq!(
        check("https://nfile.cc/limit"),
        Err(Error::RateLimited(None))
    );
    assert_eq!(check("https://nfile.cc/missing"), Err(Error::NotFound));
    Ok(())
}
