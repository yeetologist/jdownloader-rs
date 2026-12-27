use super::*;
const CASES: &[&str] = &[
    "http://vdisk.cn/abcd/",
    "http://veoh.com/videos/XYZ",
    "http://titfap.com/video/example",
    "http://veporno.net/video/example",
    "http://veporn.net/video/example",
    "http://veporns.com/video/example",
    "http://pornxs.com/embed/13",
    "http://vidbasic.top/embed/abcdefgh",
    "http://streameeeeee.site/embed-2/v2/e-1/xyz?z=1",
    "http://rapid-cloud.co/embed-2/v2/e-1/xyz?z=1",
    "http://videacesky.cz/video/cesky",
    "http://videobox.com/movie-details?contentId=1",
    "http://video.fc2.com/account/2",
    "http://video.laxd.com/account/2",
    "http://videofloppy.com/Video/abc-3",
    "http://vidsrc.sh/embed/tv/tt1",
    "http://vidsrc.net/embed/tv/tt1",
    "http://vidsrcme.ru/embed/tv/tt1",
    "http://vidsrcme.su/embed/tv/tt1",
    "http://vsrc.su/embed/tv/tt1",
    "http://vidsrc-embed.ru/embed/tv/tt1",
    "http://vidsrc-embed.su/embed/tv/tt1",
    "http://vsdash.net/embed/tv/tt1",
    "http://viet69.be/sample/",
    "http://viet69.mu/sample/",
    "http://viet69.moi/sample/",
    "http://viet69.gg/sample/",
    "http://viet69.in/sample/",
    "http://viet69.net/sample/",
    "http://viet69.co/sample/",
    "http://viet69.love/sample/",
    "http://viet69.page/sample/",
    "http://viet69.vc/sample/",
    "http://viet69.tube/sample/",
    "http://viet69.zip/sample/",
    "http://viet69.ec/sample/",
    "http://vimm.net/vault/?p=play&id=4",
    "http://vine.co/user",
    "http://vipergirls.to/secure/AB12",
    "http://viper.to/secure/AB12",
    "http://vipergirls.to/threads/1-demo",
    "http://viper.to/threads/1-demo",
    "http://mtv.de/episode",
    "http://mtviggy.com/episode",
    "http://mtvdesi.com/episode",
    "http://mtvk.com/episode",
    "http://southpark.de/episode",
    "http://southpark.cc.com/episode",
    "http://southparkstudios.com/episode",
    "http://mtv.com.au/episode",
    "http://mtv.co.uk/episode",
    "http://mtv.com/episode",
    "http://cc.com/episode",
    "http://de.funnyclips.cc/episode",
    "http://comedycentral.tv/episode",
    "http://nick.de/episode",
    "http://tvland.com/episode",
    "http://spike.com/episode",
    "http://thedailyshow.cc.com/episode",
    "http://tosh.cc.com/episode",
    "http://mtvu.com/episode",
    "http://viz.com/read/a/b/chapter/7",
    "http://volafile.org/r/room",
    "http://volafile.io/r/room",
    "http://vsco.co/artist",
    "http://vvvvid.it/#!show/21/demo/3/4",
    "http://wcoforever.tv/anime/demo",
    "http://wcoforever.net/anime/demo",
    "http://wcoforever.com/anime/demo",
    "http://wcostream.com/show",
    "http://pless.pl/galeria/1/2",
];
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};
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
    if std::env::var_os("JD_PACK_16_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        links()?;
        files()?;
        media()?;
        players()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_16::tests::loopback"])
        .env("JD_PACK_16_TEST_CHILD", "1")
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
    let mut hosts = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        assert!(is_container(&u), "{raw}");
        hosts.insert(site_host(&u).ok_or(Error::InvalidUrl)?);
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(v.scheme(), "https");
        assert_eq!(link_id(&u), link_id(&v), "{raw}");
    }
    assert_eq!(hosts.len(), ALL_DOMAINS.len());
    for raw in [
        "https://vdisk.cn/down/",
        "https://veoh.com/watch/",
        "https://vidbasic.top/embed/short",
        "https://video.fc2.com/content/3",
        "https://vine.co/v/a",
        "https://viet69.net/wp-admin/",
        "https://vimm.net/vault/1#?media_id=1",
        "https://vipergirls.to/secure/zz",
        "https://vvvvid.it/",
        "https://evil.viz.com/a/b/chapter/1",
        "https://mtv.com.fake.test/page",
        "https://user@mtv.com/page",
        "https://mtv.com:8888/page",
        "ftp://mtv.com/page",
    ] {
        assert!(
            !is_container(&Url::parse(raw).map_err(|_| Error::InvalidUrl)?),
            "{raw}"
        );
    }
    Ok(())
}
#[test]
fn identities() -> Result<()> {
    for (input, expected) in [
        ("m.veporn.net/video/a", "www.veporn.net/video/a"),
        ("vidsrc.net/embed/movie/tt2", "vidsrc.sh/embed/movie/tt2"),
        ("viet69.gg/movie/", "viet69.be/movie/"),
        (
            "embed.pornxs.com/embed.php?id=1",
            "pornxs.com/video.php?id=1",
        ),
        ("vimm.net/vault/?p=play&id=4", "vimm.net/vault/4"),
        ("volafile.io/r/a", "volafile.org/r/a"),
        ("veoh.com/videos/a", "veoh.com/watch/a"),
        ("viper.to/threads/1-a#post4", "viper.to/threads/1-a#post4"),
        ("vvvvid.it/#!show/1/a/2/3", "vvvvid.it/#!show/1/a/2/3"),
    ] {
        assert_eq!(
            link_id(&url(&format!("http://{input}"))?),
            Some(format!("https://{expected}"))
        );
    }
    Ok(())
}
fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/abcd/" => (
            200,
            r"<a href='?tag=ALLFILES&p=2'><a href='/a/file.html' target='_blank'>One</a>2 KB",
        ),
        "/abcd/?p=2" => (200, r"<a href='/a/two.html' target='_blank'>Two</a>3 MB"),
        "/watch/XYZ" => (
            200,
            r#"<param name="movie" value="http://youtube.com/v/one">"#,
        ),
        "/video/example" => (
            200,
            r#"<meta property="og:title" content="Test - Titfap.com"><iframe src="https://video.test/1"><source type="application/x-mpegURL" src="https://video.test/2">"#,
        ),
        "/video/old" => (200, "comment(9)"),
        "/ajax.php?page=video_play&thumb&theme=&video=&id=9&server=1" => {
            (200, "<iframe src='https://video.test/3'>")
        }
        "/13" => (
            200,
            r#"<meta property="og:title" content="Film">"http://filearn.com/files/get/test""#,
        ),
        "/embed/abcdefgh?json" => (
            200,
            r#"{"one":"https://cdn.test/1","two":"https://cdn.test/2"}"#,
        ),
        "/embed-2/v2/e-1/xyz?z=1&_debug=true" => (200, "player"),
        "/embed-2/v2/e-1/getSources?id=xyz" => (
            200,
            r#"{"encrypted":false,"sources":[{"file":"https://cdn.test/a"}],"tracks":[{"kind":"captions","file":"https://cdn.test/b"},{"kind":"metadata","file":"https://cdn.test/c"}]}"#,
        ),
        "/video/cesky" => (
            200,
            r#"title: 'Story', file: 'https://cdn.test/a', file: "/sub", label: "cs""#,
        ),
        "/account/2/content" => (
            200,
            r#"<b class="memberName">User</b><a href="https://video.fc2.com/content/a" class="c-boxList-111_video_ttl">Film</a><a href="?page=2">"#,
        ),
        "/account/2/content?page=2" => (200, "https://video.fc2.com/content/b"),
        "/account/3/content" => (403, ""),
        "/Video/abc-3" => (200, r#"<iframe src="https://cdn.test/e//file"></iframe>"#),
        "/Video/bad" => (500, ""),
        "/embed/tv/tt1" => (200, r#"<div data-api="/source?id=tt1&amp;x=1">"#),
        "/source?id=tt1&x=1" => (200, r#"{"src":"/landing"}"#),
        "/landing" => (
            200,
            r#"window.CFG = {"isTvIndex":true,"metaApi":"/metadata"};</script>"#,
        ),
        "/metadata" => (200, r#"{"data":{"eps":{"1":[1,2]},"title":"Series"}}"#),
        "/sample/" => (
            200,
            r#"<div class="movieLoader" data-movie="1" data-type="mirror"><a data-video="5">"#,
        ),
        "/get.video.php" if body == "movie_id=5&type=mirror&index=1" => {
            (200, r#"{"file":"https:\/\/cdn.test\/x"}"#)
        }
        _ => more(path, body),
    }
}
fn more(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/vault/4" => (
            200,
            r#"const allMedia = [{"ID":5,"GoodTitle":"R2FtZQ==","Zipped":"2"}];"#,
        ),
        "/vault/5" => (404, r#"<form id="turnstile-form">"#),
        "/user" => (200, r#"class="profile-details" vine://tw/user/5"#),
        "/api/timelines/users/5?page=1&anchor=00&size=99" => (
            200,
            r#"{"data":{"count":1,"records":[{"description":"Demo","permalinkUrl":"https://vine.co/v/XYZ"}]}}"#,
        ),
        "/secure/AB12" => (200, "coords"),
        "/threads/1-demo" => (
            200,
            r#"<li id="post_2"><h2 class="title icon">Name</h2><a href="https://cdn.test/a"><div class="postfoot"></li><li id="post_3"><div class="content"><a href="https://cdn.test/b"></li>"#,
        ),
        "/episode" => (200, r#"MTVN.Player.vevoVideoId = "XYZ";"#),
        "/read/a/b/chapter/7" => (200, "<strong>Length</strong> 20 pages var pages = 2;"),
        "/r/room" => (200, r#"42["x",{"files":[["a","test.bin",0,123,0]]}]"#),
        "/r/password" => (200, "42[-1]"),
        "/artist" => (
            200,
            r#"window.__PRELOADED_STATE__ = {"sites":{"siteByUsername":{"artist":{"site":{"id":1}}}},"medias":{"bySiteId":{"1":{"medias":[{"type":"image","image":"x"}],"nextCursor":"a"}}},"entities":{"images":{"x":{"id":"x","responsiveUrl":"cdn.test/one.jpg","imageMeta":{"fileSize":42}}}},"users":{"currentUser":{"tkn":"synthetic"}}}</script>"#,
        ),
        "/api/3.0/medias/profile?site_id=1&limit=14&cursor=a" => (
            200,
            r#"{"media":[{"type":"video","video":{"_id":"y","playback_url":"https://cdn.test/y.m3u8"}}]}"#,
        ),
        "/" => (200, "home"),
        "/user/login" if body.contains("login") => (200, r#"{"conn_id":"session"}"#),
        "/vvvvid/ondemand/21/info/?conn_id=session" => (200, r#"{"data":{"title":"Series"}}"#),
        "/vvvvid/ondemand/21/season/3?conn_id=session" => (
            200,
            r#"{"data":[{"source_type":"video","video_id":4,"embed_info":"https://cdn.test/master","title":"Demo","season_number":1,"number":2,"show_title":"Series"}]}"#,
        ),
        "/anime/demo" => (
            200,
            r#"<title>Watch Demo Online - Test</title><div class="cat-eps"><a href="/ep"><iframe src="https://embed.wcostream.com/watch">"#,
        ),
        "/show" => (
            200,
            r#"<title>Demo | Watch</title><li><a href="/ep" class="sonra"><meta itemprop="embedURL" content="/mirror">"#,
        ),
        "/mirror" => (200, r#"get("/service")"#),
        "/service" => (200, r#"{"cdn":"https://cdn.test","enc":"id"}"#),
        "/watch?file=film.mp4" => (200, r#"getJSON("/getvidlink.php")"#),
        "/getvidlink.php" => (
            200,
            r#"{"server":"https://cdn.test","enc":"a","hd":"b","fhd":"c"}"#,
        ),
        "/galeria/1/2/?p=lista" => (
            200,
            r#"<title>A &amp; B</title><div data-url="https://gal.pless.pl/a.jpg">"#,
        ),
        "/escape" => (302, "https://outside.test/a"),
        _ => player_fixture(path),
    }
}

fn links() -> Result<()> {
    for (raw, expected) in [
        ("https://veoh.com/videos/XYZ", "http://youtube.com/v/one"),
        ("https://titfap.com/video/old", "https://video.test/3"),
        (
            "https://videofloppy.com/Video/abc-3",
            "https://cdn.test/e/file",
        ),
        ("https://viet69.gg/sample/", "https://cdn.test/x"),
        ("https://mtv.com/episode", "http://www.vevo.com/watch/XYZ"),
        (
            "https://volafile.io/r/room",
            "https://volafile.org/download/a/test.bin",
        ),
        (
            "https://vidsrc.net/embed/tv/tt1",
            "https://vidsrc.sh/embed/tv?imdb=tt1&season=1&episode=1",
        ),
    ] {
        let out = check(raw)?;
        assert_eq!(out.items[0].url.as_str(), expected, "{raw}");
        assert_eq!(out.partial, None, "{raw}");
    }
    for (raw, error) in [
        (
            "https://videobox.com/movie-details?contentId=1",
            Error::AccountRequired,
        ),
        ("https://video.fc2.com/account/3", Error::AccountRequired),
        ("https://videofloppy.com/Video/bad", Error::NotFound),
        ("https://vimm.net/vault/5", Error::CaptchaRequired),
        ("https://viper.to/secure/AB12", Error::CaptchaRequired),
        ("https://volafile.org/r/password", Error::PasswordRequired),
        ("https://wcostream.com/escape", Error::Unsupported),
    ] {
        assert_eq!(check(raw), Err(error), "{raw}");
    }
    Ok(())
}
fn files() -> Result<()> {
    let disk = check("http://vdisk.cn/abcd/")?;
    assert_eq!(disk.items.len(), 2);
    assert_eq!(disk.items[0].size, Some(2048));
    let v = check("https://vimm.net/vault/?p=play&id=4")?;
    assert_eq!(v.items[0].name.as_deref(), Some("Game"));
    assert_eq!(v.items[0].size, Some(2048));
    let board = check("https://vipergirls.to/threads/1-demo#post2")?;
    assert_eq!(board.items.len(), 1);
    assert_eq!(board.items[0].package.as_deref(), Some("Name"));
    let manga = check("https://viz.com/read/a/b/chapter/7")?;
    assert_eq!(manga.items.len(), 3);
    assert_eq!(manga.items[2].name.as_deref(), Some("7_b_002.jpg"));
    let fc = check("https://video.laxd.com/account/2")?;
    assert_eq!(fc.items.len(), 2);
    assert_eq!(fc.items[0].name.as_deref(), Some("User_Film.mp4"));
    let photos = check("https://vsco.co/artist")?;
    assert_eq!(photos.items.len(), 2);
    assert_eq!(photos.items[0].size, Some(42));
    assert_eq!(photos.items[1].name.as_deref(), Some("artist_y.mp4"));
    assert_eq!(
        check("https://wiadomosci.pless.pl/galeria/1/2")?
            .package
            .as_deref(),
        Some("A & B")
    );
    let opts = Options {
        max_pages: 1,
        ..Options::default()
    };
    assert_eq!(
        crawl(
            &url("http://vdisk.cn/abcd/")?,
            &opts,
            &CancelToken::default()
        )?
        .items
        .len(),
        1
    );
    Ok(())
}
fn media() -> Result<()> {
    let cloud = check("https://rapid-cloud.co/embed-2/v2/e-1/xyz?z=1")?;
    assert_eq!(cloud.items.len(), 2);
    assert_eq!(
        cloud.items[0].referer.as_ref().map(Url::as_str),
        Some("https://rapid-cloud.co/")
    );
    assert_eq!(check("https://vidbasic.top/embed/abcdefgh")?.items.len(), 2);
    assert_eq!(
        check("https://videacesky.cz/video/cesky")?.items[1]
            .name
            .as_deref(),
        Some("Story.cs.srt")
    );
    assert_eq!(
        check("https://vine.co/user")?.items[0].name.as_deref(),
        Some("Demo.mp4")
    );
    assert_eq!(
        check("https://pornxs.com/embed/13")?.partial,
        Some(Error::Unsupported)
    );
    assert_eq!(
        check("https://m.veporn.net/video/example")?
            .package
            .as_deref(),
        Some("Test")
    );
    assert_eq!(
        check("https://vvvvid.it/#!show/21/demo/3/4")?.items[0]
            .name
            .as_deref(),
        Some("Series_S01E02_Demo.mp4")
    );
    assert_eq!(
        check("https://www2.wcoforever.net/anime/demo")?.items.len(),
        2
    );
    assert_eq!(
        check("https://wcostream.com/show")?.items[1].url.as_str(),
        "https://cdn.test/getvid?evid=id"
    );
    assert_eq!(
        check("https://embed.wcostream.com/watch?file=film.mp4")?.items[0]
            .name
            .as_deref(),
        Some("film [FHD].mp4")
    );
    Ok(())
}

fn player_fixture(path: &str) -> (u16, &'static str) {
    match path {
        "/encoded" => (
            200,
            r#"var a = ""; var b = ["YzEyMA==", "YzExOQ==", "YzEwNA==", "YzY2", "YzM5", "YzUy", "YzExNA==", "YzExMA==", "YzExOQ==", "YzExOQ==", "YzExNg==", "YzExOQ==", "YzM5"]; a.replace(x) - 5"#,
        ),
        "/embed/movie/5" => (200, r#"data-api="/movie-api?id=5""#),
        "/movie-api?id=5" => (200, r#"{"src":"/movie-info"}"#),
        "/movie-info" => (
            200,
            r#"window.CFG={"isTvIndex":false,"playerUrl":"/player"};</script>"#,
        ),
        "/player" => (
            200,
            r#"window.CONFIG={"apiToken":"demo","api":"/assets?item=5"};</script>"#,
        ),
        "/assets?item=5&api_token=demo" => (
            200,
            r#"{"status_code":"200","data":{"title":"Film","backdrop":"https://cdn.test/art.jpg"},"default_subs":[{"url":"https://cdn.test/en.vtt"}]}"#,
        ),
        "/nick" => (
            200,
            r#"window.__DATA__ = {"children":[{"type":"VideoPlayer","props":{"media":{"video":{"config":{"uri":"demo"}}}}}]};"#,
        ),
        "/pmt/e1/access/index.html?uri=demo&configtype=edge&ref=https%3A%2F%2Fnick.de%2Fnick" => (
            200,
            r#"{"feed":{"title":"Demo","image":{"url":"https://cdn.test/thumb"},"items":[{"group":{"content":"https://media.mtvnservices.com/feed?device=mobile"}}]}}"#,
        ),
        "/feed?acceptMethods=hls&tveprovider=null&format=json" => (
            200,
            r#"{"package":{"video":{"item":[{"rendition":[{"method":"hls","src":"https://cdn.test/demo.m3u8"}],"transcript":[{"kind":"captions","typographic":[{"format":"vtt","src":"https://cdn.test/demo.vtt"}]}]}]}}}"#,
        ),
        "/embed-1/v3/e-1/key?z=1" => (200, r#""abcdefghijklmnopabcdefghijklmnopabcdefghijklmnop""#),
        "/embed-1/v3/e-1/getSources?id=key&_k=abcdefghijklmnopabcdefghijklmnopabcdefghijklmnop" => {
            (
                200,
                r#"{"encrypted":true,"tracks":[{"kind":"captions","file":"https://cdn.test/only.vtt"}]}"#,
            )
        }
        "/video/busy" => (200, "> Site is too crowded <"),
        "/video/gone" => (302, "https://titfap.com/"),
        "/embed/abcd1234?json" => (200, "[]"),
        "/embed/abcd1234" => (200, r#"<iframe id="embedvideo" src="/player?key=example">"#),
        "/vault/6" => (
            200,
            r#"<select id="dl_format"><option value="1">A</option><option value="2">B</option></select>let media = [{"ID":"9","GoodTitle":"R2FtZQ==","Zipped":0,"AltZipped":3}];"#,
        ),
        _ => (404, ""),
    }
}
fn players() -> Result<()> {
    let movie = check("https://vidsrc.sh/embed/movie/5")?;
    assert_eq!(movie.items.len(), 2);
    assert_eq!(movie.items[0].name.as_deref(), Some("Film.en.vtt"));
    let feed = check("https://nick.de/nick")?;
    assert_eq!(feed.items.len(), 3, "{feed:?}");
    assert_eq!(feed.items[2].name.as_deref(), Some("Demo.vtt"));
    let encrypted = check("https://streameeeeee.site/embed-1/v3/e-1/key?z=1")?;
    assert_eq!(encrypted.items.len(), 1);
    assert_eq!(encrypted.items[0].url.path(), "/only.vtt");
    let wco = check("https://wcostream.com/encoded")?;
    assert_eq!(wco.items[0].url.as_str(), "https://cdn.test/getvid?evid=id");
    let alt = check("https://vimm.net/vault/6")?;
    assert_eq!(alt.items.len(), 2);
    assert_eq!(alt.items[0].size, Some(3072));
    assert_eq!(alt.items[1].size, None);
    assert_eq!(
        check("https://vidbasic.top/embed/abcd1234"),
        Err(Error::Unsupported)
    );
    assert_eq!(
        check("https://titfap.com/video/busy"),
        Err(Error::RateLimited(None))
    );
    assert_eq!(check("https://titfap.com/video/gone"), Err(Error::NotFound));
    Ok(())
}
#[test]
fn bounds() -> Result<()> {
    let u = url("https://wcostream.com/show")?;
    let options = Options {
        max_items: 0,
        ..Options::default()
    };
    assert_eq!(
        crawl(&u, &options, &CancelToken::default()),
        Err(Error::Empty)
    );
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&u, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
