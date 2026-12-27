use super::*;
use crate::probe::{Body, Response};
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
        if let Some(location) = answer.strip_prefix("redirect ") {
            res = res.status(302).header("location", location);
        }
        res.body(Box::new(io::Cursor::new(answer.as_bytes().to_vec())) as Body)
            .map_err(io::Error::other)
    }
}
impl Api for Replay<'_> {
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
#[test]
fn routes_and_rejections() -> Result<()> {
    assert_eq!(ALL_DOMAINS.len(), 133);
    assert_eq!(
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len(),
        ALL_DOMAINS.len()
    );
    for path in [
        "abc.net.au/story",
        "abdl.st/video/a_1",
        "adultdb.io/item/",
        "adultempire.com/unlimited/9/film.html",
        "x.ak.sv/series/1",
        "dausel.co/abc",
        "alphatv.gr/shows/series",
        "amateurgalore.net/index/video/a",
        "aniwatcher.io/series/test",
        "animefrenzy.org/watch/a-8?ep=1",
        "anime-ultime.net/file-0-1/3/a",
        "app.frame.io/reviews/12345678-1234-1234-1234-123456789abc",
        "archivebate.cc/embed/123",
        "areena.yle.fi/1-2",
        "plus.rtl.de/podcast/abc-def",
        "av-th.net/test/",
        "aventertainments.com/show",
        "avxhm.in/music/item",
        "babevr.com/folder/0123456789abcdef0123456789abcdef",
        "videosz.com/dvd/test/title",
        "members.mygf.com/product/1/movie/2",
        "bato.to/title/3-book",
        "xbato.org/series/3",
        "battwo.com/title/3-book/1-vol_1-ch_2",
        "alice.bdsmlr.com/post/1",
        "bentbox.co/box_view?abc",
    ] {
        let u = parse(&format!("https://{path}"))?;
        assert!(is_container(&u), "{path}");
        assert!(link_id(&u).is_some());
    }
    for raw in [
        "http://app.frame.io/reviews/12345678-1234-1234-1234-123456789abc",
        "https://ak.sv/download/1",
        "https://abc.net.au.example.org/x",
        "https://bato.to/title/abc",
        "https://avxhm.in/music/facet/a",
        "https://abc.net.au:8443/a",
    ] {
        assert!(!is_container(&parse(raw)?));
    }
    Ok(())
}
#[test]
fn guest_errors() {
    for (path, error) in [
        ("abdl.st/video/abc", Error::CaptchaRequired),
        ("adultdb.io/test/", Error::CaptchaRequired),
        ("bang.com/video/a/b", Error::AccountRequired),
        ("abc.net.au/a", Error::PasswordRequired),
        ("areena.yle.fi/1-2", Error::Restricted),
    ] {
        let body = match error {
            Error::CaptchaRequired => "hcaptcha-form",
            Error::PasswordRequired => "password_required",
            Error::Restricted => "geoblocked",
            _ => "",
        };
        assert_eq!(
            replay(
                &format!("https://{path}"),
                &[(path, body)],
                &Options::default()
            ),
            Err(error)
        );
    }
    for path in [
        "members.bangbros.com/product/1/movie/2",
        "bentbox.co/box?abc",
        "badoinkvr.com/folder/0123456789abcdef0123456789abcdef",
        "user.bdsmlr.com/search/x",
    ] {
        assert_eq!(
            replay(&format!("https://{path}"), &[], &Options::default()),
            Err(Error::AccountRequired)
        );
    }
}
#[test]
fn titles_and_sizes() -> Result<()> {
    let html = r#"<script id="__NEXT_DATA__" type="application/json">{"node":{"docType":"audioepisode","duration":1,"title":"Episode","id":1,"renditions":[{"MIMEType":"audio/mpeg","fileSize":123,"url":"https://cdn.example.org/a"}]}}</script>"#;
    let o = replay("https://abc.net.au/a", &[("/a", html)], &Options::default())?;
    let e = o.items.first().ok_or(Error::Empty)?;
    assert_eq!(e.name.as_deref(), Some("Episode.mp3"));
    assert_eq!(e.subdir.as_deref(), Some("Episode"));
    assert_eq!(e.size, Some(123));
    let frame = r#"[{"asset":{"name":"demo.mov","original":"https://cdn.example.org/a","filesize":77,"h264_720":"https://cdn.example.org/b","transcode_statuses":{"h264_720":{"encode_status":"success"}}}}]"#;
    let o = replay(
        "https://app.frame.io/reviews/12345678-1234-1234-1234-123456789abc",
        &[("/items/shared", frame)],
        &Options::default(),
    )?;
    assert_eq!(o.items.len(), 2);
    assert_eq!(o.items.first().and_then(|e| e.size), Some(77));
    Ok(())
}
#[test]
fn html_outputs() -> Result<()> {
    for (path, body, suffix) in [
        (
            "akwam.cc/movie/1",
            r#"<a href="/download/99" class="link-download">"#,
            "/download/99",
        ),
        ("ally.sh/ab", "redirect https://example.org/end", "/end"),
        (
            "amateurgalore.net/index/video/id",
            "movie_id=123",
            "/123/bla.html",
        ),
        (
            "anime-ultime.net/file-0-1/4",
            "info-0-1/3/abc",
            "/info-0-1/3/abc",
        ),
        (
            "archivebate.com/watch/1",
            r#"<iframe src="https://player.example.org/embed">"#,
            "/embed",
        ),
        (
            "areena.yle.fi/1-2",
            r#"<link itemprop="contentUrl" href="https://cdn.example.org/a">"#,
            "/a",
        ),
        (
            "av-th.co/test",
            r#"<iframe src="https://loadx.ws/video/0123456789abcdef0123456789abcdef">"#,
            "/video/0123456789abcdef0123456789abcdef",
        ),
        (
            "aventertainments.com/item",
            r#"<source src="https://cdn.example.org/video.m3u8">"#,
            "/video.m3u8",
        ),
        (
            "avxhome.st/music/a",
            r#"<a href="/go/abc">go</a>"#,
            "/go/abc",
        ),
        (
            "bang.com/dvd/a/title",
            r#"<a href="/video/1/name">"#,
            "/video/1/name",
        ),
        (
            "bangbros.com/video1/a",
            r#"<b data-shoot="{&quot;trailer&quot;:&quot;https://cdn.example.org/trailer.mp4&quot;}">"#,
            "/trailer.mp4",
        ),
        (
            "bato.to/series/2",
            r#"<a class="chapt" href="/chapter/1">"#,
            "/chapter/1",
        ),
        (
            "bato.to/title/2-a",
            r#"<a href="/title/2-a/3-vol_1-ch_1">"#,
            "/title/2-a/3-vol_1-ch_1",
        ),
        (
            "bato.to/chapter/1",
            r#"const imgHttps = ["https://cdn.example.org/1.jpg"];"#,
            "/1.jpg",
        ),
    ] {
        let o = replay(
            &format!("https://{path}"),
            &[(path, body)],
            &Options::default(),
        )?;
        assert_eq!(
            o.items.first().map(|e| e.url.path()),
            Some(suffix),
            "{path}"
        );
    }
    Ok(())
}

