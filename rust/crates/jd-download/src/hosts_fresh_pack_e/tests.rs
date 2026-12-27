use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::Mutex,
    time::Duration,
};

const XT: &str = "s.xtremestream.xyz/player/index.php?data=0123456789abcdef0123456789abcdef";
const MOON: &str = "bysejikuar.com/download/123456789abc";
const PHOTO: &str = "photos.google.com/share/S/photo/P?key=K";
const FSHARE: &str = "mega.1280.com/file/ABC";
const CAT: &str = "filecat.net/f/Ab";
const URLS: &[&str] = &[
    "abyss.to/?v=X",
    XT,
    MOON,
    "cumcams.cc/video/4",
    "porncide.online/video/a/video/my-video",
    "i1.fastpic.ru/view/1/_pic.html",
    FSHARE,
    "filesmonsterdecrypted.com/dl/AB/free/2/code",
    "datoid.sk/XY/t",
    "anonymfile.com/Ab",
    "www.chip.de/downloads/App_123.html",
    "vimm.net/vault/1",
    "imagepond.net/videos/clip",
    PHOTO,
    CAT,
];

fn url(s: &str) -> Url {
    Url::parse(&format!("https://{s}")).unwrap()
}

fn response(status: u16, mime: &str, body: &str) -> Response {
    let reader: crate::probe::Body = Box::new(io::Cursor::new(body.as_bytes().to_vec()));
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .body(reader)
        .unwrap()
}
struct Mock(Mutex<VecDeque<Response>>);

impl Mock {
    fn new(bodies: &[&str]) -> Self {
        Self(Mutex::new(
            bodies
                .iter()
                .map(|b| {
                    response(
                        200,
                        if b.starts_with('{') {
                            "application/json"
                        } else {
                            "text/html"
                        },
                        b,
                    )
                })
                .collect(),
        ))
    }
    fn reply(&self) -> io::Result<Response> {
        self.0
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))
    }
    fn add(&self, r: Response) {
        self.0.lock().unwrap().push_back(r);
    }
    fn done(&self) {
        assert!(self.0.lock().unwrap().is_empty());
    }
}

impl Api for Mock {
    fn get(&self, u: &Url, h: &HeaderMap, _: Option<HeaderValue>) -> io::Result<Response> {
        assert_eq!(u.scheme(), "https");
        match u.path() {
            "/app" => {
                assert_eq!(h["x-url"], format!("https://{CAT}"));
                let mut r = self.reply()?;
                r.headers_mut().insert(
                    header::SET_COOKIE,
                    HeaderValue::from_static("PHPSESSID=ok; Path=/"),
                );
                Ok(r)
            }
            "/api/video/4" => {
                assert_eq!(u.query(), Some("token=a%2Bb"));
                self.reply()
            }
            "/v1/get-file-details" => {
                assert_eq!(u.query(), Some("url=http%3A%2F%2Fdatoid.cz%2FXY%2Ft"));
                self.reply()
            }
            "/detail/popup-download" => {
                assert_eq!(h["x-requested-with"], "XMLHttpRequest");
                self.reply()
            }
            _ => self.reply(),
        }
    }
    fn post(
        &self,
        u: &Url,
        h: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        match u.path() {
            "/dwnldreq" => {
                assert_eq!(cookie.unwrap(), "PHPSESSID=ok");
                assert_eq!(
                    serde_json::from_str::<Value>(&body).unwrap(),
                    json!({"id":null,"file_uid":"Ab","captcha_token":null})
                );
            }
            "/download/get" => {
                assert_eq!(h["x-requested-with"], "XMLHttpRequest");
                assert_eq!(body, "csrf=a%2Bb");
            }
            "/generateLinkForPlayer" => {
                assert_eq!(u.query(), Some("folder=a&xtremestream=s&token=x"));
                assert_eq!(
                    serde_json::from_str::<Value>(&body).unwrap(),
                    json!({"folder":"a","xtremestream":"s"})
                );
            }
            "/api/videos/123456789abc/downloads/countdown" => assert_eq!(body, "{}"),
            "/api/videos/123456789abc/downloads/authorize" => assert_eq!(
                serde_json::from_str::<Value>(&body).unwrap(),
                json!({"quality":"720p","countdown_token":"t"})
            ),
            "/_/PhotosUi/data/batchexecute" => {
                assert_eq!(h["origin"], "https://photos.google.com");
                assert!(body.contains("pLFTfd"));
            }
            _ => assert!(u.path().starts_with("/dl/")),
        }
        self.reply()
    }
    fn pause(&self, _: Duration) {}
}

