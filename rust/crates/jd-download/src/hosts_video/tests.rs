use super::*;
use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};

type Test = Result<(), Box<dyn std::error::Error>>;
type Step = (&'static str, &'static str);
struct Mock {
    steps: Mutex<VecDeque<Step>>,
    status: u16,
}
impl Mock {
    fn new(steps: &[Step]) -> Self {
        Self {
            steps: Mutex::new(steps.iter().copied().collect()),
            status: 200,
        }
    }
    fn respond(&self, url: &Url, headers: &HeaderMap, post: Option<&str>) -> io::Result<Response> {
        let (path, body) = self
            .steps
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))?;
        if !path.is_empty() {
            assert_eq!(url.path(), path);
        }
        if url.host_str() == Some("api.bitchute.com") {
            assert_eq!(post, Some(r#"{"video_id":"Ab"}"#));
            assert_eq!(headers[header::CONTENT_TYPE], "application/json");
        } else if path == "/api/videos/stream" {
            assert_eq!(post, Some("data=0&id=K&sb_csrf_session=abc"));
            assert_eq!(headers["x-csrftoken"], "abc");
        } else {
            assert!(post.is_none());
        }
        if path == "/facts/file/123" {
            assert_eq!(url.query(), Some("fc_start=4&fc_end=12"));
        }
        if path == "/xhr/video/abc" {
            assert!(
                url.query()
                    .is_some_and(|q| q.starts_with("hash=123z&domain="))
            );
        }
        let mut builder = http::Response::builder()
            .status(self.status)
            .header(header::SET_COOKIE, "sb_csrf_session=abc; Path=/");
        let mime = match body {
            "bytes" => {
                assert_eq!(headers[header::RANGE], "bytes=0-4");
                assert!(headers.contains_key(header::REFERER));
                "video/mp4"
            }
            "<html>bad" => "application/octet-stream",
            "redirect" => {
                builder = builder
                    .status(302)
                    .header(header::LOCATION, "https://streamable.com.invalid/clip.mp4");
                "text/html"
            }
            _ => "text/html",
        };
        builder
            .header(header::CONTENT_TYPE, mime)
            .body(Box::new(io::Cursor::new(body)) as crate::probe::Body)
            .map_err(io::Error::other)
    }
}
impl Api for Mock {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        _cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.respond(url, headers, None)
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        _cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.respond(url, headers, Some(&body))
    }
}

