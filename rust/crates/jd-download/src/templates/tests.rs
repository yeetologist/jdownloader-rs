use super::*;
use std::{collections::VecDeque, io::Read, sync::Mutex};

struct Mock(Mutex<VecDeque<(String, String)>>);

impl Mock {
    fn new(steps: Vec<(&str, &str)>) -> Self {
        Self(Mutex::new(
            steps
                .into_iter()
                .map(|(path, text)| (path.into(), text.into()))
                .collect(),
        ))
    }

    fn resolve(&self, raw: &str) -> Result<File, Error> {
        File::resolve_with(self, &Url::parse(raw).unwrap(), &CancelToken::default())
    }

    fn bytes(&self, file: &File) -> String {
        let mut body = String::new();
        file.fetch(self, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_string(&mut body)
            .unwrap();
        assert!(self.0.lock().unwrap().is_empty());
        body
    }
}

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

impl Api for Mock {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        _cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let (expected, text) = self.0.lock().unwrap().pop_front().unwrap();
        assert_eq!(url.as_str(), expected);
        if url.path().starts_with("/api/v3/") {
            let key = if url.host_str() == Some("video.fc2.com") {
                "x-fc2-video-access-token"
            } else {
                "x-laxd-video-access-token"
            };
            assert_eq!(headers[key], TOKEN);
        } else {
            assert!(!headers.contains_key("x-fc2-video-access-token"));
            assert!(!headers.contains_key("x-laxd-video-access-token"));
        }
        let mime = if text == "bytes" {
            "application/octet-stream"
        } else if text.starts_with('{') {
            "application/json"
        } else {
            "text/html"
        };
        Ok(http::Response::builder()
            .header(header::CONTENT_TYPE, mime)
            .body(Box::new(io::Cursor::new(text)) as crate::probe::Body)
            .unwrap())
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        assert_eq!(body, "imgContinue=Continue+to+image+...+");
        self.get(url, headers, cookie)
    }
}

#[test]
fn paste_metadata_and_utf8_downloads() {
    let api = Mock::new(vec![(
        "https://anotepad.com/notes/abc",
        r#"<span class="note_title">One &amp; Two</span><div class="plaintext">café</div>"#,
    )]);
    let file = api.resolve("http://www.anotepad.com/notes/abc").unwrap();
    assert_eq!(file.name(), "One & Two.txt");
    assert_eq!(file.size(), Some(5));
    assert_eq!(api.bytes(&file), "café");

    let api = Mock::new(vec![(
        "https://paste2.org/Ab",
        r#"<ol class="highlight code"><li id='line-1'><div>One</div></li><li id='line-2'><div>Two</div></li></ol>"#,
    )]);
    let file = api.resolve("https://paste2.org/Ab").unwrap();
    assert_eq!(file.name(), "Ab.txt");
    assert_eq!(api.bytes(&file), "One\r\nTwo");

    let api = Mock::new(vec![
        (
            "https://pastebin.com/Ab",
            "<a href='/report/Ab'>Report</a><h1>Example</h1><textarea>bytes</textarea>",
        ),
        ("https://pastebin.com/dl/Ab", "bytes"),
    ]);
    let file = api.resolve("https://pastebin.com/raw.php?i=Ab").unwrap();
    assert_eq!(file.name(), "Example.txt");
    assert_eq!(api.bytes(&file), "bytes");
}

#[test]
fn video_aliases_and_high_quality() {
    for domain in ALL_DOMAINS {
        let (host, path) = match *domain {
            "xnxx.com" | "xnxx.cc" => ("www.xnxx.com", "video-ab/title"),
            "xnxx.gold" => ("xnxx.gold", "video-ab/title"),
            d if d.starts_with("xvideo") || matches!(d, "haysex.biz" | "xvv1deos.com") => {
                ("www.xvideos.com", "video.ab/title")
            }
            _ => continue,
        };
        let page = format!("https://{host}/{path}");
        let media = format!("https://{host}/clip.mp4");
        let api = Mock::new(vec![
            (
                &page,
                r#""video_title_ori":"Example";html5player.setVideoUrlLow('/low');html5player.setVideoUrlHigh('/clip.mp4')"#,
            ),
            (&media, "bytes"),
        ]);
        let raw = format!("https://{domain}/{path}");
        let file = api.resolve(&raw).unwrap();
        assert_eq!(
            link_id(&Url::parse(&raw).unwrap()),
            Some(format!("{}://ab", host.trim_start_matches("www.")))
        );
        assert_eq!(file.name(), "ab_Example.mp4");
        assert_eq!(api.bytes(&file), "bytes");
    }
}

