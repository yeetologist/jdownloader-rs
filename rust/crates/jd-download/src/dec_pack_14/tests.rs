use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};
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
    let mime = if path == "/zip/file" {
        "application/zip"
    } else {
        "text/html"
    };
    let location = if status == 302 {
        format!("Location: {body}\r\n")
    } else {
        String::new()
    };
    write!(
        stream,
        "HTTP/1.1 {status} Test\r\n{location}Content-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn loopback() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("JD_PACK_14_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        pages()?;
        redirects()?;
        media()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_14::tests::loopback"])
        .env("JD_PACK_14_TEST_CHILD", "1")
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

const POSITIVE: &[&str] = &[
    "http://snurl.com/ab_c",
    "https://x.snipurl.com/abc",
    "https://sn.im/AB",
    "https://snipr.com/1",
    "https://solarmovie.cx/movie/foo-1",
    "https://m.solarmovie.cr/movie/abc-123",
    "https://solarmovie.one/movie/a_b-3",
    "https://soundsnap.com/node/45",
    "https://soundclick.com/music?bandID=1",
    "https://spiegel.de/fotostrecke/new-12.html",
    "https://spon.de/xy",
    "https://isrbx.me/123-album.html",
    "https://isbox.net/234-test.html",
    "https://biq.to/go/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "https://sta.sh/zip/file",
    "http://stahomat.cz/detail/test",
    "http://stahomat.sk/detail/2",
    "https://stayonline.pro/l/ab",
    "https://link.storjshare.io/s/0123456789abcdefghijklmnopqr/root/a?view=1",
    "https://stream-mdh.co/view/test/abc",
    "https://streamrecorder.io/userrecordings/recording/1",
    "https://subsource.net/subtitles/a-title",
    "https://suicidegirls.com/girls/name/album/12/set/",
    "https://sweetporn.org/one-a/",
    "https://sitesrip.org/slug",
    "https://pornrips.org/slug",
    "https://hdpornclub.biz/slug",
    "https://swrmediathek.de/player.htm?show=ab-12",
    "https://sexuria.net/1-test-a.html",
    "https://sexuria.org/1-test.html",
    "https://sexuria.com/v1/dl_links_1_2.html",
    "https://sexuria.to/out.php?id=3&part=1&link=1",
    "https://sxyprn.com/post/0123456789abc.html",
    "https://sxyprn.net/blog/0123456789abc/1.html",
    "https://szort.pl/xyz",
    "https://en.taiwebs.com/post-12.html",
    "https://br0wsers.com/blog/detail/test-4-5.html",
    "https://ted.com/talks/lang/en/name",
    "https://terabytez.org/0123456789abcdef/name",
    "https://israbox-music.com/1-a.html",
    "https://ted.com/playlists/1/name",
    "https://ted.com/slug?language=en",
    "https://streamrecorder.io/clip/test",
    "https://streamrecorder.io/userrecordings/playlist/2",
    "https://streamrecorder.io/userrecordings",
    "https://suicidegirls.com/members/name/",
    "https://sexuria.com/Pornos_Kostenlos_info_2.html",
    "https://stream-mdh.co/video/test/abc",
];
const NEGATIVE: &[&str] = &[
    "https://snurl.com/sp-am",
    "https://solarmovie.cx/movie/no",
    "https://soundsnap.com/node/no",
    "https://soundclick.com/?songID=1",
    "https://spon.de/a-b",
    "https://isrbx.me/go/123",
    "https://biq.to/1-test.html",
    "https://sta.sh/zip/a/b",
    "https://stahomat.sk/detail/x",
    "https://stayonline.pro/l/-",
    "https://storjshare.io/s/0123456789abcdefghijklmnopqr/root",
    "https://stream-mdh.co/view/foo",
    "https://streamrecorder.io/clip/a/b",
    "https://subsource.net/subtitle/one",
    "https://suicidegirls.com/girls/name",
    "https://sweetporn.org/tag/item",
    "https://sitesrip.org/wp-content/item",
    "https://pornrips.org/category/test",
    "https://swrmediathek.de/player.htm?show=xyz",
    "https://sexuria.net/no.html",
    "https://sexuria.to/out.php?id=3",
    "https://sxyprn.net/",
    "https://szort.pl/style.css",
    "https://taiwebs.com/foo.html",
    "https://br0wsers.com/blog/detail/test-1.html",
    "https://ted.com/talks/not-valid",
    "https://terabytez.org/0123456789abcde",
];
#[test]
fn java_patterns() -> Result<()> {
    let mut domains = HashSet::new();
    for raw in POSITIVE {
        let u = url(raw)?;
        assert!(is_container(&u), "{u}");
        domains.insert(site_host(&u).ok_or(Error::InvalidUrl)?);
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(link_id(&u), Some(v.to_string()));
        assert_eq!(canonical(&v), Some(v.clone()));
        assert_eq!(
            v.scheme(),
            if raw.contains("stahomat.") {
                "http"
            } else {
                "https"
            }
        );
        if raw.contains("sexuria.to") {
            assert_eq!(v.host_str(), Some("sexuria.com"));
        }
        if raw.contains("storjshare.io") {
            assert_eq!(v.query(), None);
        }
    }
    assert_eq!(domains.len(), 39);
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    for raw in NEGATIVE.iter().chain(&[
        "https://snurl.com.bad/test",
        "https://ted.com:1234/talks/foo",
        "http://evil@sn.im/abc",
        "ftp://sn.im/test",
    ]) {
        let u = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
        assert!(!is_container(&u), "{raw}");
        assert_eq!(link_id(&u), None);
    }
    Ok(())
}
fn check(raw: &str) -> Result<Output> {
    crawl(&url(raw)?, &Options::default(), &CancelToken::default())
}
#[test]
fn local_paths() -> Result<()> {
    for raw in [
        "http://stahomat.cz/detail/1",
        "https://streamrecorder.io/clip/abc",
    ] {
        assert_eq!(check(raw), Err(Error::AccountRequired));
    }
    assert_eq!(
        check("https://soundclick.com/?bandID=3&ID=4")?.items[0]
            .url
            .as_str(),
        "https://www.soundclick.com/music/songInfo.cfm?songID=4"
    );
    assert_eq!(
        check("https://sexuria.to/out.php?id=3&part=1&link=1")?.items[0]
            .url
            .as_str(),
        "https://sexuria.com/Pornos_Kostenlos_liebe_3.html"
    );
    let token = CancelToken::default();
    let u = url("https://sn.im/key")?;
    assert_eq!(
        crawl(
            &u,
            &Options {
                max_pages: 0,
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
        "/movie/foo-1/watching" => (
            200,
            r#"<meta name="description" content="Watch A &amp; B Online For Free"><a data-file="https://cdn.test/film" data-id="1"><iframe id="iframe-embed" src="//cdn.test/embed">"#,
        ),
        "/node/45" => (200, r#"node-1 node/2 node-1 "nid":4"#),
        "/node/46" => (200, r#""nid":"39""#),
        "/music?bandID=1" => (
            200,
            r#"<div id="sclkArtist_pageHead_name">A</div><a data-songid="42">songid=2"#,
        ),
        "/ajax/linkView.php" if body == "id=ab&ref=" => {
            (200, r#"{"value":"https:\/\/cdn.test\/result"}"#)
        }
        "/ajax/linkView.php" => (200, r#"{"status":"error"}"#),
        "/s/0123456789abcdefghijklmnopqr/root/a" => (
            200,
            r#"<a class="directory-link" href="/file?view=1"><span class="directory-name">Item A</span><span class="directory-size">2 KiB</span></a>"#,
        ),
        "/s/0123456789abcdefghijklmnopqr/root/b" => (200, r#"?download=1<p class="mt-3">10 B</p>"#),
        "/s/0123456789abcdefghijklmnopqr/root/private" => (403, ""),
        "/v1/subtitles/a-title" => (
            200,
            r#"{"movie":{"title":"A Title"},"subtitles":[{},{"id":1,"language":"en","link":"/abc"},{"id":"1","link":"other"}]}"#,
        ),
        "/girls/name/album/12/set/" => (
            200,
            r#"<h2 class="title">Set</h2><li class="photo-container" id="thumb-3" data-index="0"><a href="https://cdn.test/1.jpg">"#,
        ),
        "/members/name/" => (200, ""),
        "/members/name/photos/view/photosets/" => (
            200,
            r#""/members/name/album/1/a/" "/members/name/album/2/a/" "/members/name/album/3/a/" "/members/name/album/4/a/" "/members/name/album/5/a/" "/members/name/album/6/a/" "/members/name/album/7/a/" "/members/name/album/8/a/" "/members/name/album/9/a/""#,
        ),
        "/members/name/photos/?partial=true&offset=9" => (
            200,
            r#""/members/name/album/10/a/" "/members/name/album/1/a/""#,
        ),
        "/girls/locked/" => (200, "album-join-message"),
        "/one-a/" => (
            200,
            r#"<a href="/goto?xaHxR0xcHxM6xLyx9jxZGx4uxdGxVzxdCx9nxb3xRv"><img src="https://cdn.test/thumb">get_download_link('abc')"#,
        ),
        "/get_file.php" if body == "id=abc" => (
            200,
            r#"{"htmlcode":"<a href=\"https://cdn.test/result\">"}"#,
        ),
        "/1-test-a.html" => (
            200,
            r#"<strong>Password file</strong></td><td>secret</td><a target="_blank" href="https://cdn.test/file" class="btn vertab">"#,
        ),
        "/v1/Pornos_Kostenlos_info_2.html" => (200, "<strong>Passwort:</strong></td><td>abc</td>"),
        "/v1/dl_links_1_2.html" => (
            200,
            r#"value="https://sexuria.com/out.php?id=2&part=1&link=1" readonly"#,
        ),
        "/out.php?id=2&part=1&link=1" | "/xy" | "/artikel/1" => (302, "https://cdn.test/result"),
        "/key" if body == "token=1&pkey=ok%26" => (302, "https://cdn.test/result"),
        "/key" => (
            200,
            r#"Please enter a passcode to continue to <form name="pkeyform"><input type="hidden" name="token" value="1"></form>"#,
        ),
        "/zip/file" => (200, "file"),
        "/player.htm?show=ab-12" => (302, "https://www.ardmediathek.de/video/item/0123456789"),
        "/0123456789abcdef/name" => (302, "https://terabytez.org/abcdefghijkl"),
        "/0123456789abcdef" => (302, "https://cdn.test/abcdefghijkl"),
        "/xyz" => (
            200,
            r#"<frame name="strona" src="https://cdn.test/result">"#,
        ),
        "/123-album.html" => (
            200,
            r#"<h1 itemprop="name">VA - my album FLAC</h1><a href="https://cdn.test/x"><a href="https://discogs.com/x"><img src="https://isrbx.me/uploads/thumbs/cover.jpg">"#,
        ),
        "/post-12.html" => (
            200,
            r#"<a href="https://br0wsers.com/blog/detail/test-4-5.html"> https://cdn.test/x"#,
        ),
        "/data.php" if body == "ils=5&tlv=4&actions=bannersxyz" => (
            200,
            r#"<a id="various1" href="https://br0wsers.com/dl/goo/x/YWJj?a=1&ref=RmlsZQ=="><a id="various1" href="https://br0wsers.com/dlfast/x/aHR0cHM6Ly9jZG4udGVzdC94">"#,
        ),
        _ => media_fixture(path),
    }
}
fn media_fixture(path: &str) -> (u16, &'static str) {
    match path {
        "/" => (200, ""),
        "/embed/abc" => (
            200,
            "var _evitem = 'alpha.beta'; embedDecrypt('ZHRoR0gyWjhnenpGT1BjRTR2dWV2ZE1tUmFoWHJSSC9Md0xDKzgrQ25uWT0=')",
        ),
        "/video/test/abc" => (
            200,
            r#"<title>Film</title><iframe src="https://cdn.test/embed">"#,
        ),
        "/fotostrecke/new-12.html" => (
            200,
            r#"<img data-image-el class="mx-auto" src="https://cdn.test/a.png">"#,
        ),
        "/video/story" => (
            200,
            r#"<div data-settings="{&quot;apiUrl&quot;:&quot;https://cdn.jwplayer.com&quot;,&quot;mediaId&quot;:&quot;abcd&quot;}">"#,
        ),
        "/v2/media/abcd" => (
            200,
            r#"{"playlist":[{"title":"News","pubdate":0,"sources":[{"type":"video/mp4","file":"https://cdn.test/n.mp4","label":"HD"}]}]}"#,
        ),
        "/post/0123456789abc.html" => (
            200,
            r"<meta property='og:title' content='Test on SexyPorn'/><textarea class='PostEditTA'>https://cdn.test/item</textarea>",
        ),
        "/find.html" => (
            200,
            r"<div class='post_el_small'><a href='/post/0123456789abc.html' title='Title'><span class='post_vid_thumb'></span></a></div><a href='/find.html?page=2'>",
        ),
        "/talks/lang/en/name" => (
            200,
            r#"<script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"videoData":{"title":"Talk","videoPlayerData":{"resources":{"h264":[{"file":"https://cdn.test/video","bitrate":450}],"hls":{"stream":"https://cdn.test/master.m3u8"}}}}}}}</script>"#,
        ),
        "/playlists/1/name" => (
            200,
            r#"<script type="application/json">{"props":{"pageProps":{"playlist":{"title":"List","videos":{"nodes":[{"canonicalUrl":"https://ted.com/talks/name"}]}}}}}</script>"#,
        ),
        "/talks/external" => (
            200,
            r#"<iframe src="https://www.youtube.com/embed/example">"#,
        ),
        "/talks/limited" => (429, ""),
        "/talks/captcha" => (403, r#"<div class="g-recaptcha">"#),
        _ => (404, ""),
    }
}
fn pages() -> Result<()> {
    let movie = check("https://solarmovie.cx/movie/foo-1")?;
    assert_eq!(movie.package.as_deref(), Some("A & B"));
    assert_eq!(movie.items.len(), 2);
    assert_eq!(check("https://soundsnap.com/node/45")?.items.len(), 2);
    assert_eq!(
        check("https://soundsnap.com/node/46")?.items[0].url.path(),
        "/node/39"
    );
    assert_eq!(
        check("https://soundclick.com/music?bandID=1")?.items[0]
            .name
            .as_deref(),
        Some("A - 42.mp3")
    );
    let prefix = "https://link.storjshare.io/s/0123456789abcdefghijklmnopqr/root";
    let dir = check(&format!("{prefix}/a?view=1"))?;
    assert_eq!(dir.items[0].size, Some(2048));
    assert_eq!(dir.items[0].subdir.as_deref(), Some("root/a"));
    assert_eq!(dir.items[0].url.query(), Some("download=1"));
    let single = check(&format!("{prefix}/b"))?;
    assert_eq!(single.items[0].subdir.as_deref(), Some("root"));
    assert_eq!(
        check(&format!("{prefix}/private")),
        Err(Error::AccountRequired)
    );
    let subs = check("https://subsource.net/subtitles/a-title")?;
    assert_eq!(subs.items.len(), 1);
    assert_eq!(subs.items[0].name.as_deref(), Some("a-title_en_1.zip"));
    assert_eq!(subs.items[0].url.path(), "/subtitle/abc");
    let set = check("https://suicidegirls.com/girls/name/album/12/set/")?;
    assert_eq!(set.items[0].name.as_deref(), Some("1_name - Set.jpg"));
    let profile = url("https://suicidegirls.com/members/name/")?;
    assert_eq!(check(profile.as_str())?.items.len(), 10);
    assert_eq!(
        crawl(
            &profile,
            &Options {
                max_pages: 1,
                ..Options::default()
            },
            &CancelToken::default()
        )?
        .items
        .len(),
        9
    );
    assert_eq!(
        check("https://suicidegirls.com/girls/locked/"),
        Err(Error::AccountRequired)
    );
    let sweet = check("https://sweetporn.org/one-a/")?;
    assert_eq!(sweet.partial, None);
    assert_eq!(sweet.items.len(), 3);
    assert_eq!(sweet.items[2].url.path(), "/goto");
    let sr = check("https://isrbx.me/123-album.html")?;
    assert_eq!(sr.package.as_deref(), Some("My Album"));
    assert_eq!(sr.items.len(), 3);
    assert_eq!(
        check("https://sexuria.net/1-test-a.html")?.items[0]
            .password
            .as_deref(),
        Some("secret")
    );
    assert_eq!(
        check("https://sexuria.com/v1/dl_links_1_2.html")?.items[0]
            .password
            .as_deref(),
        Some("abc")
    );
    Ok(())
}
fn redirects() -> Result<()> {
    for raw in [
        "https://stayonline.pro/l/ab",
        "https://spon.de/xy",
        "https://spiegel.de/artikel/1",
        "https://szort.pl/xyz",
    ] {
        assert_eq!(check(raw)?.items[0].url.as_str(), "https://cdn.test/result");
    }
    assert_eq!(check("https://stayonline.pro/l/gone"), Err(Error::NotFound));
    let key = url("https://sn.im/key")?;
    assert_eq!(check(key.as_str()), Err(Error::PasswordRequired));
    let pass = Options {
        password: Some("ok&".to_owned()),
        ..Options::default()
    };
    assert_eq!(
        crawl(&key, &pass, &CancelToken::default())?.items[0]
            .url
            .path(),
        "/result"
    );
    assert_eq!(check("https://sta.sh/zip/file")?.items[0].size, Some(4));
    assert_eq!(
        check("https://swrmediathek.de/player.htm?show=ab-12")?.items[0]
            .url
            .host_str(),
        Some("www.ardmediathek.de")
    );
    assert_eq!(
        check("https://terabytez.org/0123456789abcdef/name")?.items[0]
            .url
            .path(),
        "/abcdefghijkl"
    );
    assert_eq!(
        check("https://terabytez.org/0123456789abcdef"),
        Err(Error::NotFound)
    );
    let tai = check("https://en.taiwebs.com/post-12.html")?;
    assert_eq!(tai.items.len(), 1);
    let mirrors = check(tai.items[0].url.as_str())?;
    assert_eq!(mirrors.package.as_deref(), Some("File"));
    assert_eq!(
        mirrors.items[0].url.as_str(),
        "https://drive.google.com/file/d/abc"
    );
    assert_eq!(mirrors.items[1].url.as_str(), "https://cdn.test/x");
    assert_eq!(mirrors.items[1].password.as_deref(), Some("taiwebs.com"));
    Ok(())
}
fn media() -> Result<()> {
    assert_eq!(
        check("https://stream-mdh.co/view/test/abc")?.items[0]
            .url
            .as_str(),
        "https://cdn.test/embed"
    );
    assert_eq!(
        check("https://stream-mdh.co/video/test/abc")?.items[0]
            .name
            .as_deref(),
        Some("Film")
    );
    assert_eq!(
        check("https://spiegel.de/fotostrecke/new-12.html")?.items[0]
            .name
            .as_deref(),
        Some("new-1.png")
    );
    assert_eq!(
        check("https://spiegel.de/video/story")?.items[0]
            .name
            .as_deref(),
        Some("1970-01-01_News_HD.mp4")
    );
    let post = check("https://sxyprn.com/post/0123456789abc.html")?;
    assert_eq!(post.items[1].name.as_deref(), Some("Test.mp4"));
    assert_eq!(check("https://sxyprn.net/find.html")?.items.len(), 2);
    let talk = check("https://ted.com/talks/lang/en/name")?;
    assert_eq!(talk.items[0].name.as_deref(), Some("Talk_450.mp4"));
    assert_eq!(talk.items[1].url.path(), "/master.m3u8");
    assert_eq!(
        check("https://ted.com/playlists/1/name")?
            .package
            .as_deref(),
        Some("List")
    );
    assert_eq!(
        check("https://ted.com/talks/external")?.items[0].url.path(),
        "/embed/example"
    );
    assert_eq!(check("https://ted.com/talks/gone"), Err(Error::NotFound));
    assert_eq!(
        check("https://ted.com/talks/limited"),
        Err(Error::RateLimited(None))
    );
    assert_eq!(
        check("https://ted.com/talks/captcha"),
        Err(Error::CaptchaRequired)
    );
    Ok(())
}
