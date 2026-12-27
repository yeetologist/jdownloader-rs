use super::*;
use crate::probe::Body;
use std::{
    collections::{HashSet, VecDeque},
    io,
    sync::Mutex,
};

struct Replay<'a>(Mutex<VecDeque<(&'a str, &'a str)>>);
impl Replay<'_> {
    fn reply(&self, u: &Url, body: &str) -> io::Result<Response> {
        let (expected, answer) = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))?;
        assert!(format!("{u} {body}").contains(expected), "{u} {body}");
        let mut res = http::Response::builder();
        if let Some(target) = answer.strip_prefix("preserve ") {
            res = res.status(307).header("location", target);
        }
        if let Some(location) = answer.strip_prefix("redirect ") {
            res = res.status(302).header("location", location);
        }
        res.body(Box::new(io::Cursor::new(answer.as_bytes().to_vec())) as Body)
            .map_err(io::Error::other)
    }
}
impl Api for Replay<'_> {
    fn pause(&self, _: std::time::Duration) {}
    fn get(&self, u: &Url, _: &HeaderMap, _: Option<HeaderValue>) -> io::Result<Response> {
        self.reply(u, "")
    }
    fn post(
        &self,
        u: &Url,
        _: &HeaderMap,
        body: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !body.is_empty() {
            assert_ne!(u.host_str(), Some("b.file2.me"));
        }
        self.reply(u, &body)
    }
}
fn replay(raw: &str, steps: &[(&str, &str)], options: &Options) -> Result<Output> {
    let api = Replay(Mutex::new(steps.iter().copied().collect()));
    let out = run(
        &Url::parse(raw).map_err(|_| Error::InvalidUrl)?,
        options,
        &CancelToken::default(),
        &api,
    );
    assert!(api.0.lock().map_err(|_| Error::Io)?.is_empty());
    out
}
fn check(raw: &str, steps: &[(&str, &str)]) -> Result<Output> {
    replay(raw, steps, &Options::default())
}

fn url(s: &str) -> Result<Url> {
    Url::parse(s).map_err(|_| Error::InvalidUrl)
}

#[test]
fn java_routes() -> Result<()> {
    let samples = [
        "https://a.file2.me/d/ab",
        "https://update.filehippo.com/de/update/check/abc-1/detailed",
        "https://file.karelia.ru/ab/",
        "https://file.sampo.ru/ab/",
        "https://filesmonster.com/player/v3/video/abc",
        "https://filmpalast.to/stream/film",
        "https://5mod-file.ru/download/file/1.php",
        "https://fkbae.to/123/",
        "flashget://YWJj&",
        "https://a.fotograf.de/code",
        "https://www.4players.de/x/download/3/index.htm",
        "https://free-loops.com/23-pop.html",
        "https://freemoviesfull.cc/watch-tv/show-3.8",
        "https://firsturl.de/abc1234",
        "https://fsiblogx.com/a/b/",
        "https://fsiblog.club/a/b",
        "https://fsiblog2.com/a/b",
        "https://fsiblog3.club/a/b",
        "https://www.funimation.com/shows/test/start",
        "https://www.furaffinity.net/gallery/abc/folder/1/test",
        "https://fuskator.com/thumbs/abc/xyz.html",
        "https://gamebanana.com/mods/download/1#x",
        "https://gamestar.de/videos/test",
        "https://gaskrank.tv/tv/cars/",
        "https://gayfilesmonster.com/abc/video/def.html",
        "https://a.gdflix.co/file/abc",
        "https://gdflix.cc/file/abc",
        "https://uploadonall.com/download/ABC12345",
        "https://noriskdomain.com/0123456789abcdef0123456789abcdef/analyze?u=YWJj",
        "https://hbrowse.com/redirect/YWJj",
        "https://bookgn.com/engine/go.php?url=YWJj",
        "http://vip-files.net/download.php?e=YWJj",
        "https://psdkeys.com/engine/go.php?url=YWJj",
        "https://hovatek.com/redirectcode.php?link=YWJj",
        "https://ctvout.buzz/#YWJj",
    ];
    assert_eq!(ALL_DOMAINS.len(), samples.len());
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 35);
    for (raw, domain) in samples.iter().zip(ALL_DOMAINS) {
        let u = url(raw)?;
        assert_eq!(site_host(&u), Some(*domain), "{raw}");
        assert!(link_id(&u).is_some());
    }
    for raw in [
        "https://gamebanana.com.evil.test/mods/2",
        "https://name@gamebanana.com/mods/1",
        "https://firsturl.de/kontakt",
        "https://fsiblogx.com/category/name",
        "https://gamebanana.com:444/mods/3",
        "https://www.gamebanana.com/mods/1",
    ] {
        assert!(!is_container(&url(raw)?));
    }
    Ok(())
}