struct Case(&'static str, &'static str, &'static str, &'static [Step]);
const CASES: &[Case] = &[
    Case(
        "www.streamable.com/e/Ab",
        "streamable.com/Ab",
        "https://cdn.streamable.com/hi.mp4",
        &[(
            "/Ab",
            r#"<script>self.__next_f.push([1,"f:{\"shortcode\":\"Ab\",\"width\":1280,\"title\":\"Clip | Streamable\",\"files\":{\"mp4\":{\"url\":\"//cdn.streamable.com/hi.mp4\",\"size\":1234}}}"])</script>"#,
        )],
    ),
    Case(
        "old.bitchute.com/video/Ab",
        "www.bitchute.com/video/Ab/",
        "https://seed.bitchute.com/hi.mp4",
        &[
            ("/api/beta9/video", r#"{"video_name":"Clip"}"#),
            (
                "/api/beta/video/media",
                r#"{"media_url":"https://seed.bitchute.com/hi.mp4"}"#,
            ),
        ],
    ),
    Case(
        "www.hanime.tv/videos/hentai/clip-1",
        "hanime.tv/videos/hentai/clip-1",
        "https://hanime.tv/hi.mp4",
        &[(
            "/videos/hentai/clip-1",
            r#"<title>Clip</title><source src="/hi.mp4">"#,
        )],
    ),
    Case(
        "saint2.su/v/Ab",
        "saint2.su/v/Ab",
        "https://cdn.turbo.cr/hi.mp4",
        &[
            ("/v/Ab", r#"<span id="videoTitle">Clip</span>"#),
            (
                "/api/sign",
                r#"{"success":true,"url":"https://cdn.turbo.cr/hi.mp4"}"#,
            ),
        ],
    ),
    Case(
        "yucache.net/embed/Ab",
        "www.yourupload.com/watch/Ab",
        "https://www.yourupload.com/download?file=8&token=a",
        &[
            (
                "/watch/Ab",
                r#"<h1>Clip</h1><a href="/download?file=8">get</a>"#,
            ),
            (
                "/download",
                r#"<div data-url="/download?file=8&amp;token=a">"#,
            ),
        ],
    ),
    Case(
        "embed.redtube.tv/?id=1234",
        "www.redtube.com/1234",
        "https://a.rdtcdn.com/hi.mp4",
        &[
            (
                "/1234",
                r#"<meta property="og:title" content="Clip">playervars: {"mediaDefinitions":[{"format":"mp4","videoUrl":"/defs"}]}"#,
            ),
            (
                "/defs",
                r#"[{"quality":"360","videoUrl":"/lo.mp4"},{"quality":1080,"videoUrl":"https://a.rdtcdn.com/hi.mp4","videoSize":1234}]"#,
            ),
        ],
    ),
    Case(
        "de.youpornru.com/embed/123/slug",
        "www.youporn.com/watch/123/",
        "https://a.phncdn.com/hi.mp4",
        &[(
            "/watch/123/",
            r#"<h1>Clip</h1>video.mediaDefinition = [{"format":"hls","videoUrl":"/bad.m3u8"},{"format":"mp4","videoUrl":"https://a.phncdn.com/hi.mp4"}]"#,
        )],
    ),
    Case(
        "tube8.es/category/name/88/",
        "www.tube8.com/porn-video/88/",
        "https://www.tube8.com/hi.mp4",
        &[
            ("/porn-video/88/", r#"{"video_title":"Clip"}"#),
            (
                "/embed/88/",
                r#"mediaDefinition:[{"quality":720,"videoUrl":"/hi.mp4"}]"#,
            ),
        ],
    ),
    Case(
        "spankbang.party/ab/embed/title",
        "spankbang.com/ab/video/",
        "https://a.sb-cd.com/hi.mp4",
        &[(
            "/ab/video/",
            r#"<title>Clip</title>var stream_data = {"240p":["/lo.mp4"],"4k":["https://a.sb-cd.com/hi.mp4"]}"#,
        )],
    ),
    Case(
        "player.tnaflix.com/video/123",
        "player.tnaflix.com/video/123",
        "https://cdn.tnaflix.com/hi.mp4",
        &[
            ("/video/123", "<title>Clip - TNAFlix Porn Videos</title>"),
            (
                "/ajax/video-player/123",
                r#"{"html":"<source src='/lo.mp4' size='240'><source src='https://cdn.tnaflix.com/hi.mp4' size='720'>"}"#,
            ),
        ],
    ),
    Case(
        "beta.beeg.com/-00123?t=4-12",
        "beeg.com/-00123?t=4-12",
        "https://video.beeg.com/hi.mp4",
        &[(
            "/facts/file/123",
            r#"{"file":{"stuff":{"sf_name":"Clip"}},"fc_facts":[{"resources":{"fl_cdn_240":"lo.mp4","fl_cdn_1080":"hi.mp4"}}]}"#,
        )],
    ),
    Case(
        "eporner.com/embed/Ab",
        "www.eporner.com/video-Ab/",
        "https://www.eporner.com/dload/Ab/1/9-720p.mp4",
        &[(
            "/video-Ab/",
            r#"<title>Clip</title><a href="/dload/Ab/1/9-720p.mp4">MP4</a>"#,
        )],
    ),
    Case(
        "de.pornhub.org/embed/phabc",
        "www.pornhub.com/view_video.php?viewkey=phabc",
        "https://a.phncdn.com/hi.mp4",
        &[
            (
                "/view_video.php",
                r#"var flashvars_8 = {"video_title":"Clip","mediaDefinitions":[{"format":"mp4","videoUrl":"/video/get_media"}]}"#,
            ),
            (
                "/video/get_media",
                r#"[{"videoUrl":"https://a.phncdn.com/hi.mp4","quality":"1080"}]"#,
            ),
        ],
    ),
    Case(
        "xhamster12.xxx/videos/clip-xAb",
        "xhamster12.xxx/videos/clip-xAb",
        "https://a.xhcdn.com/hi.mp4",
        &[(
            "/videos/clip-xAb",
            r#"window.initials={"videoEntity":{"title":"Clip"},"xplayerSettings2":{"sources":{"standard":{"mp4":[{"quality":"360p","url":"/lo.mp4"},{"quality":"720p","url":"https://a.xhcdn.com/hi.mp4"}]}}}}"#,
        )],
    ),
];

#[test]
fn check_resolve_and_fetch_every_host() -> Test {
    let cancel = CancelToken::default();
    for Case(raw, target, media, steps) in CASES {
        let url = Url::parse(&format!("http://{raw}"))?;
        let expected = Url::parse(&format!("https://{target}"))?;
        assert_eq!(canonical(&url), Some(expected.clone()), "{raw}");
        assert_eq!(canonical(&expected), Some(expected.clone()));
        assert_eq!(link_id(&url), link_id(&expected));
        let info = check_with(&Mock::new(steps), &url, &cancel)?;
        assert!(info.available);
        let file = File::open(&Mock::new(steps), &url, &cancel)?;
        assert_eq!(file.media.as_str(), *media, "{raw}");
        assert_eq!(file.name(), "Clip.mp4", "{raw}");
        assert_eq!(Some(file.id()), link_id(&url));
        assert_eq!(file.resumable(), file.host != "streamable.com");
        let cap = match file.host {
            "streamable.com" | "bitchute.com" => 1,
            "tnaflix.com" => 2,
            _ => MAX_CHUNKS,
        };
        assert_eq!(file.max_chunks(99), cap);
        if matches!(file.host, "streamable.com" | "redtube.com") {
            assert_eq!(file.size(), Some(1234));
        }
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-4"));
        let mut bytes = String::new();
        file.fetch(&Mock::new(&[("", "bytes")]), &headers)?
            .into_body()
            .read_to_string(&mut bytes)?;
        assert_eq!(bytes, "bytes");
        for body in ["redirect", "<html>bad", "<html>error"] {
            assert!(file.fetch(&Mock::new(&[("", body)]), &headers).is_err());
        }
    }
    Ok(())
}

#[test]
fn domains_are_unique_and_inputs_are_scoped() -> Test {
    let mut domains = HashSet::new();
    for d in ALL_DOMAINS {
        assert!(domains.insert(d));
        assert_eq!(d.to_ascii_lowercase(), *d);
        assert!(!crate::providers::MEDIA_SITES.contains(d));
        assert!(!crate::hosts_file::ALL_DOMAINS.contains(d));
        assert!(!crate::templates::ALL_DOMAINS.contains(d));
    }
    for Case(raw, _, _, _) in CASES {
        let url = Url::parse(&format!("https://{raw}"))?;
        let host = site_host(&url).ok_or(Error::Invalid)?;
        for fake in [format!("{host}.invalid"), format!("fake{host}")] {
            let mut bad = url.clone();
            bad.set_host(Some(&fake))?;
            assert!(!is_file(&bad));
            assert!(validate_media(host, &bad).is_err());
        }
        for bad in [
            format!("http://{host}/v.mp4"),
            format!("https://user@{host}/v.mp4"),
            format!("https://{host}:444/v.mp4"),
        ] {
            assert!(validate_media(host, &Url::parse(&bad)?).is_err());
        }
    }
    Ok(())
}

#[test]
fn alternate_identities() -> Test {
    for (input, id) in [
        ("saint.to/embed/Ab", "turbo.cr://Ab"),
        ("turbovid.cr/d/Ab%2F=", "turbo.cr://Ab%2F="),
        (
            "saint2.cr/api/download.php?file=Ab+%2F=",
            "turbo.cr://Ab+%2F=",
        ),
        ("yourupload.com/download?file=987", "yourupload.com://987"),
        ("redtube.cn.com/1234", "redtube.com://1234"),
        ("yourporn.sexy/watch/34/test", "youporn.com://34"),
        (
            "tnaflix.com/embedding_player/embedding_feed.php?viewkey=ab",
            "tnaflix.comab",
        ),
        ("beeg.com/000012345", "beeg.com://12345"),
        (
            "eporner.com/dload/Ab/720/33-720p-av1.mp4",
            "eporner.com://Ab",
        ),
        ("eporner.com/hd-porn/Ab/title", "eporner.com://Ab"),
        ("pornhubpremium.org/shorties/ab", "pornhub.com://ab"),
        ("pornhub.com/embedgif/123", "pornhub.com://gif/123"),
        ("xhvid.com/movies/123/title.html", "xhamster.com://123"),
        ("openxh.com/xembed.php?video=xA", "xhamster.com://xA"),
        ("xhamster.com/en/shorts/title-xA", "xhamster.com://xA"),
        ("xhamster.desi/moments/name-xA", "xhamster.com://xA"),
    ] {
        let url = Url::parse(&format!("https://{input}"))?;
        assert_eq!(link_id(&url).as_deref(), Some(id), "{input}");
    }
    for bad in [
        "redtube.com/123",
        "pornhub.com/view_video.php?viewkey=xyz",
        "beeg.com/123",
        "xhamster.com/users/abc",
        "spankbang.com/abc/playlist/title",
        "eporner.com/embed/a/b/c",
        "streamable.com/a/b",
        "yourupload.com/download?file=Ab",
    ] {
        assert!(!is_file(&Url::parse(&format!("https://{bad}"))?), "{bad}");
    }
    Ok(())
}

#[test]
fn all_hosts_report_restrictions_before_extraction() -> Test {
    for Case(raw, _, _, _) in CASES {
        let url = Url::parse(&format!("https://{raw}"))?;
        for (status, body, error) in [
            (404, "", Error::Missing),
            (429, "", Error::Unavailable(300)),
            (200, "Video has been removed", Error::Missing),
            (403, "cf-chl-", Error::Captcha),
            (200, "geo-blocked-content", Error::GeoBlocked),
            (200, "video is private", Error::Private),
            (200, "account required", Error::Account),
        ] {
            let mut api = Mock::new(&[("", body)]);
            api.status = status;
            assert_eq!(
                File::open(&api, &url, &CancelToken::default()).err(),
                Some(error),
                "{raw} {body}"
            );
        }
    }
    Ok(())
}

#[test]
fn manifests_are_never_progressive() -> Test {
    for Case(raw, _, _, _) in CASES {
        let url = Url::parse(&format!("https://{raw}"))?;
        let steps: &[Step] = match site_host(&url) {
            Some("beeg.com") => &[(
                "",
                r#"{"file":{"hls_resources":{"fl_cdn_720":"only.m3u8"}}}"#,
            )],
            Some("bitchute.com") => &[
                ("", r#"{"video_name":"Clip"}"#),
                ("", r#"{"media_url":"https://seed.bitchute.com/only.m3u8"}"#),
            ],
            _ => &[("", r#"<source src="/only.mpd"><source src="/only.m3u8">"#)],
        };
        assert_eq!(
            File::open(&Mock::new(steps), &url, &CancelToken::default()).err(),
            Some(Error::Unsupported),
            "{raw}"
        );
    }
    Ok(())
}

#[test]
fn signed_server_and_stream_fallbacks() -> Test {
    for (raw, steps) in [
        (
            "https://eporner.com/video-abc/",
            [
                (
                    "/video-abc/",
                    "EP.video.player.vid='abc';EP.video.player.hash='00000001000000020000000300000023';",
                ),
                (
                    "/xhr/video/abc",
                    r#"{"sources":{"mp4":{"hd":{"src":"/hi.mp4","labelShort":"720p"}}}}"#,
                ),
            ],
        ),
        (
            "https://spankbang.com/abc/video/",
            [
                ("/abc/video/", r#"<div data-streamkey="K">"#),
                ("/api/videos/stream", r#"{"720p":["/hi.mp4"]}"#),
            ],
        ),
    ] {
        let file = File::open(
            &Mock::new(&steps),
            &Url::parse(raw)?,
            &CancelToken::default(),
        )?;
        assert_eq!(file.media.path(), "/hi.mp4");
    }
    Ok(())
}
