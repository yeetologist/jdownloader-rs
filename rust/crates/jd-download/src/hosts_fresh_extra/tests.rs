use super::*;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::Mutex,
};

struct Mock(Mutex<VecDeque<Response>>);

fn reply(status: u16, mime: &str, b: &str) -> Response {
    let body: crate::probe::Body = Box::new(io::Cursor::new(b.as_bytes().to_vec()));
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, b.len())
        .body(body)
        .unwrap()
}
fn html(b: &str) -> Response {
    reply(200, "text/html", b)
}
fn media() -> Response {
    reply(200, "application/octet-stream", "sample data")
}
fn redirect(raw: &str) -> Response {
    let mut response = reply(302, "text/plain", "");
    response
        .headers_mut()
        .insert(header::LOCATION, HeaderValue::from_str(raw).unwrap());
    response
}
fn mock(replies: Vec<Response>) -> Mock {
    Mock(Mutex::new(replies.into()))
}
fn url(s: &str) -> Url {
    Url::parse(&format!("https://{s}")).unwrap()
}

impl Api for Mock {
    fn get(&self, u: &Url, h: &HeaderMap, cookie: Option<HeaderValue>) -> io::Result<Response> {
        assert_eq!(u.scheme(), "https");
        match u.path() {
            "/viralplayer/42" => assert_eq!(cookie.unwrap(), "pbsol.station=WMPN"),
            "/api/videos/42" => assert_eq!(h[header::AUTHORIZATION].as_bytes().len(), 263),
            "/devdb/project/dl/" if u.query().unwrap().contains("task") => {
                assert_eq!(u.query(), Some("id=42&task=get"));
            }
            "/sample.mp4" if u.host_str() == Some("cdn.myspass.de") => {
                assert_eq!(h[header::RANGE], "bytes=0-");
            }
            _ => {}
        }
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))
    }
    fn post(
        &self,
        u: &Url,
        h: &HeaderMap,
        b: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        match u.path() {
            "/download/Ab" => {
                assert_eq!(h["x-csrf-token"], "synthetic");
                assert_eq!(b, "{}");
            }
            "/i/abc" => assert_eq!(b, "key=safe&imgContinue=yes"),
            "/playurl" => {
                assert_eq!(b, "v=123&s=highporn");
                assert!(u.query().unwrap().starts_with("random="));
            }
            "/playapi" => assert_eq!(b, "data=K"),
            _ => return Err(io::Error::other("unexpected post")),
        }
        self.get(u, h, cookie)
    }
}

const LINKS: &[&str] = &[
    "video.pbs.org/video/42",
    "myspass.de/player?video=42",
    "highporn.net/video/42",
    "tanix.net/video/42/slug",
    "japanhub.net/video/42",
    "thatav.net/video/42",
    "javhub.net/play/abc-1",
    "chauthanh.info/animeDownload/new/42/a/b",
    "zbigz.com/file/a2/42",
    "books.fakku.net/images/manga/a/p.jpg",
    "iframe.mediadelivery.net/embed/1/a-b",
    "discuss.eroscripts.com/uploads/short-url/ab",
    "heavy-r.com/video/42",
    "forum.xda-developers.com/devdb/project/dl/?id=42",
    "up.4share.vn/f/123456789abcdef0",
    "hearthis.at/dj/mix/",
    "x1.imx.to/u/t/1/2/3/abc.jpg",
    "downloads.khinsider.com/game/album/a/song.mp3",
    "filedon.co/embed/Ab",
    "youpic.com/image/42/sunset",
];