#[test]
fn generic_inputs() -> Result<()> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let a = url("https://cdn.example/a")?;
    for payload in [
        "aHR0cHM6Ly9jZG4uZXhhbXBsZS9h",
        "aHR0cHMlM0ElMkYlMkZjZG4uZXhhbXBsZSUyRmE=",
    ] {
        assert_eq!(decode_base64(payload), std::slice::from_ref(&a));
        let nested = STANDARD.encode(payload);
        assert_eq!(
            check(&format!("https://ctvout.buzz/#{nested}"), &[])?.items[0].url,
            a
        );
    }
    assert_eq!(
        decode_base64("aHR0cHM6Ly9jZG4uZXhhbXBsZS9hCmh0dHBzOi8vY2RuLmV4YW1wbGUvYg=="),
        [a.clone(), url("https://cdn.example/b")?]
    );
    let flash = STANDARD.encode(format!("[FLASHGET]{a}[FLASHGET]"));
    assert_eq!(check(&format!("flashget://{flash}&"), &[])?.items[0].url, a);
    assert!(is_ftp(&url("ftp://files.example/path/#max_depth=2")?));
    assert!(is_auto_container(&url("https://files.example/test.dlc")?));
    assert_eq!(decode_base64("###"), Vec::<Url>::new());
    Ok(())
}

#[test]
fn versions_and_external_links() -> Result<()> {
    let out = check(
        "https://gamebanana.com/mods/download/12#x",
        &[(
            "/apiv12/Mod/12/ProfilePage",
            r#"{"_sName":"Demo","_aFiles":[{"_sVersion":"1.1","_sDownloadUrl":"https://cdn.example/a","_sFile":"a.zip","_nFilesize":81}],"_aAlternateFileSources":[{"url":"https://mirror.example/a"}]}"#,
        )],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].subdir.as_deref(), Some("Demo_v1.1"));
    assert_eq!(out.items[0].size, Some(81));
    assert_eq!(out.items[1].package, None);
    let link = check(
        "https://gamebanana.com/linkfilter?url=https%3A%2F%2Fcdn.example%2Fa",
        &[],
    )?;
    assert_eq!(link.items[0].url, out.items[0].url);
    Ok(())
}

#[test]
fn galleries_and_limits() -> Result<()> {
    let profile = check("https://furaffinity.net/user/artist", &[])?;
    assert_eq!(profile.items.len(), 2);
    let steps = [
        (
            "/gallery/artist/1",
            r#"<script id="js-submissionData" type="application/json">{"28":{"title":"A &amp; B"}}</script>/gallery/artist/2"#,
        ),
        (
            "/gallery/artist/2",
            r#"<script id="js-submissionData">{"28":{},"29":{}}</script>"#,
        ),
    ];
    let u = profile.items[0].url.as_str();
    let out = check(u, &steps)?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("A & B.jpg"));
    assert_eq!(out.items[1].name.as_deref(), Some("29.jpg"));
    for opts in [
        Options {
            max_pages: 1,
            ..Options::default()
        },
        Options {
            max_items: 1,
            ..Options::default()
        },
    ] {
        assert_eq!(replay(u, &steps[..1], &opts)?.items.len(), 1);
    }
    let album = check(
        "https://fuskator.com/expanded/key/index.html",
        &[
            ("/expanded", "<title>Gallery</title>"),
            ("/ajax/auth.aspx", "a+b"),
            (
                "X-Auth=a%2Bb&hash=key",
                r#"{"images":[{"imageUrl":"/img.jpg"}]}"#,
            ),
        ],
    )?;
    assert_eq!(album.items[0].url.path(), "/img.jpg");
    Ok(())
}

