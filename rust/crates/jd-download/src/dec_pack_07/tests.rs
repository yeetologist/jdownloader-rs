use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "http://hooktube.com/watch?v=abcdefghijk",
    "https://cinemaphile.com/watch?v=abc_-123456",
    "https://hornoxe.com/post/",
    "https://hotfil.es/34",
    "https://hotfiles.eu/download/abc/34",
    "https://hotpornfile.org/story/1",
    "https://hqmaturetube.com/cms/watch/1.php",
    "https://huaban.com/boards/5",
    "http://hypem.com/track/ab",
    "https://icerbox.com/folder/aBCd1234",
    "https://icloud.com/sharedalbum/en-us/#ab-c",
    "https://www.ign.com/videos/abc",
    "https://imagefap.com/gallery.php?gid=12",
    "http://imagecurl.com/viewer.php?file=a.jpg",
    "https://girlswithmuscle.com/22/",
    "https://imagenetz.de/filesgroup/0123456789abcdef0123456789abcdef.html",
    "https://imageshack.com/user/xy",
    "http://imageshack.us/a/abc",
    "https://imaglr.com/post/27",
    "https://player.imcontent.me/v/xyz",
    "https://in91vip.win/go/ab",
    "https://lnk2.cc/abcd",
    "https://infidrive.net/file/32",
    "https://invidious.snopyta.org/watch?v=x",
    "https://invidious.kavin.rocks/watch?v=x",
    "https://invidious.zapashcanon.fr/watch?v=x",
    "https://invidious.fdn.fr/watch?v=x",
    "https://sub.yewtu.be/watch?v=x",
    "https://invidious.tube/watch?v=x",
    "https://invidious.xyz/watch?v=x",
    "https://invidiou.site/watch?v=x",
    "https://invidious.site/watch?v=x",
    "https://invidious.mservice.ru.com/watch?v=x",
    "https://tube.connect.cafe/watch?v=x",
    "https://vid.mint.lgbt/watch?v=x",
    "http://is.gd/aB1",
    "https://iwara.tv/users/test/videos",
    "https://trollvids.com/videos/ab",
    "https://www.iwara.ai/playlist/ab-c",
    "https://javcl.com/a-b",
    "https://javfree.sh/22/hello.html",
    "https://javhd.com/en/id/1/a",
    "https://javhd.today/2/abc/",
    "https://javhdz.today/3/test/",
    "https://jianguoyun.com/p/share#dir=%2Fdocs",
];

#[test]
fn java_patterns() -> Result<()> {
    let mut domains = HashSet::new();
    for raw in CASES {
        let u = url(raw)?;
        let site = site_host(&u).ok_or(Error::InvalidUrl)?;
        assert!(is_container(&u), "{u}");
        assert!(domains.insert(site));
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(link_id(&u), Some(v.to_string()));
        assert_eq!(canonical(&v), Some(v.clone()));
        assert_eq!(v.fragment(), u.fragment());
        assert_eq!(
            v.scheme(),
            if site == "imagecurl.com" {
                "http"
            } else {
                "https"
            }
        );
        if site == "imageshack.us" {
            assert_eq!(v.host_str(), Some("imageshack.com"));
        }
    }
    assert_eq!(domains.len(), 45);
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    for raw in [
        "https://is.gd.bad/a",
        "https://evil@is.gd/a",
        "https://is.gd:9000/a",
        "ftp://is.gd/a",
        "https://hornoxe.com/category/",
        "https://hotpornfile.org/page/1",
        "https://hooktube.com/watch?v=a&list=2",
        "https://icloud.com/sharedalbum/",
        "https://imagefap.com/gallery/search=1",
        "https://icerbox.com/folder/aaaa",
        "https://www.player.imcontent.me/v/a",
        "https://ign.com/videos/a",
        "https://imagecurl.com/viewer.php?file=a.jpg",
    ] {
        let u = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
        assert!(!is_container(&u), "{u}");
        assert_eq!(link_id(&u), None);
    }
    Ok(())
}

fn check(raw: &str) -> Result<Output> {
    crawl(&url(raw)?, &Options::default(), &CancelToken::default())
}