#[test]
fn domains_are_distinct_and_inputs_are_scoped() {
    let sites: HashSet<_> = ALL_DOMAINS.iter().copied().collect();
    assert_eq!(sites.len(), ALL_DOMAINS.len());
    assert_eq!(sites.len(), LINKS.len());
    for (s, site) in LINKS.iter().zip(ALL_DOMAINS) {
        let input = url(s);
        assert_eq!(site_host(&input), Some(*site), "{s}");
        let clean = canonical(&input).unwrap();
        assert_eq!(canonical(&clean).as_ref(), Some(&clean));
        assert_eq!(link_id(&input), link_id(&clean));
        assert!(
            !crate::providers::NATIVE
                .iter()
                .any(|p| p.domains.contains(site))
        );
        assert!(!crate::providers::MEDIA_SITES.contains(site));
        let (h, p) = s.split_once('/').unwrap();
        for forged in [
            format!("{h}.invalid/{p}"),
            format!("user@{s}"),
            format!("{h}:8443/{p}"),
        ] {
            assert!(!is_file(&url(&forged)));
        }
        assert_eq!(
            check_media(site, &url(&format!("{site}.invalid/file"))),
            Err(Error::Invalid)
        );
        assert_eq!(
            check_media(site, &Url::parse(&format!("http://{site}/file")).unwrap()),
            Err(Error::Invalid)
        );
    }
}

#[test]
fn aliases_and_exclusions() {
    for (raw, id) in [
        ("player.pbs.org/viralplayer/42", "pbs.org://42"),
        ("www.myspass.de/player/season/abc/42", "myspass.de://42"),
        (
            "api.zbigz.com/v1/storage/get/deadbeef",
            "zbigz.com://deadbeef",
        ),
        ("imx.to/img-abc", "imx.to://abc"),
        ("i1.imx.to/i/1/2/3/abc.png", "imx.to://abc"),
        (
            "youpic.com/author/123456789012345/123456789012346",
            "youpic.com://123456789012346",
        ),
        ("hearthis.at/artist/track", "hearthis.at://artist - track"),
        ("www.filedon.co/embed/Ab", "filedon.co://Ab"),
    ] {
        assert_eq!(link_id(&url(raw)).as_deref(), Some(id));
    }
    for raw in [
        "hearthis.at/dj/live",
        "hearthis.at/categories/pop",
        "hearthis.at/dj/0/",
        "imx.to/gallery/a",
        "4share.vn/f/abc",
        "mediadelivery.net/embed/1/a",
        "fakku.net/images/manga/a/p.jpg",
        "downloads.khinsider.com/game/album/a",
        "myspass.de/player?video=no",
        "www.forum.xda-developers.com/devdb/project/dl/?id=2",
    ] {
        assert!(!is_file(&url(raw)), "{raw}");
    }
}

fn exercise(
    raw: &str,
    name: &str,
    check_steps: Vec<Response>,
    mut steps: Vec<Response>,
    target: &str,
    resume: bool,
) {
    let input = url(raw);
    let cancel = CancelToken::default();
    let check_api = mock(check_steps);
    let info = check_with(&check_api, &input, &cancel).unwrap();
    assert_eq!(info.name, name);
    match target {
        "forum.xda-developers.com/devdb/project/dl/?id=42&task=get"
        | "vgm.khinsider.com/a/01%20Song.mp3" => assert_eq!(info.size, Some(2_000_000)),
        "hearthis.at/dl" => assert_eq!(info.size, Some(2_200_000)),
        "cdn.filedon.co/get" | "cdn.heavy-r.com/sample.mp4" | "cdn.youpic.com/huge/photo" => {
            assert_eq!(info.size, Some(11));
        }
        _ => {}
    }
    assert!(check_api.0.lock().unwrap().is_empty());
    steps.push(media());
    steps.push(html("<html>error</html>"));
    steps.push(redirect("https://invalid.example/file"));
    steps.push(reply(
        200,
        "application/octet-stream",
        "<!DOCTYPE html><html>error</html>",
    ));
    let api = mock(steps);
    let file = File::resolve_with(&api, &input, &cancel).unwrap();
    assert_eq!(file.name(), name);
    assert_eq!(file.media, url(target));
    assert_eq!(file.resumable(), resume);
    assert_eq!(file.max_chunks(0), 1);
    assert_eq!(Some(file.id()), link_id(&input).as_deref());
    let mut bytes = Vec::new();
    file.fetch(&api, &HeaderMap::new())
        .unwrap()
        .into_body()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, b"sample data");
    for _ in 0..3 {
        assert_eq!(
            file.download(&api, &HeaderMap::new()).err(),
            Some(Error::Invalid)
        );
    }
    assert!(api.0.lock().unwrap().is_empty());
    cancel.cancel();
    assert_eq!(
        file.download(&api, &HeaderMap::new()).err(),
        Some(Error::Cancelled)
    );
}