#[test]
fn player_token_playlist_and_quality() {
    for alias in [
        "video.fc2.com",
        "xiaojiadianvideo.asia",
        "jinniumovie.be",
        "video.laxd.com",
    ] {
        let host = if alias == "video.laxd.com" {
            alias
        } else {
            "video.fc2.com"
        };
        let page = format!("https://{host}/en/a/content/abc");
        let player = format!("https://{host}/api/v3/videoplayer/abc?{TOKEN}=1&tk=&fs=0");
        let list = format!("https://{host}/api/v3/videoplaylist/abc?sh=1&fs=0");
        let media = format!("https://{host}/high.mp4");
        let api = Mock::new(vec![
            (&page, &format!("'ae', '{TOKEN}'")),
            (&player, r#"{"title":"A clip","owner":{"name":"Test"}}"#),
            (
                &list,
                r#"{"playlist":{"nq":"/low.mp4","hq":"/high.mp4","sample":"/sample"}}"#,
            ),
            (&media, "bytes"),
        ]);
        let file = api
            .resolve(&format!("https://{alias}/en/a/content/abc"))
            .unwrap();
        assert_eq!(file.name(), "Test_A_clip.mp4");
        assert_eq!(file.max_chunks(8), 4);
        assert_eq!(api.bytes(&file), "bytes");
    }
}

#[test]
fn images_interstitial_and_official_fallback() {
    for host in [
        "imgdrive.net",
        "imgadult.com",
        "imgwallet.com",
        "imgtaxi.com",
        "acidimg.cc",
    ] {
        let page = format!("https://{host}/img-123.html");
        let official = format!("https://{host}/dlimg.php?id=123");
        let fallback = format!("https://cdn.{host}/big/image.jpg");
        let api = Mock::new(vec![
            (&page, "imgContinue"),
            (
                &page,
                &format!(r#"<title>test.jpg | Images</title><img src="{fallback}">"#),
            ),
            (&official, "<html>Error</html>"),
            (&fallback, "bytes"),
        ]);
        let file = api.resolve(&official).unwrap();
        assert_eq!(file.name(), "123_test.jpg");
        assert_eq!(api.bytes(&file), "bytes");
    }
}

#[test]
fn invalid_authorities_restrictions_and_streams() {
    for raw in [
        "https://user@pastebin.com/Ab",
        "https://paste2.org:345/Ab",
        "https://imgdrive.net.example/img-ab.html",
        "https://xnxx.gold/embedframe/12",
        "https://video.laxd.com/content/ab",
    ] {
        assert!(!is_file(&Url::parse(raw).unwrap()));
    }
    let page = "https://www.xvideos.com/video123/title";
    for (body, error) in [
        ("setVideoUrlHigh('https://evil.test/f.mp4')", Error::Invalid),
        ("private video", Error::Private),
        ("cf-turnstile", Error::Captcha),
    ] {
        let api = Mock::new(vec![(page, body)]);
        assert_eq!(api.resolve(page).err(), Some(error));
    }
    let api = Mock::new(vec![(page, "setVideoHLS('/master.m3u8')")]);
    let file = api.resolve(page).unwrap();
    assert!(file.is_hls());
    assert!(file.fetch(&api, &HeaderMap::new()).is_err());
}

#[test]
fn domain_registry_and_canonical_forms() {
    for domain in ALL_DOMAINS {
        assert_eq!(
            crate::providers::host_provider(domain),
            Some(crate::collection::ProviderKind::Templates),
            "{domain}"
        );
    }
    for (raw, id, expected) in [
        (
            "https://video.fc2.com/a/flv2.swf?i=Ab_1",
            "video.fc2.com://Ab_1",
            "https://video.fc2.com/a/content/Ab_1",
        ),
        (
            "https://imgdrive.net/dlimg.php?id=abc",
            "imgdrive.net://abc",
            "https://imgdrive.net/img-abc.html",
        ),
        (
            "https://www.pastebin.com/download.php?i=Ab2",
            "pastebin.com://Ab2",
            "https://pastebin.com/Ab2",
        ),
        (
            "https://haysex.biz/video.abc/title",
            "xvideos.com://abc",
            "https://www.xvideos.com/video.abc/title",
        ),
        (
            "https://xnxx.cc/embedframe/123",
            "xnxx.com://123",
            "https://www.xnxx.com/embedframe/123",
        ),
    ] {
        let url = Url::parse(raw).unwrap();
        assert_eq!(link_id(&url).as_deref(), Some(id));
        assert_eq!(canonical(&url).unwrap().as_str(), expected);
    }
}