#[test]
fn nested_images_and_blog_pagination() -> Result<()> {
    let html = r#"<meta property="og:title" content="Series - Read Free Manga Online at Bato"><div props="{&quot;imageFiles&quot;:[0,&quot;[[0,\&quot;https://cdn.example.org/p.jpg\&quot;]]&quot;]}">"#;
    let o = replay(
        "https://bato.to/title/3-a/4-ch_2",
        &[("/title/", html)],
        &Options::default(),
    )?;
    assert_eq!(o.package.as_deref(), Some("Series"));
    assert_eq!(
        o.items.first().and_then(|e| e.name.as_deref()),
        Some("1_p.jpg")
    );
    let steps = [
        ("blog-tag-affinity", r#"{"blogName":"Example","blogId":5}"#),
        (
            "list-blog-activity",
            r#"{"timelineItems":[{"post":{"id":9,"blogName":"Example","mediaRepresentation":{"items":[{"original":{"url":"https://cdn.example.org/uploads/photos/2025/01/p.jpg"}}]}}}],"page":{"nextPageToken":"next"}}"#,
        ),
        (
            r#""page_token":"next""#,
            r#"{"timelineItems":[{"post":{"id":10,"blogName":"Example","content":{"url":"https://example.org/end"}}}]}"#,
        ),
    ];
    let o = replay(
        "https://bdsmlr.com/blog/example",
        &steps,
        &Options::default(),
    )?;
    assert_eq!(o.items.len(), 2);
    let first = o.items.first().ok_or(Error::Empty)?;
    assert_eq!(first.name.as_deref(), Some("example_2025_01_9.jpg"));
    assert_eq!(
        first.referer.as_ref().and_then(Url::host_str),
        Some("example.bdsmlr.com")
    );
    for (max_items, max_pages) in [(1, 2), (2, 1)] {
        let limited = replay(
            "https://bdsmlr.com/blog/example",
            steps.get(..2).ok_or(Error::Protocol)?,
            &Options {
                max_items,
                max_pages,
                password: None,
            },
        )?;
        assert_eq!(limited.items.len(), 1);
    }
    Ok(())
}
#[test]
fn episode_apis() -> Result<()> {
    let o = replay(
        "https://animefrenzy.cc/watch/name-1?ep=2",
        &[
            ("/watch/", ""),
            (
                "servers?episodeId=2",
                r#"{"status":true,"html":"Episode 4 data-id=\"8\""}"#,
            ),
            (
                "sources?id=8",
                r#"{"link":"https://player.example.org/video"}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(o.package.as_deref(), Some("name - Episode 4"));
    let o = replay(
        "https://alphatv.gr/shows/title",
        &[
            ("/shows/", r#"window.Episodes.ShowId = 2; "CategoryId":9"#),
            (
                "Key=9&Page=1&PageSize=50&ShowId=2",
                r#"<div class="episodeItem flexClm4">WebTvVideoId&quot;:8<a class="openVideoPopUp">One</a></div>"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(
        o.items.first().and_then(|e| e.name.as_deref()),
        Some("titleOne.mp4")
    );
    let o = replay(
        "https://aniwatcher.to/series/show",
        &[
            (
                "/series/show",
                r#"pages: 2, hrefTextPrefix: '/series/show?page=' href="/one"> <span class="img""#,
            ),
            ("page=2", r#"href="/two"> <span class="img""#),
        ],
        &Options::default(),
    )?;
    assert_eq!(o.items.len(), 2);
    Ok(())
}
#[test]
fn preview_and_podcast() -> Result<()> {
    let o = replay(
        "https://adultempire.com/1/title.html",
        &[
            ("/1/title.html", "item: '87'"),
            (
                "item_id=87",
                r#"{"contentUrl":"https://cdn.example.org/t.mp4"}"#,
            ),
            (
                r#""item_id":87"#,
                r#"{"item_detail":{"title":"Movie","poster":"https://cdn.example.org/p.jpg"}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(o.items.len(), 2);
    let o = replay(
        "https://plus.rtl.de/podcast/series-123",
        &[
            ("/podcast/", ""),
            ("main.", r#"client_secret:"a-b""#),
            (
                "grant_type=client_credentials",
                r#"{"access_token":"fixture"}"#,
            ),
            (
                "PodcastDetail",
                r#"{"data":{"podcast":{"title":"Show","numberOfEpisodes":1,"episodes":{"items":[{"url":"https://cdn.example.org/1.mp3","title":"Pilot"}]}}}}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(
        o.items.first().and_then(|e| e.name.as_deref()),
        Some("Pilot.mp3")
    );
    Ok(())
}
#[test]
fn public_cancellation_and_limits() -> Result<()> {
    let token = CancelToken::default();
    let u = parse("https://abc.net.au/article")?;
    let zero = Options {
        max_pages: 0,
        ..Options::default()
    };
    assert_eq!(crawl(&u, &zero, &token), Err(Error::Empty));
    token.cancel();
    assert_eq!(
        crawl(&u, &Options::default(), &token),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn scenes_and_redirects() -> Result<()> {
    let o = replay(
        "https://adultempire.com/1/title.html",
        &[
            (
                "/1/title.html",
                r#"item: '1' ShowMoreScreens2017(1,2,3,4, '/1/x') scene_id='4'><img src="1"><a href="https://cdn.example.org/a.jpg" class="fancy screen" data-video="scenePreview_4""#,
            ),
            (
                "item_id=1",
                r#"{"thumbnailUrl":"https://cdn.example.org/thumb.jpg"}"#,
            ),
            ("trailer", r#"{"item_detail":{"title":"Movie"}}"#),
            (
                "sceneID=4",
                r#"<a rel="scenescreenshots" href="https://cdn.example.org/b.jpg">"#,
            ),
            (
                "preview",
                r#"{"playlist_url":"https://cdn.example.org/scene.m3u8"}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(o.items.len(), 4);
    assert_eq!(
        o.items.get(2).and_then(|e| e.name.as_deref()),
        Some("Movie - Scene 1_2.jpg")
    );
    let r = replay(
        "https://amateurgalore.net/item/1/title.html",
        &[("/item", "redirect https://cdn.example.org/movie")],
        &Options::default(),
    )?;
    assert_eq!(r.items.first().map(|e| e.url.path()), Some("/movie"));
    assert_eq!(
        replay(
            "https://archivebate.cc/embed/2",
            &[("archivebate.com/watch/2", "This video has been deleted")],
            &Options::default()
        ),
        Err(Error::NotFound)
    );
    Ok(())
}