fn resolve(s: &str, bodies: &[&str]) -> Result<File, Error> {
    let api = Mock::new(bodies);
    let result = File::resolve_with(&api, &url(s), &CancelToken::default());
    api.done();
    result
}

fn checked(s: &str, bodies: &[&str], name: &str, bytes: Option<u64>) {
    let api = Mock::new(bodies);
    let (item, _, _) = inspect(&api, &url(s), &CancelToken::default(), false).unwrap();
    assert_eq!((item.name.as_str(), item.size), (name, bytes));
    api.done();
}

fn media(s: &str, bodies: &[&str], expected: &str) -> File {
    let file = resolve(s, bodies).unwrap();
    assert_eq!(file.media, url(expected));
    assert_ne!(file.name(), "");
    assert_ne!(file.id(), "");
    assert_eq!(file.max_chunks(0), 1);
    let api = Mock::new(&[]);
    api.add(response(206, "application/octet-stream", "data"));
    let mut body = file.fetch(&api, &HeaderMap::new()).unwrap().into_body();
    let mut content = String::new();
    body.read_to_string(&mut content).unwrap();
    assert_eq!(content, "data");
    api.add(response(200, "text/html", "<html>denied</html>"));
    assert!(file.fetch(&api, &HeaderMap::new()).is_err());
    let mut redirect = response(302, "text/html", "");
    redirect.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_static("https://attacker.invalid/"),
    );
    api.add(redirect);
    let e = file.fetch(&api, &HeaderMap::new()).err().unwrap();
    assert_eq!(
        e.get_ref().unwrap().downcast_ref::<Error>(),
        Some(&Error::Invalid)
    );
    api.done();
    file
}

#[test]
fn domains_and_aliases() {
    let mut seen = HashSet::new();
    for &d in ALL_DOMAINS {
        assert!(seen.insert(d));
        assert_eq!(d, d.to_ascii_lowercase());
        assert!(!crate::providers::is_media_site(d), "{d}");
        assert_eq!(
            crate::providers::host_provider(d),
            Some(crate::collection::ProviderKind::Hosts),
            "{d}"
        );
        assert!(crate::xfs::site_of_host(d).is_none(), "{d}");
    }
    for &s in URLS {
        let u = url(s);
        assert!(is_file(&u), "{s}");
        let host = site_host(&u).unwrap();
        assert_eq!(link_id(&u), link_id(&canonical(&u).unwrap()));
        let mut fake = u.clone();
        fake.set_host(Some(&format!("{}.evil.invalid", u.host_str().unwrap())))
            .unwrap();
        assert!(!is_file(&fake));
        assert_eq!(check_media(host, &fake), Err(Error::Invalid));
        fake = u.clone();
        fake.set_username("user").unwrap();
        assert!(!is_file(&fake));
        assert_eq!(check_media(host, &fake), Err(Error::Invalid));
        fake = u.clone();
        fake.set_scheme("http").unwrap();
        assert_eq!(canonical(&fake), canonical(&u));
        assert_eq!(check_media(host, &fake), Err(Error::Invalid));
    }
    for (input, id) in [
        ("abysscdn.com/?v=Clip_1", "playhydrax://Clip_1"),
        ("filemoon.sx/d/123456789abc", "filemoon.sx://123456789abc"),
        ("pornoid.sk/AB", "pornoid.cz://AB"),
        ("filecat.net/f/F_2", "F_2"),
        ("anonfiles.me/Ab", "filefa.st://Ab"),
        (
            "download.chip.asia/en/App_1.html",
            "chip.eu://application/1",
        ),
        (
            "vimm.net/vault/1",
            "vimm_net://1/media_id/null/format_id/null",
        ),
    ] {
        assert_eq!(link_id(&url(input)).as_deref(), Some(id));
    }
    assert_eq!(canonical(&url(FSHARE)), Some(url("fshare.vn/file/ABC")));
    assert_eq!(
        canonical(&url(URLS[12])),
        Some(url("www.imagepond.net/i/clip"))
    );
    for bad in [
        "avxhm.se/login/",
        "avxhm.se/f/abc",
        "xtremestream.co/player/index.php?data=abc",
        "byse.sx/d/abc",
        "photos.google.com/share/abc/photo/xyz",
        "filecat.net/f/",
        "imagepond.net/i/a/download",
        "evil.fastpic.org/view/a.html",
    ] {
        assert!(!is_file(&url(bad)), "{bad}");
    }
    assert_eq!(resolve("avxhm.se/f/abc", &[]).err(), Some(Error::Invalid));
}

