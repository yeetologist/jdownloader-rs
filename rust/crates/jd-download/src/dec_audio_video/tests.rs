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
fn check(raw: &str, steps: &[(&str, &str)]) -> Result<Output> {
    replay(raw, steps, &Options::default())
}

#[test]
fn routes_and_ids() -> Result<()> {
    assert_eq!(ALL_DOMAINS.len(), 18);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 18);
    for bad in [
        "https://coub.com/view/id",
        "https://coub.com/embed/id",
        "https://fake.tiktok.com/@abc",
        "https://www.vimeo.com.bad/123",
        "https://soundcloud.com/login",
        "https://api.soundcloud.com/playlists/12",
        "https://jamendo.com/track/42",
        "https://user@vimeo.com/1",
        "https://coub.com:1234/name",
    ] {
        assert!(
            !is_container(&Url::parse(bad).map_err(|_| Error::Protocol)?),
            "{bad}"
        );
    }
    for (raw, want) in [
        (
            "http://player.vimeo.com/play/555?s=123_1_abc",
            "https://vimeo.com/123",
        ),
        (
            "https://twitchtv.com/test/video/23",
            "https://twitch.tv/videos/23",
        ),
        (
            "https://clips.twitch.tv/embed?clip=Sample",
            "https://clips.twitch.tv/Sample",
        ),
    ] {
        assert_eq!(link_id(&parse(raw)?).as_deref(), Some(want));
    }
    Ok(())
}