#[test]
fn local_conversions_and_limits() -> Result<()> {
    for raw in [
        "https://hooktube.com/watch?v=abcdefghijk",
        "https://yewtu.be/watch?v=abcdefghijk",
    ] {
        assert_eq!(
            check(raw)?.items[0].url.as_str(),
            "https://www.youtube.com/watch?v=abcdefghijk"
        );
    }
    assert_eq!(
        check("https://cinemaphile.com/watch?v=short"),
        Err(Error::NotFound)
    );
    assert_eq!(
        check("https://imagefap.com/photo/45")?.items[0]
            .url
            .as_str(),
        "https://www.imagefap.com/photo/45/"
    );
    let token = CancelToken::default();
    let u = url("https://is.gd/a")?;
    assert_eq!(
        crawl(
            &u,
            &Options {
                max_items: 0,
                ..Options::default()
            },
            &token
        ),
        Err(Error::Empty)
    );
    token.cancel();
    assert_eq!(
        crawl(&u, &Options::default(), &token),
        Err(Error::Cancelled)
    );
    Ok(())
}

fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/aB1" | "/fisier/redirect/a/34" => (302, "https://cdn.test/one"),
        "/preview" => (
            200,
            r#"the destination shown: -<br /><a href="https://cdn.test/two">"#,
        ),
        "/download/abc/34" => (200, r#"<div data-host="a" data-host="a" data-host="b">"#),
        "/fisier/redirect/b/34" => (429, ""),
        "/story/1" | "/go/ab" => (200, "<form action='/go/ab'>"),
        "/cms/watch/1.php" => (200, r#"<h2>Video</h2><input value="id_video=491">"#),
        "/post/" => (
            200,
            r#"<meta property="og:title" content="Art &amp; Co" /><img src="https://hornoxe.com/wp-content/picdumps/a.jpg"><a href="https://hornoxe.com/post/2/">2"#,
        ),
        "/post/2/" => (
            200,
            r#"<img src="https://hornoxe.com/wp-content/picdumps/b.jpg">"#,
        ),
        "/api/v1/folder?id=aBCd1234" => (
            200,
            r#"{"name":"Box","files":[{"name":"a.dat","size":"32","id":"abcd"}],"folders":[{"id":"87654321"}]}"#,
        ),
        "/boards/5" => (
            200,
            r#"<title>Board</title><script type="application/json">{"props":{"pageProps":{"serversideBoard":{"pin_count":1},"serverSidePins":[{"pin_id":7,"user_id":1,"file":{"key":"ab"}}]}}}</script>"#,
        ),
        "/track/ab" => (
            200,
            r#"<script id="displayList-data">{"tracks":[{"artist":"A","song":"B","key":"test"}]}</script>"#,
        ),
        s if s.starts_with("/serve/source/ab/test?_=") => {
            (200, r#"{"url":"https://cdn.test/a.mp3"}"#)
        }
        "/ab-c/sharedstreams/webstream" => (
            200,
            r#"{"userFirstName":"A","userLastName":"B","streamName":"Pictures","photos":[{"photoGuid":"g","derivatives":{"a":{"checksum":"small","fileSize":10},"b":{"checksum":"large","fileSize":"420"}}}]}"#,
        ),
        "/ab-c/sharedstreams/webasseturls" if body.contains("large") && !body.contains("small") => {
            (
                200,
                r#"{"items":{"large":{"url_location":"cdn.test","url_path":"/a.jpg?k=42"}}}"#,
            )
        }
        "/videos/abc" => (
            200,
            r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"video":{"assets":[{"url":"https://cdn.test/v.mp4","height":720}]}}}}</script>"#,
        ),
        "/videos/def" => (
            200,
            r#"<script type="application/ld+json">{"@type":"VideoObject","name":"Movie","embedUrl":"https://host.test/movie"}</script>"#,
        ),
        _ => other_fixture(path, body),
    }
}