#[test]
fn page_extractors_and_fetch() {
    let cases = [
        (
            LINKS[7],
            "<title>Downloading file Show.zip - Download Anime</title><p><a href='/get'>",
            "Show.zip",
            "chauthanh.info/get",
            false,
            true,
        ),
        (
            "chauthanh.info/animeOST/download/music/song.mp3",
            "File name: <b>Song.mp3</b><a href='/animeOST/download/final'>[Download to your computer]</a>",
            "Song.mp3",
            "chauthanh.info/animeOST/download/final",
            false,
            true,
        ),
        (
            "chauthanh.info/anime/download/movie.html",
            "<h3>Download file Movie.zip</h3><div class='p100 center middle'><a href='../go'>",
            "Movie.zip",
            "chauthanh.info/anime/download/go",
            false,
            true,
        ),
        (
            LINKS[12],
            "<title>Clip</title>file: 'https://cdn.heavy-r.com/sample.mp4'",
            "Clip.mp4",
            "cdn.heavy-r.com/sample.mp4",
            true,
            true,
        ),
        (
            LINKS[13],
            "Filename:</label><div>Update.zip</div>Size:</label><div>2MB</div>",
            "Update.zip",
            "forum.xda-developers.com/devdb/project/dl/?id=42&task=get",
            false,
            true,
        ),
        (
            LINKS[15],
            "<title>Mix | DJ</title><a data-player-action='download' data-lock='yes' href='https://hearthis.at/no'></a><meta property='og:audio' content='https://cdn.hearthis.at/a.mp3'>",
            "Mix.mp3",
            "cdn.hearthis.at/a.mp3",
            true,
            true,
        ),
        (
            LINKS[15],
            "<a data-player-action='download' aria-label='Download (2.2 MB)' href='https://hearthis.at/dl'></a>",
            "dj - mix.mp3",
            "hearthis.at/dl",
            false,
            false,
        ),
        (
            LINKS[17],
            "<a href='https://vgm.khinsider.com/a/01%20Song.mp3'><span class='songDownloadLink'> (2.00 MB)",
            "01 Song.mp3",
            "vgm.khinsider.com/a/01%20Song.mp3",
            false,
            true,
        ),
        (
            LINKS[19],
            "<title>Sun by A on YouPic</title><img src='https://cdn.youpic.com/large/photo'>",
            "Sun.jpg",
            "cdn.youpic.com/huge/photo",
            true,
            true,
        ),
        (
            LINKS[3],
            "<meta property='og:title' content='Sample'><div data-src='https://cdn.tanix.net/a.mp4'>",
            "Sample_1.mp4",
            "cdn.tanix.net/a.mp4",
            false,
            true,
        ),
    ];
    for (raw, b, name, target, probe, resume) in cases {
        let mut check = vec![html(b)];
        if probe {
            check.push(media());
        }
        exercise(raw, name, check, vec![html(b)], target, resume);
    }
}

