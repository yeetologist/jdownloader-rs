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
fn sample(url: &str, body: &str) -> Result<Output> {
    replay(url, &[("", body)], &Options::default())
}
#[test]
fn routes() -> Result<()> {
    assert_eq!(ALL_DOMAINS.len(), 98);
    assert_eq!(
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len(),
        ALL_DOMAINS.len()
    );
    for h in ALL_DOMAINS {
        assert_eq!(h.to_ascii_lowercase(), *h);
        assert!(h.contains('.'));
    }
    for u in [
        "https://localhost/a.m3u8",
        "https://127.0.0.1/a.ram",
        "https://evil.example/gopro.com/v/abcd",
        "https://other.gta5-mods.com/tools/name",
        "https://goldesel.to/history/123-hello",
        "https://www.gopro.com/media-library/a",
        "https://gopro.com/v/a/b/c",
        "https://name:password@hif.to/a",
    ] {
        assert!(
            !is_container(&Url::parse(u).map_err(|_| Error::InvalidUrl)?),
            "{u}"
        );
    }
    assert_eq!(
        link_id(&parse("http://hif.to/a")?).as_deref(),
        Some("https://hif.to/a")
    );
    assert_eq!(
        link_id(&parse("https://girlsreleased.com/#set/42")?).as_deref(),
        Some("https://girlsreleased.com/#set/42")
    );
    Ok(())
}
#[test]
fn playlists() -> Result<()> {
    let master = "#EXTM3U\n#EXT-X-SESSION-DATA:DATA-ID=\"com.title\",VALUE=\"Demo\"\n#EXT-X-STREAM-INF:BANDWIDTH=10,RESOLUTION=1280x720\n../hd/index.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=5\nlow.m3u8";
    let r = sample("https://cdn.example/path/master.m3u8", master)?;
    assert_eq!(r.package.as_deref(), Some("Demo"));
    assert_eq!(r.items.len(), 2);
    assert_eq!(r.items[0].url.as_str(), "https://cdn.example/hd/index.m3u8");
    let r = sample(
        "m3u8://https://cdn.example/playlist",
        "#EXTM3U\n#EXTINF:1,\ns.ts",
    )?;
    assert_eq!(r.items[0].url.as_str(), "https://cdn.example/playlist");
    let r = sample(
        "https://cdn.example/set.f4m",
        r#"<manifest><media url="one" width="20" height="10" bitrate="5"/><media url="two"/></manifest>"#,
    )?;
    assert_eq!(r.items[0].name.as_deref(), Some("set_20x10_br5.mp4"));
    assert_eq!(r.items.len(), 2);
    let r = sample(
        "https://cdn.example/set.ram",
        "https://files.example/a.rm\nhttps://files.example/a.rm\nhttp://files.example/b.rmvb",
    )?;
    assert_eq!(r.items.len(), 2);
    assert_eq!(
        r.items[0].referer,
        Some(parse("https://cdn.example/set.ram")?)
    );
    Ok(())
}
#[test]
fn imports() -> Result<()> {
    let r = sample(
        "https://cdn.example/index.nzb",
        r#"<nzb><file subject="&quot;a.rar&quot; yEnc (1/2)" date="20"><segments><segment bytes="7" number="1">a</segment><segment bytes="9" number="2">b</segment></segments></file></nzb>"#,
    )?;
    assert_eq!(r.items[0].name.as_deref(), Some("a.rar"));
    assert_eq!(r.items[0].size, Some(16));
    let r = sample(
        "http://groups.google.com/group/test/files/",
        r#"<td class="namecol"><a href="https://files.example/a">Notes</a></td><td class="sizecol">42 KB</td>"#,
    )?;
    assert_eq!(r.items[0].name.as_deref(), Some("Notes"));
    assert_eq!(r.items[0].size, Some(42_000));
    let r = sample(
        "https://video.example/html5/html5lib/v1.2/mwEmbedFrame.php/p/11/uiconf_id/22/entry_id/id1",
        r#"kalturaIframePackageData = {"entryResult":{"meta":{"name":"Title","dataUrl":"/sp/12/"},"contextData":{"flavorAssets":[{"id":"x","fileExt":"mp4","size":5,"height":40,"width":60,"bitrate":30}]}}};"#,
    )?;
    assert_eq!(r.items[0].size, Some(5120));
    Ok(())
}
#[test]
fn public_shares() -> Result<()> {
    let r = sample(
        "https://gopro.com/v/key/b",
        r#"<script>window.__reflectData={"collection":{"title":"Trip"},"collectionMedia":[{"id":"a"},{"id":"b","filename":"b.jpg"}]};</script>"#,
    )?;
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.items[0].name.as_deref(), Some("b.jpg"));
    let r = replay(
        "https://spaces.hightail.com/receive/ab",
        &[
            ("sessionInfo", r#"{"sessionId":"test"}"#),
            ("/spaces/url/ab?status=SEND", r#"{"id":"space"}"#),
            (
                "/files/space?",
                r#"{"name":"Set","children":[{"fileId":"f","versionId":"v","name":"a.zip","size":11}]}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(r.items[0].url.path(), "/api/v1/download/space/f/v");
    let r = replay(
        "https://my.hidrive.com/share/aa#$/sub",
        &[
            ("info?id=aa", r#"{"has_password":false}"#),
            (
                "token id=aa",
                r#"{"access_token":"test","root_name":"Album"}"#,
            ),
            (
                "dir?path=%2Fsub",
                r#"{"members":[{"type":"file","id":"a","name":"A%20B.jpg","size":42},{"type":"dir","path":"/sub/more"}]}"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(r.items[0].subdir.as_deref(), Some("Album/sub"));
    assert_eq!(r.items[0].name.as_deref(), Some("A B.jpg"));
    assert_eq!(r.items[1].url.fragment(), Some("$/sub/more"));
    Ok(())
}
#[test]
fn protected_containers() -> Result<()> {
    let u = "https://hide.cx/state/0123456789abcdef0123456789abcdef";
    assert_eq!(
        sample(u, r#"{"error":"no permission password is required"}"#),
        Err(Error::PasswordRequired)
    );
    let opt = Options {
        password: Some("a".to_owned()),
        max_items: 1,
        ..Options::default()
    };
    let r = replay(
        u,
        &[
            (
                r#"/unlock {"password":"a"}"#,
                r#"{"name":"Group","links":[{"id":23,"file":"a.zip","link_size":22},{"id":24}]}"#,
            ),
            ("/links/23", r#"{"url":"https://files.example/a"}"#),
        ],
        &opt,
    )?;
    assert_eq!(r.items[0].size, Some(22));
    assert_eq!(r.items[0].password, None);
    assert_eq!(
        replay("https://plus.gopro.com/media-library/", &[], &opt),
        Err(Error::AccountRequired)
    );
    assert_eq!(
        sample("https://mdh.to/link/1/2", "sitekey: \"abc\""),
        Err(Error::CaptchaRequired)
    );
    let r = sample(
        "https://warez-world.org/download/name",
        r#"<title>Test</title><span>Password:</span> demo <a href="/link/1/2">Go</a>"#,
    )?;
    assert_eq!(r.items[0].password.as_deref(), Some("demo"));
    Ok(())
}
#[test]
fn api_steps() -> Result<()> {
    let r = replay(
        "https://gronkh.tv/streams/23",
        &[
            ("info?episode=23", r#"{"title":"Demo"}"#),
            (
                "playlist?episode=23",
                r#"{"playlist_url":"https://cdn.example/test.m3u8"}"#,
            ),
            (
                "test.m3u8",
                "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=123\nlow.m3u8",
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(r.package.as_deref(), Some("Demo"));
    let r = replay(
        "https://de.gta5-mods.com/maps/city",
        &[
            (
                "/maps/city",
                r#"<a href="/maps/city/download/1" class="btn btn-primary btn-download">Go</a>"#,
            ),
            (
                "/download/1",
                r#"<a class="btn btn-primary btn-download" href="https://files.gta5-mods.com/uploads/123-city.zip">Go</a>"#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(r.items[0].name.as_deref(), Some("city.zip"));
    let r = sample(
        "https://girlsreleased.com/#set/42",
        r#"{"set":[42,"Title",null,"Site",[[0,0,0,"/file",0,"image.jpg"]],[[0,"Model"]]]}"#,
    )?;
    assert_eq!(r.package.as_deref(), Some("Site - Model - Set 42 - Title"));
    let r = sample("http://hif.to/xyz", "redirect https://example.org/abc")?;
    assert_eq!(r.items[1].url.as_str(), "https://turbobit.net/abc");
    Ok(())
}
#[test]
fn page_extractors() -> Result<()> {
    for (url, body, expected) in [
        (
            "https://girlswithmuscle.com/23",
            r#"<title>A</title><a href="/file.jpg">Link to full-size</a>"#,
            "/file.jpg",
        ),
        (
            "https://gloria.tv/video/abc",
            r#"<title>A</title><source type="video/mp4" src="https://cdn.example/a.mp4">"#,
            "/a.mp4",
        ),
        (
            "https://gogoplay4.com/download?id=abc",
            r#"<div class="dowload"><a href="https://cdn.example/movie.mp4">"#,
            "/movie.mp4",
        ),
        (
            "https://hamburg1.de/news/123/item.html",
            "videoURL = 'https://video.telvi.de/a.mp4';",
            "/a.mp4",
        ),
        (
            "https://hdporn92.com/example/",
            r#"<iframe src="https://cdn.example/embed">"#,
            "/embed",
        ),
        (
            "https://highporn.net/video/12",
            r#"{"file":"https://cdn.example/movie.mp4?x=1"}"#,
            "/movie.mp4",
        ),
        (
            "https://javhub.net/play/id",
            r#"<button class="playbtn" data-src="https://cdn.example/a.mp4">HD</button>"#,
            "/a.mp4",
        ),
        (
            "https://yourvoyeurvideos.com/video/test.html",
            r#"<source type="video/mp4" src="https://cdn.example/a.mp4">"#,
            "/a.mp4",
        ),
    ] {
        let r = sample(url, body)?;
        assert_eq!(r.items[0].url.path(), expected, "{url}");
    }
    let encoded = STANDARD.encode(r#"<source src="https://cdn.example/a.mp4" label="720p">"#);
    let r = sample("https://hitbdsm.com/example", &format!("q={encoded}"))?;
    assert_eq!(r.items[0].name.as_deref(), Some("example_720p.mp4"));
    let r = replay(
        "https://goldesel.to/film/123-example",
        &[
            ("film/", r#"<title>Demo</title><div data="abc;1">"#),
            (
                "/res/links data=abc%3B1",
                r#"url="https://files.example/a""#,
            ),
        ],
        &Options::default(),
    )?;
    assert_eq!(r.items.len(), 1);
    Ok(())
}
#[test]
fn pagination_and_limits() -> Result<()> {
    let first = "wppa-album=3 wppa-fromp=4 wppa-page=2 'https://hi-living.de/wp-content/uploads/wppa/thumbs/3/a.jpg'";
    let next = "wppa-page=3 'https://hi-living.de/wp-content/uploads/wppa/3/b.jpg'";
    let url = "https://hi-living.de/album";
    let r = replay(
        url,
        &[("/album", first), ("wppa-page=2", next)],
        &Options {
            max_pages: 2,
            ..Options::default()
        },
    )?;
    assert_eq!(r.items.len(), 2);
    assert_eq!(r.items[0].url.path(), "/wp-content/uploads/wppa/3/a.jpg");
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        run(
            &parse(url)?,
            &Options::default(),
            &cancel,
            &Replay(Mutex::default())
        ),
        Err(Error::Cancelled)
    );
    assert_eq!(
        sample(
            "https://gta5-mods.com/tools/demo",
            "Due to a high number of requests we have temporarily blocked traffic from your ip address for 2 minutes"
        ),
        Err(Error::RateLimited(Some(std::time::Duration::from_secs(
            120
        ))))
    );
    Ok(())
}
#[test]
fn variants_and_forced_referer() -> Result<()> {
    let url = format!(
        "https://cdn.example/title.m3u8?forced_referer={}",
        STANDARD.encode("https://origin.example/page")
    );
    let master = r#"#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="English",URI="en.m3u8"
#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID="s",NAME="German",URI="de.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=10,RESOLUTION=640x360,AUDIO="a",SUBTITLES="s"
low.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=20,RESOLUTION=640x360,AUDIO="a",SUBTITLES="s"
best.m3u8"#;
    let result = sample(&url, master)?;
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].url.path(), "/best.m3u8");
    assert_eq!(
        result.items[0].url.fragment(),
        Some("audio=English&sub=German")
    );
    assert_eq!(
        result.items[1].referer,
        Some(parse("https://origin.example/page")?)
    );
    Ok(())
}