#[test]
fn soundcloud_sets_and_redirects() -> Result<()> {
    let o = check(
        "https://soundcloud.com/me/sets/abc",
        &[
            (
                "/me/sets/abc",
                r#"<script>window.__sc_hydration = [{"hydratable":"playlist","data":{"title":"Set","user":{"username":"Me"},"tracks":[{"permalink_url":"https://soundcloud.com/me/one","title":"One"}],"next_href":"https://api-v2.soundcloud.com/part2"}}]</script>"#,
            ),
            (
                "/part2",
                r#"{"collection":[{"track":{"permalink_url":"https://soundcloud.com/me/two"}}]}"#,
            ),
        ],
    )?;
    assert_eq!(o.package.as_deref(), Some("Me - Set"));
    assert_eq!(o.items.len(), 2);
    assert_eq!(o.items[0].name.as_deref(), Some("One"));
    assert_eq!(o.items[1].subdir, o.package);
    assert_eq!(
        o.items[1].referer.as_ref().map(Url::path),
        Some("/me/sets/abc")
    );
    for h in ["snd.sc", "on.soundcloud.com"] {
        let o = check(
            &format!("https://{h}/ABC"),
            &[
                ("/ABC", "redirect https://soundcloud.com/user/song"),
                ("/user/song", ""),
            ],
        )?;
        assert_eq!(o.items[0].url.path(), "/user/song");
    }
    Ok(())
}
#[test]
fn audio_albums() -> Result<()> {
    let b = check(
        "https://artist.bandcamp.com/album/new",
        &[(
            "/album/new",
            r#"<div data-tralbum="{&quot;artist&quot;:&quot;Me&quot;,&quot;current&quot;:{&quot;title&quot;:&quot;New&quot;},&quot;trackinfo&quot;:[{&quot;title_link&quot;:&quot;/track/one&quot;}]}">"#,
        )],
    )?;
    assert_eq!(b.items[0].url.path(), "/track/one");
    assert_eq!(b.package.as_deref(), Some("Me - New"));
    let a = check(
        "https://audiomack.com/embed/album/me/new",
        &[(
            "/album/me/new",
            r#"{"results":{"artist":"A","title":"B","tracks":[{"uploader":{"url_slug":"a"},"url_slug":"b"}]}}"#,
        )],
    )?;
    assert_eq!(a.items[0].url.path(), "/a/song/b");
    let j = check(
        "https://jamen.do/list/a42",
        &[
            (
                "/api/albums?id%5B%5D=42",
                r#"[{"artistId":1,"name":"Two","tracks":[{"id":11}]}]"#,
            ),
            ("/api/artists", r#"[{"name":"One"}]"#),
        ],
    )?;
    assert_eq!(j.package.as_deref(), Some("One - Two"));
    assert_eq!(j.items[0].url.path(), "/t/11");
    Ok(())
}
#[test]
fn mixcloud_cursor_and_iframe() -> Result<()> {
    let out = check(
        "https://www.mixcloud.com/dj/",
        &[
            (
                "UserUploadsQuery",
                r#"{"data":{"user":{"uploads":{"edges":[{"node":{"slug":"one"},"cursor":"end1"}],"pageInfo":{"hasNextPage":true}}}}}"#,
            ),
            (
                "end1",
                r#"{"data":{"user":{"uploads":{"edges":[{"node":{"slug":"two"}}]}}}}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[1].url.path(), "/dj/two/");
    assert_eq!(
        check(
            "https://mixcloud.com/widget/iframe/?feed=%2Fdj%2Fone%2F",
            &[]
        )?
        .items[0]
            .url
            .path(),
        "/dj/one/"
    );
    Ok(())
}
#[test]
fn vimeo_and_portfolio() -> Result<()> {
    let out = check(
        "https://vimeo.com/me/videos",
        &[
            ("/me/videos", r#"<div id="clip_123"><a href="/page:2/">"#),
            ("/page:2/sort:date/format:detail", r#"id="clip_456""#),
        ],
    )?;
    assert_eq!(out.items[1].url.path(), "/456");
    let out = check(
        "https://vimeopro.com/one/two/video/321",
        &[(
            "/video/321",
            r#"<iframe src="//player.vimeo.com/video/321?h=abc">"#,
        )],
    )?;
    assert_eq!(out.items[0].url.query(), Some("h=abc"));
    let out = check(
        "https://vimeo.com/showcase/3",
        &[(
            "/showcase/3",
            r#"<script id="app-data" type="application/json">{"clips":[{"config":"https://player.vimeo.com/video/15"}]}</script>"#,
        )],
    )?;
    assert_eq!(out.items[0].url.path(), "/video/15");
    Ok(())
}
#[test]
fn daily_playlist_and_quality() -> Result<()> {
    let out = check(
        "https://www.dailymotion.com/playlist/x123",
        &[(
            "DESKTOP_COLLECTION_VIDEO_QUERY",
            r#"{"data":{"collection":{"name":"List","channel":{"name":"DJ"},"videos":{"edges":[{"node":{"xid":"x54"}}]}}}}"#,
        )],
    )?;
    assert_eq!(out.items[0].url.path(), "/video/x54");
    assert_eq!(out.package.as_deref(), Some("DJ - List"));
    let out = check(
        "https://geo.dailymotion.com/player.html?video=x12",
        &[(
            "/metadata/video/x12",
            r#"{"title":"Film","qualities":{"720":[{"url":"https://a.dmcdn.net/movie.mp4"}]},"posters":{"720":"https://a.dmcdn.net/cover.jpg"}}"#,
        )],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("Film - 720"));
    Ok(())
}
#[test]
fn twitch_and_tiktok() -> Result<()> {
    let out = check(
        "https://twitch.tv/me/videos",
        &[
            ("users?login=me", r#"{"users":[{"_id":"13"}]}"#),
            (
                "channels/13/videos",
                r#"{"videos":[{"_id":"v42","title":"Live"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].url.path(), "/videos/42");
    let out = check(
        "https://tiktok.com/@me",
        &[(
            "/@me",
            r#"<script id="SIGI_STATE">{"ItemModule":{"987":{"id":"987","author":"me"}}}</script>"#,
        )],
    )?;
    assert_eq!(out.items[0].url.path(), "/@me/video/987");
    for h in ["vt", "vm"] {
        let out = check(
            &format!("https://{h}.tiktok.com/a/"),
            &[
                ("/a/", "redirect https://www.tiktok.com/@me/video/987"),
                ("/@me/video/987", ""),
            ],
        )?;
        assert_eq!(out.items[0].url.path(), "/@me/video/987");
    }
    Ok(())
}
#[test]
fn redgifs_gallery_profile_and_niche() -> Result<()> {
    let auth = ("/auth/temporary", r#"{"token":"fixture"}"#);
    let out = check(
        "https://redgifs.com/ifr/Test",
        &[
            auth,
            ("/gifs/Test", r#"{"gif":{"gallery":5}}"#),
            ("/gallery/5", r#"{"gifs":[{"id":"One"},{"id":"Two"}]}"#),
        ],
    )?;
    assert_eq!(out.items[1].url.path(), "/watch/Two");
    for p in ["users/me", "niches/sample"] {
        let out = check(
            &format!("https://v3.redgifs.com/{p}"),
            &[
                auth,
                (p, r#"{"pages":2,"gifs":[{"id":"One"}]}"#),
                ("page=2", r#"{"pages":2,"gifs":[{"id":"Two"}]}"#),
            ],
        )?;
        assert_eq!(out.items.len(), 2);
    }
    Ok(())
}
#[test]
fn bilibili_and_nico() -> Result<()> {
    let out = check(
        "https://www.bilibili.com/video/av5/?p=2",
        &[(
            "av5",
            r#"window.__INITIAL_STATE__={"videoData":{"title":"Film","pages":[{"page":1},{"page":2,"part":"two"}]}};"#,
        )],
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].name.as_deref(), Some("two"));
    let out = check(
        "https://www.nicovideo.jp/user/4/mylist/5",
        &[(
            "mylist/5",
            r#"MylistGroup.preloadSingle(5, {name: "A &amp; B"}); https:\/\/www.nicovideo.jp\/watch\/sm45"#,
        )],
    )?;
    assert_eq!(out.package.as_deref(), Some("A & B"));
    assert_eq!(out.items[0].url.path(), "/watch/sm45");
    assert_eq!(out.items[0].name.as_deref(), Some("sm45"));
    Ok(())
}
#[test]
fn bounds_partial_and_cancel() -> Result<()> {
    let url = "https://coub.com/name";
    let first = (
        "page=1",
        r#"{"total_pages":2,"coubs":[{"type":"Coub::Simple","permalink":"x"},{"type":"Coub::Simple","permalink":"x"},{"type":"Other","permalink":"y"}]}"#,
    );
    for (max_pages, max_items) in [(1, 5), (5, 1)] {
        let out = replay(
            url,
            &[first],
            &Options {
                max_pages,
                max_items,
                password: None,
            },
        )?;
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].url.path(), "/view/x");
        assert_eq!(out.items[0].name.as_deref(), Some("x.mp4"));
    }
    let out = check(url, &[first, ("page=2", r#"{"error":"rate_limited"}"#)])?;
    assert_eq!(out.partial, Some(Error::RateLimited(None)));
    let token = CancelToken::default();
    token.cancel();
    assert_eq!(
        run(
            &parse(url)?,
            &Options::default(),
            &token,
            &Replay(Mutex::default())
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn classified_errors_and_redirect_scope() {
    assert_eq!(
        check(
            "https://www.nicovideo.jp/mylist/5",
            &[("mylist/5", "> This My List is set as private")]
        ),
        Err(Error::AccountRequired)
    );
    for (body, error) in [
        (r#"{"error":{"code":"DM007"}}"#, Error::Restricted),
        (r#"{"private":true}"#, Error::AccountRequired),
        (r#"{"status":"deleted"}"#, Error::NotFound),
        ("redirect https://coub.com/name", Error::Protocol),
    ] {
        assert_eq!(
            check("https://dailymotion.com/video/x1", &[("/metadata", body)]),
            Err(error)
        );
    }
}
#[test]
fn paginated_portfolio_and_mobile_playlists() -> Result<()> {
    let out = check(
        "https://vimeopro.com/me/work",
        &[
            (
                "/me/work",
                r#"<iframe src="//player.vimeo.com/video/5?portfolio_id=27"><a href="/me/work/video/5">"#,
            ),
            ("/page/2", r#"<a href="/me/work/video/5">"#),
        ],
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(
        out.items[0].url.as_str(),
        "https://player.vimeo.com/video/5?portfolio_id=27"
    );
    let out = check(
        "https://www.tiktok.com/music/pop-777",
        &[
            (
                "/music/aweme/?music_id=777",
                r#"{"aweme_list":[{"author":{"unique_id":"me"},"aweme_id":"9"}],"cursor":2,"has_more":1}"#,
            ),
            (
                "cursor=2",
                r#"{"aweme_list":[{"author":{"unique_id":"me"},"aweme_id":"11"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[1].url.path(), "/@me/video/11");
    let out = check(
        "https://www.tiktok.com/tag/pop",
        &[
            ("/tag/pop", "snssdk123://challenge/detail/42"),
            (
                "/challenge/aweme/?ch_id=42",
                r#"{"aweme_list":[{"author":{"unique_id":"me"},"aweme_id":"9"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.package.as_deref(), Some("tag - pop"));
    Ok(())
}
#[test]
fn public_soundcloud_resolution() -> Result<()> {
    let out = check(
        "https://soundcloud.com/me/tracks",
        &[
            (
                "/me/tracks",
                r#"<script src="https://a.sndcdn.com/assets/main.js"></script>"#,
            ),
            ("/assets/main.js", r#"({client_id:"fixture"})"#),
            ("/resolve?url=", r#"{"kind":"user","id":4,"username":"Me"}"#),
            (
                "/users/4/tracks?limit=200&linked_partitioning=1&client_id=fixture",
                r#"{"collection":[{"permalink_url":"https://soundcloud.com/me/music"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].url.path(), "/me/music");
    Ok(())
}