#[test]
fn player_and_cms() {
    let bridge = r#"<script>window.videoBridge = {"title":"Clip","availability":"available","url":"https://urs.pbs.org/redirect/id"};</script>"#;
    exercise(
        LINKS[0],
        "42_Clip.mp4",
        vec![html(bridge)],
        vec![html(bridge), redirect("https://cdn.pbs.org/a.mp4")],
        "cdn.pbs.org/a.mp4",
        true,
    );
    let scripts = "<script src='/app42.js'></script>";
    let js = format!(
        "Bearer {} uri: \x60https://cdn.myspass.de$",
        "a".repeat(256)
    );
    let data = r#"{"data":{"attributes":{"title":"Test (Folge 4)","unique_name":"Staffel 1 Folge 4","format":{"data":{"attributes":{"name":"TV"}}},"video_url":"/sample.mp4"}}}"#;
    let cms = || vec![html(scripts), html(&js), html(data)];
    exercise(
        LINKS[1],
        "TV - S01E04 - Test.mp4",
        cms(),
        cms(),
        "cdn.myspass.de/sample.mp4",
        false,
    );
    let b = "<div data-src='123'></div>";
    exercise(
        LINKS[2],
        "42_1.mp4",
        vec![html(b)],
        vec![
            html(b),
            html("Z8jYqXXmU2orKrznvVsUpsj2Y3ESfKyd7S8ZZeeeSXwW3"),
        ],
        "cdn.openhub.tv/sample.mp4",
        true,
    );
    let jav = "<title>Watch Free Jav Demo from Javhub</title><button class='playbtn' data-src='f'>Part</button>";
    exercise(
        LINKS[6],
        "Demo_Part.mp4",
        vec![html(jav)],
        vec![
            html(jav),
            html(r#"{"playurl":"GfSF299U1AW3r3cVY741X4SAFBmyMrbLeyfGGNNNy9Z8B"}"#),
        ],
        "cdn.openhub.tv/sample.mp4",
        true,
    );
}

#[test]
fn forms_and_flash() {
    let form = "<form method='post'><input name='key' value='safe'><input name='imgContinue' value='yes'></form>";
    let image = "<title>IMX.to / Pic</title><img src='https://i1.imx.to/u/i/1/2/3/abc.jpg'>";
    exercise(
        "imx.to/img-abc",
        "Pic.jpg",
        vec![html(form), html(image)],
        vec![html(form), html(image)],
        "i1.imx.to/u/i/1/2/3/abc.jpg",
        false,
    );
    let view = r#"<meta name="csrf-token" content="synthetic"><div data-page='{"component":"public/view","props":{"sharing":{"files":{"name":"Book.pdf","size":11}}}}'>"#;
    let flash =
        r#"<div data-page='{"props":{"flash":{"download_url":"https://cdn.filedon.co/get"}}}'>"#;
    exercise(
        LINKS[18],
        "Book.pdf",
        vec![html(view)],
        vec![html(view), redirect("/view/Ab"), html(flash)],
        "cdn.filedon.co/get",
        true,
    );
}

fn fails(raw: &str, steps: Vec<Response>, expected: Error) {
    assert_eq!(
        File::resolve_with(&mock(steps), &url(raw), &CancelToken::default()).err(),
        Some(expected),
        "{raw}"
    );
}

#[test]
fn protected_and_stream_only() {
    let cancel = CancelToken::default();
    for raw in [LINKS[8], LINKS[11]] {
        assert_eq!(
            check_with(&mock(vec![]), &url(raw), &cancel),
            Err(Error::Private)
        );
        fails(raw, vec![], Error::Private);
    }
    let info = check_with(&mock(vec![media()]), &url(LINKS[9]), &cancel).unwrap();
    assert_eq!(info.size, Some(11));
    fails(LINKS[9], vec![], Error::Private);
    let four = "<title>Tải test.rar | 4share.vn</title>Dung lượng: <b>2 MB</b><form><input name='free_download'></form>";
    let info = check_with(&mock(vec![html(four)]), &url(LINKS[14]), &cancel).unwrap();
    assert_eq!(info.name, "test.rar");
    assert_eq!(info.size, Some(2_000_000));
    fails(LINKS[14], vec![html(four)], Error::Captcha);
    fails(
        LINKS[14],
        vec![html("Đăng nhập để tải file này")],
        Error::Private,
    );
    for playlist in ["playlist.m3u8", "playlist.drm"] {
        assert!(
            check_with(&mock(vec![html(playlist)]), &url(LINKS[10]), &cancel)
                .unwrap()
                .available
        );
        fails(LINKS[10], vec![html(playlist)], Error::Unsupported);
    }
}

#[test]
fn missing_rate_limited_and_malformed() {
    for (i, raw) in LINKS.iter().enumerate() {
        if !matches!(i, 8 | 9 | 11) {
            let input = if i == 16 { "imx.to/i/abc" } else { raw };
            fails(input, vec![reply(404, "text/html", "")], Error::Missing);
            fails(
                input,
                vec![reply(429, "text/html", "")],
                Error::Unavailable(300),
            );
        }
    }
    fails(
        LINKS[13],
        vec![reply(403, "text/html", "")],
        Error::Unavailable(600),
    );
    fails(LINKS[12], vec![html("Video not found!")], Error::Missing);
    fails(
        LINKS[17],
        vec![html("To be able to use the mass download feature")],
        Error::Private,
    );
    fails(
        LINKS[18],
        vec![html(
            r#"<div data-page='{"component":"public/view-password"}'>"#,
        )],
        Error::Private,
    );
    fails(
        LINKS[19],
        vec![html("<img src='https://cdn.youpic.com.invalid/large/a'>")],
        Error::Invalid,
    );
    fails(
        LINKS[12],
        vec![html("<title>A</title> file: 'http://heavy-r.com/a.mp4'")],
        Error::Invalid,
    );
    fails(
        LINKS[12],
        vec![html("<title>A</title> file: 'https://heavy-r.com/a.m3u8'")],
        Error::Unsupported,
    );
}

#[test]
fn photo_key_and_thumbnail_fallback() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let mut blob = vec![42];
    for value in [1, 2] {
        blob.push(32);
        blob.extend([value; 24]);
        blob.extend([0, 0, 0, 0, 3, 4, 5, 0]);
    }
    blob.extend([0, 0]);
    let page = format!(
        r#"<title>Sky — YouPic</title>"app"), "{}" <img src="https://cdn.youpic.com/large/preview">"#,
        STANDARD.encode(blob)
    );
    exercise(
        LINKS[19],
        "Sky.jpg",
        vec![html(&page), media()],
        vec![html(&page)],
        &format!("youpic.com/i/{}0000000003040500001271", "02".repeat(24)),
        true,
    );
    exercise(
        LINKS[16],
        "abc.jpg",
        vec![reply(404, "text/html", ""), media()],
        vec![reply(404, "text/html", "")],
        "i1.imx.to/u/i/1/2/3/abc.jpg",
        false,
    );
}

