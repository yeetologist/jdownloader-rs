use super::*;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    time::{Duration, Instant},
};

const CASES: &[&str] = &[
    "https://massengeschmack.tv/clip/a1",
    "https://mdh.to/link/1/2",
    "https://me2line.com/data-id=42",
    "https://media.ccc.de/v/test",
    "https://metartnetwork.com/model/name/gallery/2020/a",
    "https://metart.com/model/name/gallery/2020/a",
    "https://sexart.com/model/name/gallery/2020/a",
    "https://alsscan.com/model/name/gallery/2020/a",
    "https://domai.com/model/name/gallery/2020/a",
    "https://eroticbeauty.com/model/name/gallery/2020/a",
    "https://errotica-archives.com/model/name/gallery/2020/a",
    "https://eternaldesire.com/model/name/gallery/2020/a",
    "https://goddessnudes.com/model/name/gallery/2020/a",
    "https://lovehairy.com/model/name/gallery/2020/a",
    "https://metartx.com/model/name/gallery/2020/a",
    "https://rylskyart.com/model/name/gallery/2020/a",
    "https://stunning18.com/model/name/gallery/2020/a",
    "https://thelifeerotic.com/model/name/gallery/2020/a",
    "https://vivthomas.com/model/name/gallery/2020/a",
    "https://straplez.com/model/name/gallery/2020/a",
    "https://mikseri.net/artists/test.1",
    "https://mirrorace.com/m/abc",
    "https://mirrorace.org/m/abc",
    "https://mirrored.to/ABCD1234",
    "https://mirrorcreator.com/ABCD1234",
    "https://mir.cr/ABCD1234",
    "http://mixlr.com/dj/showreel/",
    "https://mixotic.net/dj-sets/4",
    "https://modthesims.info/d/12/blue-house.html",
    "https://modthesims.com/d/12/blue-house.html",
    "https://modthesims2.info/d/12/blue-house.html",
    "https://modthesims2.com/d/12/blue-house.html",
    "https://model-kartei.de/photos/gallery/9/",
    "https://mooncloud.site/download?id=abc&site=test",
    "https://filmfans.org/external/0123456789abcdef0123456789abcdef",
    "https://serienfans.org/external/0123456789abcdef0123456789abcdef",
    "https://serienfreaks.org/external/0123456789abcdef0123456789abcdef",
    "http://metalinker.org/file.meta4",
    "https://metalarea.org/forum/index.php?showtopic=1",
    "https://multiup.io/project/0123456789abcdef0123456789abcdef",
    "https://multiup.eu/project/0123456789abcdef0123456789abcdef",
    "https://multiup.org/project/0123456789abcdef0123456789abcdef",
    "https://goflix.sbs/project/0123456789abcdef0123456789abcdef",
    "https://music.163.com/#/album?id=1",
    "https://my.mail.ru/mail/test/photo",
    "https://mypikpak.com/s/abc",
    "https://mypikpak.net/s/abc",
    "https://pickpackapp.com/s/abc",
    "https://myspass.de/channels/abc/",
    "https://myspass.de/details?videoId=2",
    "https://mycima.cc/video.php?vid=abc",
    "https://mylink.vc/AbC",
    "https://mylink.li/AbC",
    "https://mylink.how/AbC",
    "https://mylink.cx/AbC",
    "https://myl.li/AbC",
    "https://mysiterip.com/12-good-set/",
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
    if std::env::var_os("JD_PACK_09_TEST_CHILD").is_some() {
        assert!(std::env::var(LOOPBACK_VAR)?.parse::<u16>()? > 0);
        collections()?;
        mirrors()?;
        media()?;
        return Ok(());
    }
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", "dec_pack_09::tests::loopback"])
        .env("JD_PACK_09_TEST_CHILD", "1")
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
        let site = site_host(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(Some(site), u.host_str());
        domains.insert(site);
        let v = canonical(&u).ok_or(Error::InvalidUrl)?;
        assert_eq!(canonical(&v).as_ref(), Some(&v), "{raw}");
        assert_eq!(link_id(&u).as_deref(), Some(v.as_str()));
    }
    assert_eq!(domains.len(), 56);
    assert_eq!(domains.len(), ALL_DOMAINS.len());
    assert_eq!(domains, ALL_DOMAINS.iter().copied().collect());
    Ok(())
}
#[test]
fn variants() -> Result<()> {
    for (raw, expected) in [
        (
            "https://multiup.eu/?lien=0123456789abcdef0123456789abcdef_a.zip",
            "https://multiup.eu/download/0123456789abcdef0123456789abcdef/a.zip",
        ),
        (
            "https://multiup.eu/fichiers/download/0123456789abcdef0123456789abcdef_a.zip",
            "https://multiup.eu/download/0123456789abcdef0123456789abcdef/a.zip",
        ),
        (
            "http://massengeschmack.tv/index_single.php?id=foo",
            "https://massengeschmack.tv/play/foo",
        ),
        (
            "https://mikseri.net/artists/song.42",
            "https://www.mikseri.net/artists/?id=42",
        ),
        (
            "https://mir.cr/ABCD1234",
            "https://www.mirrored.to/download.php?uid=ABCD1234",
        ),
        (
            "https://music.163.com/#/playlist?id=2",
            "https://music.163.com/playlist?id=2",
        ),
        (
            "https://alt.modthesims.com/d/2/a.html",
            "https://modthesims.info/d/2/a.html",
        ),
        (
            "https://tv.mycima.cc/watch.php?vid=1",
            "https://tv.mycima.cc/downloads.php?vid=1",
        ),
        (
            "http://multiup.org/fr/download/0123456789abcdef0123456789abcdef",
            "https://multiup.io/en/download/0123456789abcdef0123456789abcdef",
        ),
        (
            "http://cdn.example.test/foo.metalink",
            "https://cdn.example.test/foo.metalink",
        ),
    ] {
        assert_eq!(link_id(&url(raw)?).as_deref(), Some(expected));
    }
    for raw in [
        "https://my.mail.rudecrypted/a/b/photo",
        "https://mypikpak.com/s/id/file?fileid=3",
        "https://mypikpak.net/s/id?fileid=3",
        "https://other.media.ccc.de/v/a",
        "https://media.ccc.de.bad.test/v/a",
        "http://myspass.de/details?videoId=1",
        "https://myspass.de/player?video=1",
        "https://media.ccc.de:8443/v/a",
        "https://user@mir.cr/ABCD1234",
        "https://127.0.0.1/a.meta4",
        "https://mycima.cc/video.php?vid=",
        "https://mirrorace.org/m/abc/1?t=b",
        "https://music.163.com/#/song?id=1",
    ] {
        let u = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
        assert!(!is_container(&u), "{raw}");
        assert!(site_host(&u).is_none() && link_id(&u).is_none());
    }
    Ok(())
}
#[test]
fn local() -> Result<()> {
    for raw in [
        "https://metart.com/model/test/movie/2024/show",
        "https://mooncloud.site/download?id=abc&site=test",
        "https://metalarea.org/forum/index.php?showtopic=1",
    ] {
        assert_eq!(check(raw), Err(Error::AccountRequired));
    }
    assert_eq!(
        check("https://mypikpak.com/s/test"),
        Err(Error::CaptchaRequired)
    );
    assert_eq!(
        check("https://myspass.de/details?show=1"),
        Err(Error::NotFound)
    );
    assert_eq!(check("https://myl.li/lower"), Err(Error::NotFound));
    for raw in [
        "https://myspass.de/details?show=2&videoId=42",
        "https://myspass.de/channels/test/1/42/",
    ] {
        assert_eq!(
            check(raw)?.items[0].url.as_str(),
            "https://www.myspass.de/player?video=42"
        );
    }
    let u = url(CASES[0])?;
    let cancel = CancelToken::default();
    assert_eq!(
        crawl(
            &u,
            &Options {
                max_pages: 0,
                ..Options::default()
            },
            &cancel
        ),
        Err(Error::Empty)
    );
    cancel.cancel();
    assert_eq!(
        crawl(&u, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}
fn fixture(path: &str, body: &str) -> (u16, &'static str) {
    let page = match path {
        "/play/a1" => r#"MEDIA = [{"src":"/a.mp4"},{"src":"/b.webm"}]"#,
        "/live/test" => r#""https://dl.massengeschmack.tv/live/test/adaptive.m3u8""#,
        "/v/test" => {
            r#"<meta content="Talk &amp; Q" property="og:title"><a class="download" href="https://cdn.test/a.mp4"><span class="size">2 MiB</span></a><a class="download" href="https://cdn.test/other"></a>"#
        }
        "/c/test" => r#"<a href="/v/test">A</a><a href="/v/test">B</a><a href="/v/abc">C</a>"#,
        "/v/fallback" => r#"<a href="https://cdn.test/a.opus">audio</a>"#,
        "/v/retry" => return (429, ""),
        "/v/other" => return (302, "https://untrusted.test/a"),
        "/v/loop" => return (302, "/v/loop"),
        "/artists/?id=1" => r#"<title>Band</title><i id="sharelinks_2"><i id="sharelinks_3">"#,
        "/player/songlist.php?newsession=1&type=1&parameter=2" => {
            "<SongUrl>/file.mp3</SongUrl><SongId>2</SongId><SongName><![CDATA[Test]]></SongName><Minutes>1</Minutes><Seconds>0</Seconds><BitRate>128</BitRate>"
        }
        "/dj/showreel/" => {
            r#"<title>Test | Mixlr</title>var broadcasts = [{"title":"Show","slug":"show-2","username":"dj","saved_at":"2022-01-01T10:00","streams":{"http":{"url":"https://cdn.test/test.mp3"}}}];"#
        }
        "/dj-sets/4" => "<h2>Set</h2><i>2023-07-18</i>",
        "/dj-set-download/4" => r#"<a href="files/file.zip">Get</a>"#,
        "/api/album/1/" => {
            r#"{"album":{"artist":{"name":"DJ"},"name":"Set","songs":[{"id":7,"name":"Track","artists":[{"name":"DJ"}],"hMusic":{"size":42,"extension":"mp3"},"mMusic":{"size":20,"extension":"mp3"}}]}}"#
        }
        "/api/artist/albums/2?id=2&offset=0&total=true&limit=1000" => r#"{"hotAlbums":[{"id":1}]}"#,
        "/api/playlist/detail?id=3" => r#"{"msg":"no resource"}"#,
        "/shows/tvshows/test/" => {
            r#"<option data-remote-args="&seasonId=9&formatId=8&category=full_episode">3</option>"#
        }
        "/frontend/php/ajax.php?query=bob&formatId=8&seasonId=9&category=full_episode&sortBy=episode_desc" => {
            r#"<tr><a href="/shows/tvshows/test/first/99/">One</a></tr>"#
        }
        "/channels/abc/" => r#"<ul id="channel_playlist"><a href="/channels/abc/1/23/">X</a></ul>"#,
        "/downloads.php?vid=abc" => {
            r#"<a href="https://ad.test/"></a><div id="pm-download"><a href="https://cdn.test/episode"></a></div>"#
        }
        "/d/12/blue-house.html" => {
            r#"<a href="/getfile.php?file=42">Home.zip</a><a href="https://bad.test/getfile.php?file=1">Fake</a>"#
        }
        "/photos/gallery/9/" => {
            r#"<title>Images</title><a href="/photos/photo/8/">a</a><a href="/photos/gallery/7/">b</a>"#
        }
        "/l.php?l=en" => return (302, "/photos/gallery/9/"),
        "/mail/test/photo" => r#""albumsAll": ["ab","cd"]"#,
        "/mail/test/photo?album_id=ab" => {
            r#"<h1 class="l-header1">Set</h1>"imagesTotal":2,"imagesOffset":1,"https://my.mail.ru/mail/test/photo/1/11.html""#
        }
        "/mail/test/photo?album_id=cd" => "l-button_password",
        s if s.starts_with("/mail/test/ajax?") && s.contains("arg_offset=1") => {
            r#""https://my.mail.ru/mail/test/photo/1/12.html""#
        }
        "/file.meta4" => {
            r#"<metalink><identity>Pack</identity><file name="file.bin"><size>45</size><url>https://a.test/f</url><url>https://b.test/f</url></file></metalink>"#
        }
        "/bad.meta4" => "<!DOCTYPE x><metalink></metalink>",
        "/12-good-set/" => "ok",
        "/wp-content/themes/chocowp/ajax.php" => match body {
            "data_id=12&scr_page=1&type=screens" => {
                r#"{"scr_str":"<img class=\"so_galery_img\" src=\"https://img.test/a\">"}"#
            }
            "data_id=12&scr_page=1&type=links" => r#"{"fo_str":"data-num=\"2\" data-num=\"2\""}"#,
            "data_id=12&type=curr_link&num_link=2" => {
                r#"{"fo_str":"class=\"so_dwn_lnks so_dwn_curr_lnk\" target=\"_blank\" href=\"https://cdn.test/file\""}"#
            }
            _ => return (400, ""),
        },
        _ => return mirror_fixture(path, body),
    };
    (200, page)
}
fn mirror_fixture(path: &str, body: &str) -> (u16, &'static str) {
    let page = match path {
        "/link/1/2" => r#"sitekey: "test""#,
        "/data-id=42" => r#"<a href="https://me2line.com/step" rel="noreferrer" id="autoclick">"#,
        "/step" => "zSimpleThemeB/images/2.png",
        "/AbC" => r#"<form id="captcha">"#,
        "/external/0123456789abcdef0123456789abcdef" | "/redirect-to-host/1" => {
            return (302, "https://cdn.test/f");
        }
        "/m/abc" => {
            r#"<title>Download file - MirrorAce</title>"https://mirrorace.org/m/abc/1?t=test""#
        }
        "/m/abc/1?t=test" => {
            r#"<a class="uk-button test" href="https://cdn.test/link?t=2&amp;k=abc">"#
        }
        "/download.php?uid=ABCD1234" => {
            r#"<title>file - Mirrored.to</title><form action="/downlink/123" method="post"><input type="hidden" name="id" value="123"></form>"#
        }
        "/downlink/123" if body == "id=123" => "<code>https://cdn.test/direct</code>",
        "/multilinks/abc" => r#"<a href="https://mir.cr/ABCD1234">a</a>"#,
        "/project/0123456789abcdef0123456789abcdef" => {
            r#"<meta name="description" content="Show files in the project Files"><a href="/1234567890abcdef1234567890abcdef">a</a>"#
        }
        "/download/0123456789abcdef0123456789abcdef" => r#"<input name="_csrf_token" value="a+b">"#,
        "/en/mirror/0123456789abcdef0123456789abcdef" if body == "_csrf_token=a%2Bb" => {
            r#"<title>Mirror list a.zip - Mirror</title>Size : 2 MiB<br><b link="/redirect-to-host/1" ></b>"#
        }
        _ => return (404, ""),
    };
    (200, page)
}
fn collections() -> Result<()> {
    let sims = check("https://modthesims2.com/d/12/blue-house.html")?;
    assert_eq!(sims.items.len(), 1);
    assert_eq!(sims.items[0].name.as_deref(), Some("Home.zip"));
    assert_eq!(sims.package.as_deref(), Some("blue house"));
    assert_eq!(
        check("https://model-kartei.de/photos/gallery/9/")?
            .items
            .len(),
        1
    );
    let metal = check("http://cdn.example.test/file.meta4")?;
    assert_eq!(metal.items.len(), 2);
    assert_eq!(metal.items[1].size, Some(45));
    assert_eq!(metal.items[0].subdir.as_deref(), Some("Pack"));
    assert_eq!(
        check("https://metalinker.org/bad.meta4"),
        Err(Error::Protocol)
    );
    let albums = check("https://my.mail.ru/mail/test/photo")?;
    let photos = check(albums.items[0].url.as_str())?;
    assert_eq!(photos.items[1].name.as_deref(), Some("12.jpg"));
    assert_eq!(
        check(albums.items[1].url.as_str()),
        Err(Error::PasswordRequired)
    );
    let rip = check("https://mysiterip.com/12-good-set/")?;
    assert_eq!(rip.package.as_deref(), Some("good set"));
    assert_eq!(rip.items.len(), 2);
    assert_eq!(rip.partial, None);
    Ok(())
}
fn media() -> Result<()> {
    let talk = check("https://media.ccc.de/v/test")?;
    assert_eq!(talk.package.as_deref(), Some("Talk & Q"));
    assert_eq!(talk.items.len(), 1);
    assert_eq!(talk.items[0].size, Some(2 << 20));
    assert_eq!(
        check("https://media.ccc.de/v/fallback")?.items[0]
            .url
            .path(),
        "/a.opus"
    );
    let channel = url("https://media.ccc.de/c/test")?;
    assert_eq!(check(channel.as_str())?.items.len(), 2);
    assert_eq!(
        crawl(
            &channel,
            &Options {
                max_items: 1,
                ..Options::default()
            },
            &CancelToken::default()
        )?
        .items
        .len(),
        1
    );
    for (slug, error) in [
        ("retry", Error::RateLimited(None)),
        ("other", Error::Restricted),
        ("loop", Error::Protocol),
        ("gone", Error::NotFound),
    ] {
        assert_eq!(check(&format!("https://media.ccc.de/v/{slug}")), Err(error));
    }
    let songs = check("https://mikseri.net/artists/test.1")?;
    assert_eq!(songs.partial, Some(Error::NotFound));
    assert_eq!(songs.items[0].name.as_deref(), Some("2.Test.mp3"));
    assert_eq!(songs.items[0].size, Some(60 * 128 * 128));
    assert_eq!(
        check("http://mixlr.com/dj/showreel/")?.items[0]
            .name
            .as_deref(),
        Some("dj - 2022-01-01 Show 2.mp3")
    );
    assert_eq!(
        check("https://mixotic.net/dj-sets/4")?.items[0]
            .name
            .as_deref(),
        Some("4 - Set (Mixotic Mix 4) (18-07-2023).zip")
    );
    let album = check("https://music.163.com/#/artist/album?id=2")?;
    let track = check(album.items[0].url.as_str())?;
    assert_eq!(track.items[0].size, Some(42));
    assert_eq!(
        track.items[0].name.as_deref(),
        Some("01.-_DJ - Set - Track.mp3")
    );
    assert_eq!(
        check("https://music.163.com/playlist?id=3"),
        Err(Error::NotFound)
    );
    assert_eq!(
        check("https://myspass.de/shows/tvshows/test/")?.items[0]
            .url
            .query(),
        Some("video=99")
    );
    for (raw, path) in [
        ("https://massengeschmack.tv/clip/a1", "/b.webm"),
        (
            "https://massengeschmack.tv/live/test",
            "/live/test/adaptive.m3u8",
        ),
        ("https://myspass.de/channels/abc/", "/player"),
        ("https://mycima.cc/video.php?vid=abc", "/episode"),
    ] {
        assert_eq!(check(raw)?.items[0].url.path(), path);
    }
    Ok(())
}
fn mirrors() -> Result<()> {
    for raw in [
        "https://myl.li/AbC",
        "https://mdh.to/link/1/2",
        "https://me2line.com/data-id=42",
    ] {
        assert_eq!(check(raw), Err(Error::CaptchaRequired));
    }
    let fans = check("https://serienfans.org/external/0123456789abcdef0123456789abcdef")?;
    assert_eq!(fans.items[0].password.as_deref(), Some("filmfans.org"));
    let ace = check("https://mirrorace.com/m/abc")?;
    assert_eq!(ace.package.as_deref(), Some("file"));
    assert_eq!(ace.items[0].url.as_str(), "https://cdn.test/link?t=2&k=abc");
    let list = check("https://mirrored.to/multilinks/abc")?;
    assert_eq!(
        check(list.items[0].url.as_str())?.items[0].url.as_str(),
        "https://cdn.test/direct"
    );
    let project = check("https://multiup.org/project/0123456789abcdef0123456789abcdef")?;
    assert_eq!(project.package.as_deref(), Some("Files"));
    let file = check("https://multiup.io/download/0123456789abcdef0123456789abcdef")?;
    assert_eq!(file.items[0].size, Some(2 << 20));
    assert_eq!(file.items[0].name.as_deref(), Some("a.zip"));
    assert_eq!(file.items[0].url.as_str(), "https://cdn.test/f");
    Ok(())
}
