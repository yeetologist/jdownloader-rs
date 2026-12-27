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
fn routes() -> Result<()> {
    assert_eq!(ALL_DOMAINS.iter().collect::<HashSet<_>>().len(), 35);
    for (domain, path) in [
        ("ardmediathek.de", "video/show/YWJj"),
        ("daserste.de", "film.html"),
        ("sandmann.de", "video"),
        ("wdr.de", "clip.html"),
        ("sportschau.de", "sport.html"),
        ("wdrmaus.de", "video"),
        ("eurovision.de", "film.html"),
        ("sputnik.de", "a.html"),
        ("mdr.de", "a.html"),
        ("ndr.de", "a.html"),
        ("tagesschau.de", "a.html"),
        ("swrfernsehen.de", "a"),
        ("swr.de", "b"),
        ("ard.de", "code"),
        ("ardaudiothek.de", "sendung/abc/123"),
        ("ardsounds.de", "episode/urn:ard:item:abc"),
        ("arte.tv", "de/videos/RC-12/serie"),
        ("arte.fr", "embeds/fr/10-22-A"),
        ("br.de", "mediathek/podcast/abc/def/234"),
        ("kika.de", "a/videos/filme/b"),
        ("kurz.zdf.de", "abc/"),
        ("zdf.de", "play/a/b/c"),
        ("logo.de", "a"),
        ("zdfheute.de", "a"),
        ("3sat.de", "uri/transfer_SCMS_ab-c"),
        ("phoenix.de", "podcast/A/video/rss.xml"),
        ("maithinkx.de", "folge13"),
        ("tvthek.orf.at", "program/a"),
        ("orf.at", "video/1"),
        ("atv.at", "tv/a/b/c/d"),
        ("frankenfernsehen.tv", "mediathek/video/a"),
        ("baden-tv.com", "mediathek/video/a"),
        ("muenchen.tv", "mediathek/video/a"),
        ("tvingolstadt.de", "mediathek/video/a"),
        ("niederbayerntv.de", "mediathek/video/a"),
    ] {
        let prefix = if domain == "ard.de" { "go." } else { "" };
        let u = parse(&format!("http://{prefix}{domain}/{path}#a"))?;
        assert_eq!(site_host(&u), Some(domain), "{u}");
        assert_eq!(
            link_id(&u),
            Some(format!("https://{prefix}{domain}/{path}"))
        );
    }
    for bad in [
        "https://ard.de/test",
        "https://kurz.zdf.de/a/b",
        "https://arte.tv/de/videos/foo",
        "https://zdf.de.evil/a",
        "https://br.de/news",
        "https://kika.de/a",
        "https://atv.at/tv/a/b",
        "https://evil.arte.tv/de/videos/RC-12",
        "https://zdf.de:8080/play",
    ] {
        assert!(!is_container(&parse(bad)?), "{bad}");
    }
    Ok(())
}
#[test]
fn redirects() -> Result<()> {
    for u in [
        "http://go.ard.de/abc",
        "http://kurz.zdf.de/a/",
        "http://maithinkx.de/folge13",
    ] {
        let out = check(u, &[("https://", "redirect https://www.zdf.de/film")])?;
        assert_eq!(out.items[0].url.as_str(), "https://www.zdf.de/film");
        assert_eq!(check(u, &[("https://", "")]), Err(Error::NotFound));
    }
    Ok(())
}
#[test]
fn ard_widget_and_grid() -> Result<()> {
    let u = "https://www.ardmediathek.de/video/abc/YWJj";
    let out = check(
        u,
        &[
            ("/widgets/ard/asset/YWJj", r#"{"type":"player"}"#),
            (
                "/pages/ard/item/YWJj",
                r#"{"widgets":[{"title":"Film","mediaCollection":{"embedded":{"streams":[{"media":[{"url":"https://cdn.test/film.mp4"}]}],"subtitles":[{"sources":[{"url":"https://cdn.test/sub.vtt"}]}]}}}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.package.as_deref(), Some("Film"));
    let grid = check(
        u,
        &[(
            "/widgets/",
            r#"{"type":"gridlist","teasers":[{"longTitle":"Ä Ö","publicationService":{"partner":"ndr"},"id":"AQ"}]}"#,
        )],
    )?;
    assert_eq!(grid.items[0].url.path(), "/video/a-o/a-o/ndr/AQ");
    Ok(())
}
#[test]
fn audio_cursor() -> Result<()> {
    let u = "https://ardsounds.de/sendung/abc/123";
    let steps = [
        (
            r#""count":24"#,
            r#"{"data":{"show":{"title":"Show","items":{"nodes":[{"title":"X","duration":2,"audioList":[{"href":"//cdn.test/x.mp3","distributionType":"download","audioBitrate":128},{"href":"//cdn.test/y.mp3","audioBitrate":320}]}],"pageInfo":{"hasNextPage":true,"endCursor":"next"}}}}}"#,
        ),
        (
            r#""after":"next""#,
            r#"{"data":{"show":{"items":{"nodes":[{"title":"Y","audioList":[{"href":"https://cdn.test/y.mp3"}]}]}}}}"#,
        ),
    ];
    let out = check(u, &steps)?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].size, Some(32000));
    assert_eq!(out.items[0].name.as_deref(), Some("1 - X.mp3"));
    for options in [
        Options {
            max_pages: 1,
            ..Options::default()
        },
        Options {
            max_items: 1,
            ..Options::default()
        },
    ] {
        let out = replay(u, &steps[..1], &options)?;
        assert_eq!(out.items[0].url.as_str(), "https://cdn.test/x.mp3");
        assert_eq!(out.partial, None);
    }
    Ok(())
}
#[test]
fn br_podcast() -> Result<()> {
    let out = check(
        "https://www.br.de/mediathek/podcast/test/12",
        &[
            (
                "12/episodes?items_per_page=24&page=1",
                r#"{"result":{"episodes":[{"podcast":{"title":"News"},"enclosure":{"url":"https://cdn.test/a","length":123,"filename":"abc.mp3"}}],"meta":{"episodes":{"pages":2,"items_per_page":1}}}}"#,
            ),
            (
                "items_per_page=1&page=2",
                r#"{"result":{"episodes":[{"enclosure":{"url":"https://cdn.test/b"}}]}}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[0].size, Some(123));
    assert_eq!(out.items[1].package.as_deref(), Some("News"));
    Ok(())
}
#[test]
fn arte_video_and_series() -> Result<()> {
    let out = check(
        "https://arte.tv/de/videos/123-456-A/film",
        &[
            (
                "opa/v3/programs/de/123-456-A",
                r#"{"programs":[{"availability":{"hasVideoStreams":true},"mainVideo":{"title":"Film","language":"DE","programId":"123-456-A","links":{"videoStreams":{"web":{"href":"https://api.arte.tv/streams"}}}}}]}"#,
            ),
            (
                "/streams",
                r#"{"videoStreams":[{"url":"https://cdn.test/a.mp4"}]}"#,
            ),
            (
                "player/v2/config/DE/123-456-A",
                r#"{"data":{"attributes":{"streams":[{"url":"https://cdn.test/a.m3u8"}]}}}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    let collection = check(
        "https://arte.fr/fr/videos/RC-123/serie",
        &[
            (
                "collections/RC-123/",
                r#"{"zones":[{"name":"collection_subcollection","id":"RC-123_RC-234"}]}"#,
            ),
            (
                "playlist/fr/RC-234",
                r#"{"data":{"attributes":{"metadata":{"title":"Season"},"items":[{"providerId":"1","link":{"url":"https://arte.tv/fr/videos/123-456-A"}}]}}}"#,
            ),
        ],
    )?;
    assert_eq!(collection.package.as_deref(), Some("Season"));
    Ok(())
}
#[test]
fn zdf_tmd() -> Result<()> {
    let out = check(
        "https://zdf.de/film",
        &[
            (
                "/film",
                r#"<title>Movie</title>{"ptmdTemplate":"/tmd/2/{playerId}/vod/ptmd/x"}"#,
            ),
            (
                "/tmd/2/android_native_5/",
                r#"{"priorityList":[{"formitaeten":[{"qualities":[{"audio":{"tracks":[{"uri":"https://cdn.test/movie"}]}}]}]}],"captions":[{"uri":"https://cdn.test/caption"}],"attributes":{"downloadAllowed":{"value":true}}}"#,
            ),
            (
                "zdf_pd_download_1",
                r#"{"tracks":[{"uri":"https://cdn.test/a.mp4"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 3);
    assert_eq!(out.package.as_deref(), Some("Movie"));
    Ok(())
}
#[test]
fn kika_assets() -> Result<()> {
    let out = check(
        "https://kika.de/test/videos/filme/foo",
        &[
            ("proxy/v1/videos/foo", r#"{"externalId":"12345678-abc"}"#),
            ("/filme/foo", "<title>Filme: Film | KiKA</title>"),
            (
                "/foo/assets",
                r#"{"webvttUrl":"https://cdn.test/a.vtt","assets":[{"type":"hls","url":"https://cdn.test/a.m3u8"},{"type":"progressive","url":"https://cdn.test/b.mp4","frameHeight":720,"fileName":"12345678-abc.mp4"}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items.len(), 2);
    assert_eq!(out.items[1].name.as_deref(), Some("Film-720p.mp4"));
    Ok(())
}
#[test]
fn orf_video_and_audio() -> Result<()> {
    let out = check(
        "https://on.orf.at/video/123",
        &[
            (
                "/video/123",
                r#"<script id="__NUXT_DATA__">[{"encrypted_id":1},"public-id"]</script>"#,
            ),
            (
                "episode/encrypted/public-id",
                r#"{"date":"2025-01-01T01:00","title":"News","_embedded":{"segments":[{"_embedded":{"playlist":{"sources":[{"src":"https://cdn.test/video.mp4"}]}}}]}}"#,
            ),
        ],
    )?;
    assert_eq!(out.package.as_deref(), Some("2025-01-01 - News"));
    let audio = check(
        "https://sound.orf.at/podcast/oe1/show/b",
        &[(
            "podcast/oe1/show?episodes",
            r#"{"payload":{"author":"A","title":"T","episodes":[{"slug":"a"},{"slug":"b","enclosures":[{"type":"audio/mpeg","url":"https://cdn.test/b.mp3"}]}]}}"#,
        )],
    )?;
    assert_eq!(audio.items.len(), 1);
    assert_eq!(audio.package.as_deref(), Some("A - T"));
    Ok(())
}
#[test]
fn embedded_players() -> Result<()> {
    for (u, html) in [
        (
            "https://tvthek.orf.at/profile/1",
            r#"<div data-jsb="{&quot;playlist&quot;:{&quot;videos&quot;:[{&quot;sources&quot;:[{&quot;src&quot;:&quot;https://cdn.test/a.mp4&quot;}]}]}}">"#,
        ),
        (
            "https://atv.at/a/b/d123/",
            r#"var playlist = [{"sources":[{"src":"https://cdn.test/a.mp4"}]}];"#,
        ),
        (
            "https://www.muenchen.tv/mediathek/video/abc/",
            r#"<script type="application/ld+json">{"contentUrl":"https://cdn.test/a.mp4","name":"Film"}</script>"#,
        ),
        (
            "https://br.de/mediathek/podcast/show/episode/12",
            r#"<meta property="og:audio" content="https://cdn.test/a.mp4">"#,
        ),
        (
            "https://deviceids-a.wdr.de/ondemand/1/2.js",
            r#"$mediaObject.jsonpHelper.storeAndPlay({"_mediaArray":[{"_stream":["https://cdn.test/a.mp4"]}]});"#,
        ),
    ] {
        let out = check(u, &[(u, html)])?;
        assert_eq!(out.items[0].url.as_str(), "https://cdn.test/a.mp4");
    }
    let out = check(
        "https://swr.de/a",
        &[("/a", r#"<div data-cridid="crid://test/1">"#)],
    )?;
    assert!(out.items[0].url.path().starts_with("/ard/player/"));
    Ok(())
}
#[test]
fn errors_and_cancel() -> Result<()> {
    let u = "https://zdf.de/test";
    for (html, err) in [
        ("", Error::Empty),
        (
            r#"{"streams":[{"drm":true,"url":"https://cdn.test/a.mp4"}]}"#,
            Error::Restricted,
        ),
    ] {
        assert_eq!(check(u, &[("/test", html)]), Err(err));
    }
    assert_eq!(
        check(
            "https://ardmediathek.de/video/YWJj",
            &[("asset/", r#"{"error":"geo_blocked"}"#)]
        ),
        Err(Error::Restricted)
    );
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(&parse(u)?, &Options::default(), &cancel),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn series_documents_and_cursor() -> Result<()> {
    let out = check(
        "https://www.zdf.de/serien/show",
        &[
            (
                "/serien/show",
                r#"{"initialSeasonId":"one","ptmdTemplate":"/tmd/hero"}"#,
            ),
            (
                "seasonByCanonical",
                r#"{"data":{"smartCollectionByCanonical":{"title":"Series","seasons":{"nodes":[{"episodes":{"nodes":[{"tracking":{"piano":{"video":{"av_content_id":"ep1"}}}}],"pageInfo":{"hasNextPage":true,"endCursor":"c2"}}}]}}}}"#,
            ),
            (
                "/content/documents/ep1.json?profile=player-3",
                r#"{"mainVideoContent":{"http://zdf.de/rels/target":{"streams":{"default":{"http://zdf.de/rels/streams/ptmd-template":"/tmd/{playerId}/first"}}}}}"#,
            ),
            (
                "/tmd/android_native_5/first",
                r#"{"tracks":[{"uri":"https://cdn.test/ep1"}]}"#,
            ),
            (
                r#""episodesAfter":"c2""#,
                r#"{"data":{"smartCollectionByCanonical":{"seasons":{"nodes":[]}}}}"#,
            ),
        ],
    )?;
    assert_eq!(out.package.as_deref(), Some("Series"));
    assert_eq!(out.partial, None);
    assert_eq!(out.items[0].url.path(), "/ep1");
    Ok(())
}

#[test]
fn regional_xml_and_rss() -> Result<()> {
    let mdr = check(
        "https://www.mdr.de/show/video-123.html",
        &[(
            "video-123-avCustom.xml",
            "<shareTitle>Film</shareTitle><asset><progressiveDownloadUrl><![CDATA[https://cdn.test/stream]]></progressiveDownloadUrl></asset>",
        )],
    )?;
    assert_eq!(mdr.items[0].url.path(), "/stream");
    let feed = check(
        "https://www.phoenix.de/podcast/A/video/rss.xml",
        &[(
            "/video/rss.xml",
            "<channel><title>Daily</title><item><title>Monday</title><enclosure type='video/mp4' length='42' url='https://cdn.test/one' /></item></channel>",
        )],
    )?;
    assert_eq!(feed.items[0].size, Some(42));
    assert_eq!(feed.items[0].name.as_deref(), Some("Monday.mp4"));
    Ok(())
}

#[test]
fn java_single_episode_and_local_tv() -> Result<()> {
    let episode = check(
        "https://ardaudiothek.de/episode/123",
        &[(
            "item(id:$id)",
            r#"{"data":{"item":{"title":"X","show":{"title":"Show"},"duration":2,"audioList":[{"href":"//cdn.test/x.mp3","distributionType":"download","audioBitrate":128},{"href":"//cdn.test/y.mp3","audioBitrate":320}]}}}"#,
        )],
    )?;
    assert_eq!(episode.package.as_deref(), Some("Show"));
    assert_eq!(episode.items[0].url.as_str(), "https://cdn.test/x.mp3");
    assert_eq!(episode.items[0].name.as_deref(), Some("X.mp3"));
    assert_eq!(episode.items[0].size, Some(32000));
    let local = check(
        "https://www.muenchen.tv/mediathek/video/abc/",
        &[(
            "/mediathek/video/abc/",
            r#"<script type="application/ld+json">{"contentUrl":"https://cdn.test/a.mp4","name":"Film"}</script>"#,
        )],
    )?;
    assert_eq!(local.items[0].name.as_deref(), Some("Film.mp4"));
    assert_eq!(local.items[0].url.as_str(), "https://cdn.test/a.mp4");
    Ok(())
}

#[test]
fn dated_radio_broadcast() -> Result<()> {
    let out = check(
        "https://wien.orf.at/player/20220925/WTIT",
        &[
            (
                "radiothek-item-player/js/app.js",
                r#"stations:{wie:{loopstream:{host:"radio.test",channel:"wie"}}}"#,
            ),
            (
                "/wie/api/json/current/broadcast/WTIT/20220925?",
                r#"{"station":"Wien","title":"Radio","startISO":"2022-09-25","streams":[{"loopStreamId":"clip","start":2000,"end":5000,"startOffset":100,"endOffset":200}]}"#,
            ),
        ],
    )?;
    assert_eq!(out.items[0].size, Some(73728));
    assert!(
        out.items[0]
            .url
            .as_str()
            .ends_with("id=clip&offset=-100&offsetende=3000")
    );
    Ok(())
}