#[test]
fn mirror_resolution() -> Result<()> {
    let multi = "https://uploadonall.com/files/ABCD1234";
    let out = check(
        multi,
        &[
            (
                "/status.php?uid=ABCD1234",
                r#"[{"status":"ok","link":"<a href='/rd/ABCD1234/a'>"},{"status":"checking","link":"<a href='/rd/ABCD1234/b'>"},{"status":"bad","link":"<a href='/rd/ABCD1234/c'>"}]"#,
            ),
            ("/rd/ABCD1234/a", "redirect https://cdn.example/a"),
            (
                "/rd/ABCD1234/b",
                r#"<frame name="main" src="https://cdn.example/b">"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(
        check(
            multi,
            &[
                ("status.php", "/mirror/ABCD1234/a"),
                ("/mirror/", "<form id='captcha'>")
            ]
        ),
        Err(Error::CaptchaRequired)
    );
    let gd = check(
        "https://gdflix.co/file/abc",
        &[
            ("/file/abc", r#""key", "aa123""#),
            (
                "?token=aa123",
                r#"<a id="gdlink" href="https://drive.google.com/x"><a id="gdlink" href="https://cdn.example/y">"#,
            ),
        ],
    )?;
    assert_eq!(gd.items.len(), 2);
    let first = check(
        "https://firsturl.de/abc1234",
        &[
            ("abc1234", "The document has moved <a href='/next'>"),
            ("/next", "location.href='https://cdn.example/end';"),
        ],
    )?;
    assert_eq!(first.items[0].url.path(), "/end");
    Ok(())
}

#[test]
fn video_pages() -> Result<()> {
    let game = check(
        "https://gamestar.de/videos/test",
        &[
            (
                "/videos/test",
                r#"<meta property="og:title" content="Test"> '/videos/media/1' '/videos/media/1' '/videos/media/2' "dmId":"xyz""#,
            ),
            ("/media/1", "redirect https://cdn.example/first"),
            (
                "/media/2",
                r#"<media:content url="https://cdn.example/second" type="video/mp4">"#,
            ),
        ],
    )?;
    assert_eq!(game.items.len(), 3);
    assert_eq!(game.items[2].url.path(), "/video/xyz");
    let movie = check(
        "https://filmpalast.to/stream/film",
        &[(
            "/stream",
            r#"<title>Film Film A kostenlos online in HD anschauen</title><a data-player-url="https://cdn.example/one"><a class="button rb iconPlay" target="_blank" href="https://cdn.example/two">"#,
        )],
    )?;
    assert_eq!(movie.package.as_deref(), Some("Film A"));
    assert_eq!(movie.items.len(), 2);
    let frame = check(
        "https://fkbae.to/12/",
        &[
            (
                "/12/",
                r#"<div class="fl-heading-text">Title</div> /snstr.php?fileid=abc"#,
            ),
            ("/snstr.php", r#"file: "https://cdn.example/master.m3u8""#),
        ],
    )?;
    assert_eq!(frame.items[0].referer.as_ref().map(Url::path), Some("/12/"));
    let fs = check(
        "http://fsiblog.club/news/new-post",
        &[("https://fsiblog.club", r#""https://cdn.example/movie.mp4""#)],
    )?;
    assert_eq!(fs.items[0].name.as_deref(), Some("new post.mp4"));
    let clips = check(
        "https://gaskrank.tv/tv/bikes/",
        &[("/bikes/", r#"<a class="gkVidPu1" href="/clip.htm">"#)],
    )?;
    assert_eq!(clips.items[0].url.path(), "/clip.htm");
    Ok(())
}

#[test]
fn series() -> Result<()> {
    let ep = check(
        "https://freemoviesfull.cc/watch-tv/abc-1.2",
        &[
            ("/watch-tv", "<div data-episode='34'>"),
            ("/servers/34", "data-id='5' data-id='5' data-id='6'"),
            ("/sources/5", r#"{"type":"error"}"#),
            (
                "/sources/6",
                r#"{"link":"https://cdn.example/test","title":"Episode"}"#,
            ),
        ],
    )?;
    assert_eq!(ep.package.as_deref(), Some("Episode"));
    assert_eq!(
        ep.items[0].referer.as_ref().map(Url::path),
        Some("/watch-tv/abc-1.2")
    );
    let data = r#"{"seasons":[{"seasonId":2,"episodes":[{"episodeId":3,"slug":"start","languages":{"en":{"alpha":{"A":{"experienceId":4,"sources":[{"textTracks":[{"src":"https://cdn.example/test.srt"}]}]}}}}}]}]}"#;
    let show = check(
        "https://www.funimation.com/shows/test/start",
        &[
            (
                "/shows/",
                r#"id: '1', episodeNum: 3, seasonNum: 2, alpha: "A","#,
            ),
            ("/api/experience/1", data),
            (
                "/api/showexperience/4/?pinst_id=",
                r#"{"items":[{"src":"https://cdn.example/a.mp4"}]}"#,
            ),
            ("/api/experience/4", data),
        ],
    )?;
    assert_eq!(
        show.items[0].name.as_deref(),
        Some("test-3-start-en-mobile.mp4")
    );
    assert_eq!(show.items[1].name.as_deref(), Some("test-3-start-en.srt"));
    Ok(())
}

#[test]
fn file_pages() -> Result<()> {
    let hippo = check(
        "https://update.filehippo.com/de/update/check/ab/detailed",
        &[(
            "update.filehippo.com/update/check/",
            r#"<h3>A &amp; B</h3><a href="https://filehippo.com/download-test" class="update-download-link">"#,
        )],
    )?;
    assert_eq!(hippo.package.as_deref(), Some("filehippo.com - A & B"));
    let files = check(
        "https://file.sampo.ru/abc/",
        &[(
            "file.karelia.ru/abc/",
            r##"<a href="#" data-href="https://cdn.example/a" data-filesize="2 Мбайта" title="one">select_to_zip selected"##,
        )],
    )?;
    assert_eq!(files.items[0].size, Some(2 * 1024 * 1024));
    let mods = check(
        "https://5mod-file.ru/download/file/1.php",
        &[("1.php", "href='https://cdn.example/mod' class='download'")],
    )?;
    assert_eq!(mods.items[0].url.path(), "/mod");
    let players = check(
        "https://www.4players.de/x/download/3/index.htm",
        &[
            ("/cs.php/download_start/-/download/3/0/", ""),
            (
                "/download_start/-/download/3/1/",
                "redirect https://cdn.example/file",
            ),
        ],
    )?;
    assert_eq!(
        players.items[0].url.path(),
        "/cs.php/download_start/-/download/3/1/index.html"
    );
    assert_eq!(
        check(
            "https://free-loops.com/23-pop.html",
            &[("force-audio.php?id=23", "Go back and try another file")]
        ),
        Err(Error::NotFound)
    );
    Ok(())
}

#[test]
fn password_forms() -> Result<()> {
    let opts = Options {
        password: Some("a+b".into()),
        ..Options::default()
    };
    let form = r#"<form method="post" action="/go"><input name="check_pass" value="1"><input name="dcode123" type="password"></form>"#;
    let u = "https://file2.me/d/abc";
    assert_eq!(check(u, &[("/d/abc", form)]), Err(Error::PasswordRequired));
    let data = r#"<h5 class="title">Files</h5><tbody><tr><td class="visible-md-a">1</td><td class="visible-md-a">name.zip</td><td class="visible-md-a">3 KB</td><a href="/Act/fileDown/0123456789abcdef0123456789abcdef"></tr></table>"#;
    let files = replay(u, &[("/d/abc", form), ("dcode123=a%2Bb", data)], &opts)?;
    assert_eq!(files.items[0].size, Some(3072));
    assert_eq!(files.items[0].password, opts.password);
    let photo = replay(
        "https://a.fotograf.de/album",
        &[
            ("/album", ""),
            (
                "/login",
                r#"<form id="GuestAccessGuestLoginForm" method="post"></form>"#,
            ),
            ("GuestAccess%5D%5Bcode%5D%5B%5D=a%2Bb", "/funnel/overview/3"),
            (
                "/overview/3",
                r#"<div class="ws-title">Album</div>/shop/photo/abc"#,
            ),
            (
                "/shop/photo/abc",
                r#"Photo.setData([{"photoUrlL":"https://cdn.example/a_l.jpg","photoName":"A"}]);"#,
            ),
        ],
        &opts,
    )?;
    assert_eq!(photo.items[0].url.path(), "/a_xl.jpg");
    Ok(())
}

#[test]
fn monster_parts() -> Result<()> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let payload = STANDARD.encode("https://filesmonster.com/download.php?id=edcba123");
    let decoded = check(
        &format!("https://gayfilesmonster.com/video/go.php?file={payload}"),
        &[],
    )?;
    assert_eq!(decoded.items[0].url.query(), Some("id=abcde123"));
    let parts = check(
        decoded.items[0].url.as_str(),
        &[
            (
                "download.php?id=abcde123",
                r#"<span class="filename">demo</span>"/dl/abcde123/free/1""#,
            ),
            ("/free/1", "'/dl/rft/code'"),
            (
                "/dl/rft/code",
                r#"[{"name":"demo.part1","size":12,"dlcode":"abc"}]"#,
            ),
        ],
    )?;
    assert_eq!(parts.items.len(), 2);
    assert_eq!(parts.items[0].size, Some(12));
    assert_eq!(parts.items[0].url.path(), "/dl/abcde123/free/2/abc");
    Ok(())
}

#[test]
fn interrupted_and_restricted() -> Result<()> {
    let token = CancelToken::default();
    token.cancel();
    let u = url("https://gdflix.co/file/abc")?;
    assert_eq!(
        run(&u, &Options::default(), &token, &Replay(Mutex::default())),
        Err(Error::Cancelled)
    );
    assert_eq!(
        check(
            u.as_str(),
            &[("/file/abc", "redirect https://evil.example/x")]
        ),
        Err(Error::Protocol)
    );
    assert_eq!(
        check(u.as_str(), &[("/file/abc", "login_required")]),
        Err(Error::AccountRequired)
    );
    Ok(())
}

#[test]
fn password_redirects() {
    let opts = Options {
        password: Some("sample".to_owned()),
        ..Options::default()
    };
    let form = r#"<form method="post"><input name="check_pass" value="1"><input name="dcode1" type="password"></form>"#;
    assert_eq!(
        replay(
            "https://a.file2.me/d/abc",
            &[
                ("/d/abc", form),
                ("dcode1=sample", "preserve https://b.file2.me/d/abc")
            ],
            &opts
        ),
        Err(Error::Network)
    );
}