fn other_fixture(path: &str, body: &str) -> (u16, &'static str) {
    match path {
        "/gallery.php?gid=12&view=2&page=0" => (
            200,
            r##"<font itemprop="name">Land</font>Uploaded by A</font><span id="img_11_desc"><font face=verdana color="#000000"><i>a.jpg</i>page=1"##,
        ),
        "/gallery.php?gid=12&view=2&page=1" => {
            (200, r#"<span id="img_12_desc"><font><i>a.jpg</i>"#)
        }
        "/viewer.php?file=a.jpg" => (200, r#"<a href="https://cdn.imagecurl.com/images/a.jpg">"#),
        "/22/" => (
            200,
            r#"<title>A</title><a href="/full.jpg">Link to full-size"#,
        ),
        "/filesgroup/0123456789abcdef0123456789abcdef.html" => (
            200,
            r##"<h3 class='panel-title text-strong'>Folder</h3><a href="#file1">file.zip<small>3 MB</small><input class='gDownloadLink' value='https://imagenetz.de/abc'>"##,
        ),
        "/v2/albums/abc?limit=1&offset=0&password=" => (401, ""),
        "/v2/albums/abc?limit=1&offset=0&password=a%26b" => (200, r#"{"result":{"total":1}}"#),
        "/v2/albums/abc?limit=200&offset=0&password=a%26b" => (
            200,
            r#"{"result":{"images":[{"owner":{"username":"A"},"album":{"title":"B"},"filename":"a.jpg","id":"xyz"}]}}"#,
        ),
        "/post/27" => (
            200,
            r#"<div id="app" data-page="{&quot;props&quot;:{&quot;post&quot;:{&quot;data&quot;:{&quot;user&quot;:{&quot;name&quot;:&quot;me&quot;},&quot;media&quot;:[{&quot;media_url&quot;:&quot;https://cdn.test/m.jpg&quot;}]}}}}">"#,
        ),
        "/v/xyz" => (200, "code = 'abcd'"),
        "/v2/getVideo" if body == "key=dcba&sv=" => (
            200,
            r#"{"jid":"Test-One","data":"SRBHQF4QCBBaRkZCQQgdHVFWXBxGV0FGHVMcXwFHChBP"}"#,
        ),
        "/file/32" => (
            200,
            r#"<title>Download a.zip | InfiDrive</title>Size: <b>42 B</b>{\"file_id\":\"g1\",\"url\":\"https://cdn.test/f\"}"#,
        ),
        "/profile/test" => (200, r#"{"user":{"id":"aa","name":"A"}}"#),
        "/videos?sort=date&user=aa&page=0" => (
            200,
            r#"{"limit":1,"count":1,"results":[{"id":"a","title":"Clip"}]}"#,
        ),
        "/videos?sort=date&user=aa&page=1" => (
            200,
            r#"{"limit":2,"count":1,"results":[{"id":"b","embedUrl":"https://cdn.test/b"}]}"#,
        ),
        "/playlist/ab-c?page=0" => (200, r#"{"playlist":{"title":"P"},"results":[{"id":"a"}]}"#),
        "/video/ab" => (200, r#"{"private":true}"#),
        "/a-b" | "/watch" => (
            200,
            r#"<h1>Clip</h1><div id="videoPlayer" data-id="11"><button value="VUklICEPQn43MhRPNisnOVYz" class="player-ep">"#,
        ),
        "/22/hello.html" => (200, r#"player#ab""#),
        "/stream/ab" => (200, r#"<iframe src="https://cdn.test/embed"></iframe>"#),
        "/en/id/1/a" => (
            200,
            r#"<title>One</title><img :images="[{&quot;src&quot;:&quot;https://cdn.test/1.jpg&quot;}]">"#,
        ),
        "/2/abc/" => (200, "playEmbed('https://cdn.test/1') /abc/?link=2"),
        "/abc/?link=2" => (200, "window.open('https://cdn.test/2')"),
        "/p/share" => (200, "var PageInfo = {isdir:true,name:'Root'};"),
        s if s.starts_with("/d/ajax/dirops/pubDIRBrowse?hash=share&relPath=%2Fdocs&_=") => (
            200,
            r#"{"objects":[{"type":"directory","relPath":"/docs/sub"},{"type":"file","relPath":"/docs/item.txt","size":21}]}"#,
        ),
        s if s.starts_with(
            "/d/ajax/dirops/pubDIRLink?k=share&dn=null&p=%2Fdocs%2Fitem.txt&forwin=1&_=",
        ) =>
        {
            (200, r#"{"url":"https://cdn.test/item.txt"}"#)
        }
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
    if std::env::var_os("JD_PACK_07_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        albums()?;
        files()?;
        media()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_07::tests::loopback"])
        .env("JD_PACK_07_TEST_CHILD", "1")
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

fn albums() -> Result<()> {
    let out = check(CASES[2])?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.package.as_deref(), Some("Art & Co"));
    assert_eq!(check(CASES[7])?.items[0].name.as_deref(), Some("7.jpg"));
    let cloud = check(CASES[10])?;
    assert_eq!(cloud.items[0].size, Some(420));
    assert_eq!(cloud.items[0].name.as_deref(), Some("a.jpg"));
    assert_eq!(cloud.package.as_deref(), Some("A B - Pictures"));
    let gallery = check(CASES[12])?;
    assert_eq!(
        gallery.items[1].name.as_deref(),
        Some("A - Land - 0002 - a.jpg_0002.jpg")
    );
    assert_eq!(
        check(CASES[13])?.items[0].url.host_str(),
        Some("cdn.imagecurl.com")
    );
    assert_eq!(check(CASES[14])?.items[0].name.as_deref(), Some("22 A.jpg"));
    assert_eq!(check(CASES[17]), Err(Error::PasswordRequired));
    let options = Options {
        password: Some("a&b".to_owned()),
        ..Options::default()
    };
    let out = crawl(&url(CASES[17])?, &options, &CancelToken::default())?;
    assert_eq!(out.items[0].password.as_deref(), Some("a&b"));
    assert_eq!(out.items[0].name.as_deref(), Some("A - B_a.jpg"));
    assert_eq!(check(CASES[18])?.package.as_deref(), Some("me - 27"));
    Ok(())
}

fn files() -> Result<()> {
    let hot = check(CASES[4])?;
    assert_eq!(hot.partial, Some(Error::RateLimited(None)));
    assert_eq!(hot.items.len(), 1);
    assert_eq!(check(CASES[5]), Err(Error::CaptchaRequired));
    assert_eq!(check(CASES[20]), Err(Error::CaptchaRequired));
    let folder = check(CASES[9])?;
    assert_eq!(folder.items[0].size, Some(32));
    assert!(is_container(&folder.items[1].url));
    assert_eq!(check(CASES[15])?.items[0].name.as_deref(), Some("file.zip"));
    let drive = check(CASES[22])?;
    assert_eq!(
        drive.items[0].url.as_str(),
        "https://drive.google.com/file/d/g1"
    );
    assert_eq!(drive.items[1].name.as_deref(), Some("a.zip"));
    assert_eq!(
        check(CASES[35])?.items[0].url.as_str(),
        "https://cdn.test/one"
    );
    assert_eq!(
        check("https://is.gd/preview")?.items[0].url.as_str(),
        "https://cdn.test/two"
    );
    assert_eq!(check("https://is.gd/404"), Err(Error::NotFound));
    let out = check(CASES[44])?;
    assert_eq!(out.items[0].url.fragment(), Some("dir=%2Fdocs%2Fsub"));
    assert_eq!(out.items[1].size, Some(21));
    Ok(())
}

fn media() -> Result<()> {
    assert_eq!(check(CASES[6])?.items[0].url.path(), "/video491/");
    assert_eq!(check(CASES[8])?.items[0].name.as_deref(), Some("A - B.mp3"));
    assert_eq!(
        check(CASES[11])?.items[0].name.as_deref(),
        Some("abc_720.mp4")
    );
    assert_eq!(
        check("https://www.ign.com/videos/def")?.items[0]
            .url
            .as_str(),
        "https://host.test/movie"
    );
    assert_eq!(check(CASES[19])?.items[0].url.path(), "/a.m3u8");
    assert_eq!(check(CASES[36])?.items.len(), 2);
    assert_eq!(check(CASES[37]), Err(Error::AccountRequired));
    assert_eq!(check(CASES[38])?.package.as_deref(), Some("P"));
    assert_eq!(check("https://javcl.com/watch")?.items[0].url.path(), "/v");
    let clip = check(CASES[39])?;
    assert_eq!(clip.items[0].url.as_str(), "https://cdn.test/v");
    assert_eq!(clip.items[0].referer, Some(url(CASES[39])?));
    assert_eq!(check(CASES[40])?.items.len(), 1);
    let out = check(CASES[41])?;
    assert_eq!(out.items[0].name.as_deref(), Some("One_1.jpg"));
    assert_eq!(out.items.len(), 2);
    assert_eq!(check(CASES[42])?.items.len(), 2);
    Ok(())
}

#[test]
fn alternate_java_routes() -> Result<()> {
    for raw in [
        "https://www.hqmaturetube.com/go?vx=Ab%2B==",
        "https://hypem.com/item/a",
        "https://hypem.com/go/a/b",
        "https://ign.com/videos/2001/01/02/news",
        "https://uk.ign.com/game/3/video/embed",
        "https://www.ign.com/dor/objects/1/a/videos/name2.html",
        "https://imagefap.com/organizer/5",
        "https://imagefap.com/usergallery.php?userid=12&folderid=-1",
        "https://imagefap.com/showfavorites.php?userid=2",
        "https://imagefap.com/pictures/23/test",
        "https://imagefap.com/gallery/13",
        "https://imagefap.com/photo/9/",
        "https://imagefap.com/gallery.php?pgid=123",
        "https://imagenetz.de/download/0123456789abcdef0123456789abcdef.html",
        "https://imagenetz.de/vor-download.php?shortkey=ab",
        "https://imagenetz.de/abc",
        "https://ecchi.iwara.tv/profile/abc",
        "https://iwara.tv/video/ab",
        "https://javhd.com/en/studio/room/a/video/b",
        "https://jianguoyun.com/p/abc",
    ] {
        let u = url(raw)?;
        assert_eq!(canonical(&u), Some(u.clone()), "{raw}");
    }
    Ok(())
}
