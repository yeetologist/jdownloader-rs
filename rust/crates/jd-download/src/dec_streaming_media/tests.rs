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
        if answer.contains("selectionunavailable") {
            res = res.status(404);
        } else if let Some(location) = answer.strip_prefix("redirect ") {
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
fn java_routes() -> Result<()> {
    assert_eq!(ALL_DOMAINS.len(), 102);
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 102);
    for case in [
        "boxlinkqrr.com/d/abcdefgh",
        "old.bitchute.com/channel/ABC",
        "aparat.com/v/xyz",
        "aparat.com/playlist/23",
        "imdb.com/title/tt12/mediaindex",
        "imdb.com/de/title/tt12",
        "trailers.apple.com/trailers/a/b/",
        "bbc.co.uk/news/a",
        "bbc.iplayer/video/p1234567",
        "srf.ch/a",
        "www.raiplay.it/programmi/abc",
        "france2.fr/test",
        "france.tv/a.html",
        "rtbf.be/auvio/x",
        "flimmit.at/show/assets/42",
    ] {
        let url = parse(&format!("http://{case}#x"))?;
        assert!(is_container(&url), "{case}");
        let canonical = canonical(&url).ok_or(Error::InvalidUrl)?;
        assert_eq!(canonical.scheme(), "https");
        assert_eq!(canonical.fragment(), None);
        assert_eq!(link_id(&url), link_id(&canonical));
    }
    for case in [
        "brightcove.com/1",
        "bbc.iplayer/video/bad",
        "bbc.com.fake.test/x",
        "evil.imdb.com/title/tt12",
        "france.tv/a.jpg",
        "user@bbc.com/x",
        "bbc.com:1234/x",
        "lixstream.com/d/short",
        "imdb.com/title/tt12/mediaviewer/rm1",
    ] {
        assert!(
            !is_container(&Url::parse(&format!("https://{case}")).map_err(|_| Error::InvalidUrl)?),
            "{case}"
        );
    }
    Ok(())
}