#[test]
fn pbs_embeds_and_restrictions() {
    let input = url("www.pbs.org/show/story");
    let api = mock(vec![
        html(r#"mediaid: '42' \"videoTitle\":\"Episode\""#),
        html(r#""https://urs.pbs.org/redirect/id""#),
        redirect("https://cdn.pbs.org/clip.mp4"),
    ]);
    let file = File::resolve_with(&api, &input, &CancelToken::default()).unwrap();
    assert_eq!(file.id(), "pbs.org://42");
    assert_eq!(file.name(), "42_Episode.mp4");
    fails(
        LINKS[0],
        vec![html("This video is unavailable in your area")],
        Error::Unavailable(10800),
    );
    fails(
        LINKS[0],
        vec![
            html(r#""https://urs.pbs.org/redirect/id""#),
            redirect("https://cdn.pbs.org/playlist.m3u8"),
        ],
        Error::Unsupported,
    );
    fails(
        LINKS[0],
        vec![html(r#"{"availability":"expired"}"#)],
        Error::Missing,
    );
}

#[test]
fn rejects_redirects_and_honors_retry_after() {
    let mut delay = reply(429, "text/html", "");
    delay
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("91"));
    fails(LINKS[18], vec![delay], Error::Unavailable(91));
    fails(
        LINKS[18],
        vec![redirect("https://filedon.co.invalid/view/Ab")],
        Error::Invalid,
    );
    fails(
        LINKS[16],
        vec![html(
            "<form action='https://imx.to.invalid/x'><button name='imgContinue'></button></form>",
        )],
        Error::Invalid,
    );
    fails(
        LINKS[1],
        vec![html(
            "<script src='https://myspass.de.invalid/f.js'></script>",
        )],
        Error::Invalid,
    );
    fails(
        LINKS[7],
        vec![html("<div class='cf-turnstile'>")],
        Error::Captcha,
    );
    assert_eq!(
        verify("forum.xda-developers.com", html("Download limit")).err(),
        Some(Error::Unavailable(600))
    );
    assert_eq!(
        verify("khinsider.com", html("mass download feature")).err(),
        Some(Error::Private)
    );
}