#[test]
fn status_and_cancellation() {
    for &s in URLS {
        for (status, b, e) in [
            (404, "", Error::Missing),
            (403, "", Error::Private),
            (401, "", Error::Account),
            (429, "", Error::RateLimited(300)),
            (403, "cf-turnstile", Error::Captcha),
        ] {
            let api = Mock::new(&[]);
            api.add(response(status, "text/html", b));
            assert_eq!(
                File::resolve_with(&api, &url(s), &CancelToken::default()).err(),
                Some(e),
                "{s}"
            );
        }
        let token = CancelToken::default();
        token.cancel();
        assert_eq!(
            File::resolve_with(&Mock::new(&[]), &url(s), &token).err(),
            Some(Error::Cancelled)
        );
    }
}

#[test]
fn video_players() {
    let xt = &format!("infoTitle: \"Clip\";{}", " ".repeat(101));
    checked(XT, &[xt], "Clip.mp4", None);
    media(
        XT,
        &[
            xt,
            r#"folder:"a",xtremestream:"s",token=x&"#,
            r#"{"link":"https://s.xtremestream.co/video"}"#,
        ],
        "s.xtremestream.co/video",
    );
    let details = r#"{"title":"Demo"}"#;
    let list = r#"{"countdown_seconds":2,"options":[{"quality":"720p","size_bytes":12},{"quality":"360p","size_bytes":3}]}"#;
    checked(MOON, &[details, list], "Demo.mp4", Some(12));
    let f = media(
        MOON,
        &[
            details,
            list,
            r#"{"countdown_token":"t"}"#,
            r#"{"token":"final"}"#,
        ],
        "bysejikuar.com/api/videos/stream/final",
    );
    assert_eq!(f.max_chunks(999), MAX_CHUNKS);
    assert_eq!(
        resolve(MOON, &[details, r#"{"options":[]}"#]).err(),
        Some(Error::Unavailable(300))
    );
    assert_eq!(
        resolve(
            MOON,
            &[
                details,
                r#"{"recaptcha_required":true,"options":[{"size_bytes":5}]}"#
            ]
        )
        .err(),
        Some(Error::Captcha)
    );
    let pc = r#"<div class="title">A &amp; B</div>var src_d="https://cdn.porncide.online/video""#;
    checked(URLS[4], &[pc], "A & B.mp4", None);
    media(URLS[4], &[pc], "cdn.porncide.online/video/0");
}

#[test]
fn unsupported_streams() {
    let envelope = STANDARD.encode(r#"{"md5_id":1,"user_id":1,"slug":"X","media":"opaque"}"#);
    let hydrax = &format!(r#"<title>Title</title>const datas = "{envelope}""#);
    checked(URLS[0], &[hydrax], "Title.mp4", None);
    assert_eq!(resolve(URLS[0], &[hydrax]).err(), Some(Error::Unsupported));
    assert_eq!(
        resolve(URLS[0], &["No playable sources found"]).err(),
        Some(Error::Missing)
    );
    let cams = r#"<title>One</title><i id="play_button" data-token="a+b">"#;
    checked(URLS[3], &[cams], "One.mp4", None);
    assert_eq!(
        resolve(
            URLS[3],
            &[cams, "<source src=\"https://cumcams.cc/video.m3u8\">"]
        )
        .err(),
        Some(Error::Unsupported)
    );
    assert_eq!(
        resolve(URLS[3], &[r#"data-dmca="1""#]).err(),
        Some(Error::Missing)
    );
    assert_eq!(
        resolve(URLS[3], &[cams, "video-unavailable"]).err(),
        Some(Error::Unavailable(300))
    );
}

#[test]
fn api_metadata_and_free() {
    let cat = r#"{"name":"A.zip","size":12}"#;
    checked(CAT, &[cat], "A.zip", Some(12));
    media(
        CAT,
        &[cat, "{}", r#"{"wait_sec":0,"link":"cdn.filecat.net/file"}"#],
        "cdn.filecat.net/file",
    );
    assert_eq!(
        resolve(
            CAT,
            &[
                cat,
                "{}",
                r#"{"wait_sec":0,"link":"filecat.net.invalid/file"}"#
            ]
        )
        .err(),
        Some(Error::Invalid)
    );
    let f = media(
        CAT,
        &[
            cat,
            "{}",
            r#"{"wait_sec":1,"link":"https://cdn.filecat.net/file"}"#,
        ],
        "cdn.filecat.net/file",
    );
    assert_eq!(f.size(), Some(12));
    assert_eq!(
        resolve(CAT, &[r#"{"premonly":true}"#]).err(),
        Some(Error::Account)
    );
    for (body, e) in [
        (r#"{"captcha_needed":true}"#, Error::Captcha),
        (
            r#"{"reject_reason":"ip_daily_downloads_limit"}"#,
            Error::RateLimited(900),
        ),
        (r#"{"wait_sec":999}"#, Error::Unavailable(999)),
    ] {
        assert_eq!(resolve(CAT, &[cat, "{}", body]).err(), Some(e));
    }
    let data = r#"{"files":[{"filename":"File","filesize_bytes":20}]}"#;
    checked(URLS[8], &[data], "File", Some(20));
    media(
        URLS[8],
        &[
            data,
            r#"<a class="btn detail-download" href="/f/XY">"#,
            "ok",
            "{}",
            r#"{"download_link":"https://d.datoid.cz/X"}"#,
        ],
        "d.datoid.cz/X",
    );
    assert_eq!(
        resolve(URLS[8], &[r#"{"error":"File is password protected"}"#]).err(),
        Some(Error::Password)
    );
    for s in [URLS[9], "anonfilesnew.com/Ab"] {
        checked(
            s,
            &[r#"{"data":{"file":{"metadata":{"name":"Demo","size":{"bytes":"12"}}}}}"#],
            "Demo",
            Some(12),
        );
    }
    media(
        URLS[9],
        &[r#"<a href="https://cdn.filefa.st/A" download="Demo">"#],
        "cdn.filefa.st/A",
    );
    assert_eq!(
        resolve("anonymfile.com/about", &[]).err(),
        Some(Error::Missing)
    );
}

#[test]
fn timed_forms() {
    let b = r#"<title>Fshare - File</title><div>2 KB</div><form action="/download/get"><input name="csrf" value="a+b"></form>"#;
    checked(FSHARE, &["ok", "ok", b], "File", Some(2048));
    let f = media(
        FSHARE,
        &[
            "ok",
            "ok",
            b,
            r#"{"wait_time":"2","url":"https://d.fshare.vn/get"}"#,
        ],
        "d.fshare.vn/get",
    );
    assert!(!f.resumable());
    assert_eq!(
        resolve(FSHARE, &["ok", "ok", b, r#"{"policydowload":true}"#]).err(),
        Some(Error::Account)
    );
    let page = r#"<span class="filename">A.zip</span><span class="size">12 B</span><span id='sec'>1</span>get_link('/dl/get')"#;
    checked(URLS[7], &[page], "A.zip", Some(12));
    let link = r#"{"url":"https://dl.filesmonster.com/file"}"#;
    media(URLS[7], &[page, link], "dl.filesmonster.com/file");
    media(
        "filesmonster.com/download.php?id=AB",
        &[
            r#""/dl/start""#,
            "'/dl/rft/list'",
            r#"[{"dlcode":"code","name":"A.zip","size":12}]"#,
            page,
            link,
        ],
        "dl.filesmonster.com/file",
    );
    assert_eq!(
        resolve(URLS[7], &["Next free download will be available in 5 min"]).err(),
        Some(Error::RateLimited(300))
    );
}

#[test]
fn images_and_vault() {
    let fast = r#"<a href="/next">Continue to image</a>"#;
    let image =
        r#"<span>нажмите для увеличения</span><img src="https://i1.fastpic.org/big/abc.png">"#;
    checked(URLS[5], &[fast, image], "abc.png", None);
    media(URLS[5], &[fast, image], "i1.fastpic.org/big/abc.png");
    let pond = r#"<meta property="og:title" content="A.png">20×30</span><span>1 KB</span><a href="/i/XYZ/download">"#;
    checked(URLS[12], &[pond], "A.png", Some(1024));
    media(URLS[12], &[pond], "www.imagepond.net/i/XYZ/download");
    assert_eq!(
        resolve(URLS[12], &[">Private Content<"]).err(),
        Some(Error::Private)
    );
    let vault = r#"<form action="//dl1.vimm.net/"><input name="mediaId" value="23">"#;
    checked(URLS[11], &[vault], "1.7z", None);
    assert!(!media(URLS[11], &[vault], "dl1.vimm.net/?mediaId=23").resumable());
    let photo = r#""https://lh3.googleusercontent.com/pw/item" data-width="42" data-height="24""#;
    checked(PHOTO, &[photo], "P.jpg", None);
    media(
        PHOTO,
        &[photo],
        "lh3.googleusercontent.com/pw/item=w42-h24-no?authuser=0",
    );
    assert!(
        !media(
            PHOTO,
            &[
                r#"data-isvideo="true""#,
                r#"\"https://video-downloads.googleusercontent.com/demo\""#
            ],
            "video-downloads.googleusercontent.com/demo"
        )
        .resumable()
    );
    assert_eq!(
        resolve(
            PHOTO,
            &[r#"data-url="https://lh3.googleusercontent.com.invalid/path""#]
        )
        .err(),
        Some(Error::Invalid)
    );
}

#[test]
fn chip_endpoints() {
    let wrapper=STANDARD.encode("https%3A%2F%2Fx.chip.de%2Fintern%2Fdl%2F%3Furl%3Dhttps%253A%252F%252Fwww.chip.de%252Fdownloads%252Fgetfile%252Ftest%253Fdeliver%253Dweb%26a017%3Dchip");
    let b = format!(
        r#"<meta property="og:title" content="App"><meta itemprop="fileSize" content="42">"{wrapper}""#
    );
    checked(URLS[10], &[&b], "App_123", Some(42));
    media(
        URLS[10],
        &[
            &b,
            r"{&quot;downloadUrl&quot;:&quot;https:\/\/securedl.chip.de\/bin&quot;}",
        ],
        "securedl.chip.de/bin",
    );
    media(
        "chip.de/video/Clip_1.html",
        &[r#"{"contentUrl":"https://cdn.chip.de/v.mp4"}"#],
        "cdn.chip.de/v.mp4",
    );
    media(
        "download.chip.eu/en/App_12.html",
        &[
            r#"class="downloadnow_button" "/en/download_getfile_123""#,
            r#"If not, please click <a href="https://dl.chip.eu/file">"#,
        ],
        "dl.chip.eu/file",
    );
}

#[test]
fn media_prefix_preserved_and_disguised_html_rejected() {
    let html = response(
        200,
        "application/octet-stream",
        "  <!doctype html><title>Expired</title>",
    );
    assert_eq!(
        media_response("filecat.net", html).err(),
        Some(Error::Invalid)
    );
    let bytes = "abc".repeat(512);
    let mut result = media_response(
        "filecat.net",
        response(200, "application/octet-stream", &bytes),
    )
    .unwrap()
    .into_body();
    let mut actual = String::new();
    result.read_to_string(&mut actual).unwrap();
    assert_eq!(actual, bytes);
}