#[test]
fn channel_and_geo() -> Result<()> {
    let url = "https://old.bitchute.com/channel/ABC";
    let out = check(
        url,
        &[
            (
                "/channel/ABC",
                r#"<meta itemprop="name" content="A &amp; B">"#,
            ),
            (
                r#""channel_id":"ABC""#,
                r#"{"videos":[{"video_id":"xy","video_name":"Film"}]}"#,
            ),
        ],
    )?;
    assert_eq!(
        out.items[0].url.as_str(),
        "https://www.bitchute.com/video/xy"
    );
    assert_eq!(out.items[0].name.as_deref(), Some("Film.mp4"));
    assert_eq!(out.items[0].subdir.as_deref(), Some("A & B"));
    assert_eq!(
        check(
            url,
            &[("/channel/", "This channel is unavailable at your location")]
        ),
        Err(Error::Restricted)
    );
    Ok(())
}
#[test]
fn folder_cursor_and_limits() -> Result<()> {
    let url = "https://boxlinkqrr.com/d/abcdefgh";
    let files: Vec<_> = (1..=20)
        .map(|i| json!({"id":i,"display_name":"clip.m3u8","size":22,"update_time":i}))
        .collect();
    let response = Value::Array(files).to_string();
    let steps = [
        (
            "/resources/abcdefgh",
            r#"{"suid":1,"files":[{"id":2,"display_name":"Pack"}]}"#,
        ),
        ("/assets/d/list", response.as_str()),
        (r#""file_id":"20""#, r#"[{"id":20},{"id":21}]"#),
    ];
    let out = check(url, &steps)?;
    assert_eq!(out.items.len(), 21);
    assert_eq!(out.items[0].name.as_deref(), Some("clip.mp4"));
    assert_eq!(out.items[0].size, Some(22));
    assert_eq!(out.items[20].url.query(), Some("p=1&f=21"));
    for (max_pages, max_items, count) in [(1, 25, 20), (2, 2, 2)] {
        let opt = Options {
            max_items,
            max_pages,
            ..Options::default()
        };
        assert_eq!(replay(url, &steps[..2], &opt)?.items.len(), count);
    }
    Ok(())
}
#[test]
fn aparat_playlist_and_default_quality() -> Result<()> {
    let out = check(
        "https://aparat.com/playlist/23",
        &[(
            "playlist_id/23",
            r#"{"data":{"attributes":{"cnt":1,"title":"Series"}},"included":[{"type":"Video","attributes":{"uid":"xyz"}},{"type":"User"}]}"#,
        )],
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(
        out.items[0].url.as_str(),
        "https://www.aparat.com/v/xyz?playlist=23"
    );
    let video = check(
        out.items[0].url.as_str(),
        &[(
            "videohash/xyz?pr=1&mf=1",
            r#"{"data":{"type":"VideoShow","attributes":{"title":"A","file_link_all":[{"profile":"720p","urls":["https://media.test/b"]},{"profile":"360p","urls":["https://media.test/a"]}]}}}"#,
        )],
    )?;
    assert_eq!(video.items[0].name.as_deref(), Some("A_720p.mp4"));
    Ok(())
}
#[test]
fn imdb_galleries() -> Result<()> {
    let out = check(
        "https://imdb.com/de/title/tt12",
        &[
            (
                "tt12/videogallery",
                r#"<title>A - Videos - IMDb</title><a href="/video/imdb/vi99">?page=2&ref_=a"#,
            ),
            (
                "?page=2",
                r#"<a href="/video/imdb/vi99"><a href="/videoplayer/vi98">"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].name.as_deref(), Some("99_A.mp4"));
    let photos = check(
        "https://imdb.com/title/tt12/mediaindex",
        &[(
            "mediaindex",
            r#"<a itemprop='url'>Film</a><a href="/title/tt12/mediaviewer/rm34">"#,
        )],
    )?;
    assert_eq!(photos.items[0].name.as_deref(), Some("Film_34_.jpg"));
    Ok(())
}
#[test]
fn apple_and_embedded_brightcove() -> Result<()> {
    let out = check(
        "https://trailers.apple.com/trailers/a/b/",
        &[
            ("/a/b/", "var FilmId = '1';"),
            (
                "/feeds/data/1.json",
                r#"{"page":{"movie_title":"A: B"},"clips":[{"versions":{"enus":{"sizes":{"hd":{"src":"https://media.test/hd.mov","width":1280},"sd":{"src":"https://media.test/sd.mov","width":640}}}}}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.package.as_deref(), Some("A-B"));
    assert_eq!(out.items[0].url.path(), "/hd.mov");
    let embedded = check(
        "https://france.tv/a.html",
        &[(
            "/a.html",
            r#"var experienceJSON = {"data":{"programmedContent":{"videoPlayer":{"mediaDTO":{"displayName":"Clip","renditions":[{"defaultURL":"https://media.test/movie.mp4","size":10}]}}}}};"#,
        )],
    )?;
    assert_eq!(embedded.items[0].size, Some(10));
    Ok(())
}
#[test]
fn bbc_and_media_selector() -> Result<()> {
    let out = check(
        "https://bbc.co.uk/news/a",
        &[(
            "/news/a",
            r#"<title>News</title><script>{"versionPid":"p1234567","vpid":"p1234567"}</script>"#,
        )],
    )?;
    assert_eq!(out.items.len(), 1);
    assert_eq!(
        out.items[0].url.as_str(),
        "https://bbc.iplayer/video/p1234567"
    );
    let selection = check(
        out.items[0].url.as_str(),
        &[
            ("iptv-all", r#"{"result":"selectionunavailable"}"#),
            (
                "/pc/",
                r#"{"media":[{"kind":"video","connection":[{"transferFormat":"hls","protocol":"https","href":"https://media.test/master.m3u8"}]}]}"#,
            ),
        ],
    )?;
    assert_eq!(selection.items[0].url.path(), "/master.m3u8");
    Ok(())
}
#[test]
fn swiss_chapters_and_rai_cards() -> Result<()> {
    let out = check(
        "https://srf.ch/a",
        &[
            ("/a", r#"<div data-assetid="urn:srf:video:abc">"#),
            (
                "byUrn/urn:srf:video:abc.json",
                r#"{"chapterList":[{"title":"Show","vendor":"SRF","date":"2025-01-01T12:00","podcastHdUrl":"https://media.test/hd","resourceList":[{"protocol":"HLS","url":"https://media.test/hls"}]}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.package.as_deref(), Some("2025-01-01_SRF_Show"));
    let rai = check(
        "https://www.raiplay.it/programmi/abc",
        &[
            ("/abc", r#"block="PublishingBlock-a" set="ContentSet-b""#),
            (
                "/episodes.json",
                r#"{"seasons":[{"episodes":[{"cards":[{"type":"RaiPlay Video Item","weblink":"/x"},{"type":"RaiPlay Video Item","is_live":true,"weblink":"/live"}]}]}]}"#,
            ),
        ],
    )?;
    assert_eq!(rai.items.len(), 1);
    assert_eq!(rai.items[0].url.path(), "/x");
    Ok(())
}
#[test]
fn france_and_account_restrictions() -> Result<()> {
    let url = "https://france.tv/a.html";
    let embed = check(
        url,
        &[(
            "/a.html",
            r#"<iframe data-src="https://media.test/embed"></iframe>"#,
        )],
    )?;
    assert_eq!(embed.items[0].url.path(), "/embed");
    for (answer, error) in [
        (r#"{"code":2009}"#, Error::Restricted),
        (r#"{"code":2017}"#, Error::Unsupported),
    ] {
        assert_eq!(
            check(
                url,
                &[
                    ("/a.html", r#"{"playerReplayId":"1a-2"}"#),
                    ("/videos/1a-2", answer)
                ]
            ),
            Err(error)
        );
    }
    assert_eq!(
        check("https://flimmit.at/show/assets/42", &[]),
        Err(Error::AccountRequired)
    );
    Ok(())
}
#[test]
fn rtbf_category_and_embed() -> Result<()> {
    let cat = check(
        "https://rtbf.be/auvio/categorie/a",
        &[("/categorie/", r#""https://rtbf.be/auvio/clip?id=42""#)],
    )?;
    let out = check(
        cat.items[0].url.as_str(),
        &[
            ("clip?id=42", ""),
            (
                "media?id=42&autoplay=1",
                r#"<div data-video="{&quot;title&quot;:&quot;Show&quot;,&quot;high&quot;:&quot;https://media.test/high-720p.mp4&quot;}">"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].name.as_deref(), Some("Show_http_720p.mp4"));
    Ok(())
}

#[test]
fn sounds_and_programmes() -> Result<()> {
    let sounds = check(
        "https://bbc.com/sounds/play/m1234567",
        &[(
            "/sounds/",
            r#"<script id="__NEXT_DATA__" type="application/json">{"a":[{"type":"playable_item","id":"m1234567","titles":{"entity_title":"Radio"},"release":{"date":"2024-01-11"},"download":{"quality_variants":{"a":{"file_size":10},"b":{"file_size":44}}}}]}</script>"#,
        )],
    )?;
    assert_eq!(sounds.items[0].size, Some(44));
    assert_eq!(
        sounds.items[0].name.as_deref(),
        Some("2024-01-11_bbc_Radio.mp4")
    );
    let prog = check(
        "https://bbc.com/programmes/abc",
        &[
            ("/abc", "<title>Series</title>"),
            (
                "playlist.json",
                r#"{"allAvailableVersions":[{"smpConfig":{"title":"Clip","items":[{"kind":"programme","vpid":"p1234567"}]}}]}"#,
            ),
        ],
    )?;
    assert_eq!(prog.items[0].package.as_deref(), Some("Clip"));
    Ok(())
}
#[test]
fn rai_relinker_and_redirect_scope() -> Result<()> {
    let steps = [
        (
            "/a.json",
            r#"{"name":"News","video":{"content_url":"http://mediapolis.rai.it/relinker/relinkerServlet.htm?cont=1"}}"#,
        ),
        (
            "cont=1&output=56",
            r#"<url type="content"><![CDATA[https://media.test/movie.mp4]]></url>"#,
        ),
    ];
    assert_eq!(
        check("https://rai.it/a.json", &steps)?.items[0].url.path(),
        "/movie.mp4"
    );
    assert_eq!(
        check(
            "https://bbc.com/news/a",
            &[("/news/a", "redirect https://rtbf.be/auvio/a")]
        ),
        Err(Error::Protocol)
    );
    Ok(())
}
