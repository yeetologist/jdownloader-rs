use super::*;
use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    sync::Mutex,
    time::Duration,
};

const CASES: &str = include_str!("../../../../fixtures/hosts_fresh_files/urls.tsv");

fn url(index: usize) -> Url {
    Url::parse(
        CASES
            .lines()
            .nth(index)
            .unwrap()
            .split('\t')
            .nth(1)
            .unwrap(),
    )
    .unwrap()
}

#[derive(Default)]
struct Mock {
    replies: Mutex<VecDeque<Response>>,
    requests: Mutex<Vec<(Url, String)>>,
    elapsed: Mutex<Duration>,
}

fn response(status: u16, mime: &str, body: &str) -> Response {
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .body(Box::new(io::Cursor::new(body.as_bytes().to_vec())) as crate::probe::Body)
        .unwrap()
}

impl Mock {
    fn new(bodies: &[&str]) -> Self {
        let api = Self::default();
        for b in bodies {
            api.push(response(200, "text/html", b));
        }
        api
    }
    fn push(&self, r: Response) {
        self.replies.lock().unwrap().push_back(r);
    }
    fn serve(&self, url: &Url, body: String) -> io::Result<Response> {
        self.requests.lock().unwrap().push((url.clone(), body));
        self.replies
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| io::Error::other("unexpected request"))
    }
    fn resolve(&self, i: usize) -> Result<File, Error> {
        File::resolve_with(self, &url(i), &CancelToken::default(), None)
    }
    fn checked(&self, i: usize) -> Result<Info, Error> {
        Ok(
            inspect(self, &url(i), &CancelToken::default(), false, None)?
                .0
                .info,
        )
    }
}

impl Api for Mock {
    fn get(&self, url: &Url, h: &HeaderMap, cookie: Option<HeaderValue>) -> io::Result<Response> {
        match url.path() {
            "/drive/v1/share/file_info" => {
                assert_eq!(
                    url.query(),
                    Some("share_id=sh&file_id=a_B-1&pass_code_token=a%2Bb")
                );
                assert_eq!(h["x-captcha-token"], "session");
            }
            "/drive/v1/share" => assert_eq!(url.query(), Some("limit=1&share_id=sh")),
            "/main/acceptterms/" => assert_eq!(url.query(), Some("s=123&ajax=1")),
            "/downloadbutton.php" => assert_eq!(h["x-requested-with"], "XMLHttpRequest"),
            "/d/QQ==" => assert!(cookie.unwrap().to_str().unwrap().contains("noadvtday=0")),
            _ => {}
        }
        self.serve(url, String::new())
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        match url.path() {
            "/api/stream" => assert_eq!(
                serde_json::from_str::<Value>(&body).unwrap(),
                json!({"device":"web","filecode":"abcdefgh1234"})
            ),
            "/api/videos/A7/resolve" => assert_eq!(body, r#"{"blob":"blob"}"#),
            "/v1/shield/captcha/init" => {
                let data: Value = serde_json::from_str(&body).unwrap();
                assert_eq!(data["device_id"], h["x-device-id"].to_str().unwrap());
                assert_eq!(data["meta"]["captcha_sign"].as_str().unwrap().len(), 34);
            }
            "/libs/otf/checks.otf.php" => assert_eq!(body, "w=waitingtime"),
            "/libs/otf/mirrors.otf.php" => {
                assert_eq!(body, "submit=submit&action=getdownloadmirrors&fid=123");
                assert_eq!(h["x-mod-sbb-ctype"], "xhr");
            }
            "/file/free_dl" => {
                assert_eq!(
                    body,
                    "file_id=abc&g-recaptcha-response=test%2Btoken&csrf_tester=xyz"
                );
                assert!(
                    cookie
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .contains("last_file_code=abc")
                );
            }
            "/a~1/my.html" => assert_eq!(
                body,
                "Token=91BAFDE0AC29F7D57C4A3855E1DDDBBA187A70DDB7B8CEF56D55337DA348C663"
            ),
            "/terms" => assert!(body.contains("h=1234567890new&t=42"), "{body}"),
            "/download1.php" => assert_eq!(body, "s=a%2Bb"),
            "/abc" => assert!(body.starts_with("free=Slow+download&hash=abc")),
            _ => {}
        }
        self.serve(url, body)
    }
    fn pause(&self, d: Duration) {
        *self.elapsed.lock().unwrap() += d;
    }
}

#[test]
fn identities_and_domains() {
    assert_eq!(
        ALL_DOMAINS.len(),
        ALL_DOMAINS.iter().collect::<HashSet<_>>().len()
    );
    for &d in ALL_DOMAINS {
        assert_eq!(d, d.to_ascii_lowercase());
        assert!(!crate::providers::is_media_site(d));
        assert_eq!(
            crate::providers::host_provider(d),
            Some(crate::collection::ProviderKind::Hosts)
        );
    }
    for (i, row) in CASES.lines().enumerate() {
        let cols: Vec<_> = row.split('\t').collect();
        let input = url(i);
        assert_eq!(site_host(&input), Some(cols[2]));
        assert_eq!(link_id(&input).as_deref(), Some(cols[3]));
        let normalized = canonical(&input).unwrap();
        assert_eq!(normalized.scheme(), "https");
        assert_eq!(canonical(&normalized).as_ref(), Some(&normalized));
        assert_eq!(link_id(&normalized), link_id(&input));
        let mut bad = input;
        bad.set_host(Some(&format!("{}.evil.example", bad.host_str().unwrap())))
            .unwrap();
        assert!(!is_file(&bad));
        assert!(check_media(cols[2], &bad).is_err());
    }
    for bad in [
        "mountfile.net/d/abc",
        "upstore.net/premium",
        "upfile.vn/register",
        "data.hu/get/12/a%20b",
        "chunkzer.com/f/bad",
        "u12.getuploader.com/a/download/1",
        "vidara.to/e/short",
        "mypikpak.com/s/x",
        "evil@firestream.to/e/abc",
        "firestream.to:123/e/abc",
        "androidfilehost.com/?fid=x",
    ] {
        assert!(
            !is_file(&Url::parse(&format!("https://{bad}")).unwrap()),
            "{bad}"
        );
    }
    for path in [
        "view-1/test.html",
        "member/view_1_test.html",
        "member/data3.php?user=a&name=b",
        "member/download-12/a.html",
    ] {
        assert!(is_file(
            &Url::parse(&format!("https://file-upload.net/{path}")).unwrap()
        ));
    }
}

const PIK: &[&str] = &[
    "/s/pikcloud/app.js",
    "{xBase:c} = await import(`./conf.js`)",
    "algorithms:[{alg:`md5`,salt:`test`}],clientVersion:`1`,packageName:`web`",
    r#"{"captcha_token":"session","expires_in":3600}"#,
    r#"{"share_status":"OK","pass_code_token":"a+b"}"#,
    r#"{"file_info":{"name":"my.bin","size":"3","medias":[{"is_origin":true,"link":{"url":"https://dl.mypikpak.com/file"}}]}}"#,
];
const CHUNK: &str = r#"{"items":[{"status":"online","name":"my.bin","size":3}]}"#;
const STORE: &str = r#"<h2 style="margin:0">my.bin</h2><div class="comment">3 B</div><form method="post" action="/terms"><input name="hash" value="aB"><input name="s" value="123"><input name="h" value="1234567890old"><input type="submit" name="free" value="Slow download"></form>"#;
const GIG: &str = r#"<span class="filename">my.bin</span><span class="filesize">[3 B]</span><input name="csrf_tester" value="xyz"><script>window['a'] = (2+3)*4;</script>"#;
const MOUNT: &str = r#"<h2 style="margin:0">my.bin</h2><div class="comment">3 B</div>"#;
const DATA: &str = r#"{"link_info":{"https://data.hu/get/12/my.bin":{"status":"online","filename":"my.bin","filesize":"3 B"}}}"#;
const FAST: &str =
    r#"<h1 class="fb-dl__name">my.bin</h1><div class="fb-dl__meta"><span><b>3 B</b></span></div>"#;
const VID: &str = r#"{"title":"my","streaming_url":"https://cdn.vidara.to/main.m3u8"}"#;
const FIRE: &str = r#"<script id="video-data" type="application/json">{"video":{"originalName":"my.mkv","encodingStatus":"completed"}}</script><script id="token-blob" type="text/plain"> blob </script>"#;

fn pages(i: usize) -> &'static [&'static str] {
    match i {
        0 => PIK,
        1 => &[
            CHUNK,
            r#"{"wait":{"ticket":"t","ms":275}}"#,
            r#"{"url":"https://cdn.chunkzer.com/file","connections":3}"#,
        ],
        2 => &[
            STORE,
            "name=t]').val('42'); +'new'",
            r#"var sec = 2<form method="post" action="/final"><input value="Get download link"></form>"#,
            r#""https://d1.upstore.net/l/abc""#,
        ],
        3 => &[
            GIG,
            r#"{"id":"21","sp":"https://d.uploadgig.com/file?","q":"x=1","cd":"1"}"#,
        ],
        4 => &[MOUNT, r#""https://d2.mountfile.net/file""#],
        5 => &[
            r#"<b>Nome:</b>my.bin</span><b>Tamanho:</b>3 B</span><form method="post" action="/getdownload"></form>"#,
            r#"<a href="https://dl.file4go.net/file">Download</a>"#,
        ],
        6 => &[
            r#"<form method="post"><input name="q" value="age_confirmation"></form>"#,
            r#"<th>オリジナル</th> <td>my.bin</td><th>容量</th> <td>3 B</td><form name="agree" method="post"></form>"#,
            r#""https://dl1.getuploader.com/file""#,
        ],
        7 => &[DATA, r#""https://ddl1.data.hu/get/12/34/my.bin""#],
        8 => &[
            r#"<div class="downloadPageTableV2"><h1>my.bin (0.003 KB)</h1>"#,
            r#"{"Link":"https://dl.upfile.vn/file"}"#,
        ],
        9 => &[
            r#"<title>File-Upload.net - my.bin</title>3 B "/downloadbutton.php?name=my.bin""#,
            r#"<form method="post" action="https://s.file-upload.net/download1.php?id=12"><input name="s" value="a+b"></form>"#,
        ],
        10 => &[
            r#"<input id="filename" value="my.bin"><input name="file_size" id="file_size" value="3">"#,
            "ok",
            r#"{"mirrors":[{"url":"https:\/\/m1.androidfilehost.com\/missing"},{"url":"https://m2.androidfilehost.com/file"}]}"#,
        ],
        11 => &[FAST],
        12 => &[VID],
        _ => &[
            FIRE,
            r#"{"signedVideoUrl":"https://cdn.firestream.to/file"}"#,
        ],
    }
}

#[test]
fn check_every_host_without_starting_download() {
    let original = include_str!("../../../../fixtures/hosts_fresh_files/checks.txt");
    assert_eq!(original.lines().count(), 14);
    for (i, row) in original.lines().enumerate() {
        let steps = match i {
            0 => 6,
            6 => 2,
            _ => 1,
        };
        let api = Mock::new(&pages(i)[..steps]);
        let info = api.checked(i).unwrap();
        let class = CASES.lines().nth(i).unwrap().split('\t').next().unwrap();
        assert_eq!(
            row,
            format!(
                "{class} TRUE {} {}",
                info.name,
                info.size.unwrap_or_default()
            )
        );
        assert!(info.available);
        assert_eq!(info.name, if i >= 12 { "my.mp4" } else { "my.bin" }, "{i}");
        assert_eq!(info.size, (i < 12).then_some(3), "{i}");
        assert!(api.replies.lock().unwrap().is_empty());
        assert_eq!(*api.elapsed.lock().unwrap(), Duration::ZERO);
    }
}

#[test]
fn resolve_and_fetch_or_report_java_restriction() {
    for i in 0..14 {
        let api = Mock::new(pages(i));
        if i == 11 {
            assert_eq!(api.resolve(i).err(), Some(Error::Account));
            continue;
        }
        let file = File::resolve_with(
            &api,
            &url(i),
            &CancelToken::default(),
            (i == 3).then_some("test+token"),
        )
        .unwrap();
        assert_eq!(Some(file.id()), link_id(&url(i)).as_deref());
        assert_eq!(file.resumable(), !matches!(i, 2..=4 | 6 | 9 | 12));
        assert_eq!(
            file.max_chunks(20),
            match i {
                0 | 10 | 13 => MAX_CHUNKS.min(20),
                1 => 3,
                5 => 2,
                _ => 1,
            }
        );
        assert!(api.replies.lock().unwrap().is_empty(), "{i}");
        if i == 12 {
            assert!(file.is_hls());
            assert_eq!(file.current_url().unwrap().path(), "/main.m3u8");
            assert!(file.fetch(&api, &HeaderMap::new()).is_err());
            continue;
        }
        if i == 10 {
            api.push(response(404, "text/html", "missing"));
        }
        api.push(response(200, "application/octet-stream", "abc"));
        let mut bytes = Vec::new();
        file.fetch(&api, &HeaderMap::new())
            .unwrap()
            .into_body()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"abc");
        api.push(response(200, "text/html", "<html>expired</html>"));
        assert!(file.fetch(&api, &HeaderMap::new()).is_err());
        let mut redirect = response(302, "text/html", "");
        redirect.headers_mut().insert(
            header::LOCATION,
            HeaderValue::from_static("https://evil.example/file"),
        );
        api.push(redirect);
        assert!(file.fetch(&api, &HeaderMap::new()).is_err());
        let requests = api.requests.lock().unwrap();
        assert!(
            requests
                .iter()
                .all(|(u, _)| u.host_str() != Some("evil.example"))
        );
        match i {
            1 => assert!(requests[2].1.contains(r#""ticket":"t""#)),
            3 => assert_eq!(requests[2].0.query(), Some("id=1&x=1")),
            10 => assert_eq!(requests[4].0.host_str(), Some("m2.androidfilehost.com")),
            _ => {}
        }
        let elapsed = match i {
            1 => 275,
            2 => 14000,
            3 => 1001,
            6 => 6000,
            8 => 4004,
            _ => 0,
        };
        assert_eq!(*api.elapsed.lock().unwrap(), Duration::from_millis(elapsed));
    }
}

#[test]
fn offline_and_rate_limits_for_all_hosts() {
    for i in 0..14 {
        for (code, expected) in [
            (404, Error::Missing),
            (410, Error::Missing),
            (429, Error::RateLimited(300)),
            (503, Error::Unavailable(300)),
        ] {
            let api = Mock::default();
            api.push(response(code, "text/html", ""));
            assert_eq!(api.checked(i), Err(expected), "{i}");
        }
    }
}

#[test]
fn explicit_restrictions_and_timers() {
    let cases: &[(usize, &[&str], Error)] = &[
        (
            1,
            &[r#"{"error":{"code":"RATE_LIMITED","retryAfter":70}}"#],
            Error::RateLimited(70),
        ),
        (
            1,
            &[CHUNK, r#"{"wait":{"ticket":"abc","ms":120001}}"#],
            Error::Unavailable(121),
        ),
        (
            1,
            &[CHUNK, r#"{"error":{"code":"PASSWORD_REQUIRED"}}"#],
            Error::Password,
        ),
        (
            2,
            &["Please wait 2 minutes before downloading next file"],
            Error::RateLimited(180),
        ),
        (3, &[GIG], Error::Captcha),
        (4, &[MOUNT, "grecaptcha.render('x', {})"], Error::Captcha),
        (5, &["Arquivo Temporariamente Indisponivel"], Error::Missing),
        (
            6,
            &[r#"<form name="agree"><input name="password"></form>"#],
            Error::Password,
        ),
        (
            7,
            &[DATA, "<form id='captcha_form'></form>"],
            Error::Captcha,
        ),
        (
            7,
            &[DATA, "Az adott fájl már nem elérhető."],
            Error::Missing,
        ),
        (8, &["<div>no download</div>"], Error::Missing),
        (9, &["Datei existiert nicht"], Error::Missing),
        (10, &[pages(10)[0], "ok", "{}"], Error::Unavailable(300)),
        (11, &["Downloading is a Premium feature"], Error::Premium),
        (
            12,
            &[r#"{"title":"my","streaming_url":"https://vidara.to.evil.example/hls"}"#],
            Error::Invalid,
        ),
        (
            13,
            &[r#"<script id="video-data">{"video":{"encodingStatus":"pending"}}</script>"#],
            Error::Unavailable(300),
        ),
    ];
    for &(i, steps, expected) in cases {
        let api = Mock::new(steps);
        assert_eq!(api.resolve(i).err(), Some(expected), "{i}");
        assert_eq!(*api.elapsed.lock().unwrap(), Duration::ZERO);
    }
    let api = Mock::new(&PIK[..4]);
    api.push(response(
        200,
        "application/json",
        r#"{"share_status":"PASS_CODE_EMPTY"}"#,
    ));
    assert_eq!(api.resolve(0).err(), Some(Error::Password));
    for kind in ["v", "e"] {
        let video = Url::parse(&url(1).as_str().replace("/f/", &format!("/{kind}/"))).unwrap();
        assert!(is_file(&video));
        assert_eq!(
            File::resolve_with(&Mock::default(), &video, &CancelToken::default(), None).err(),
            Some(Error::Missing)
        );
    }
}

#[test]
fn preview_ranges_and_unsafe_destinations() {
    let api = Mock::new(PIK);
    let file = api.resolve(0).unwrap();
    for bounded in [false, true] {
        let mut r = response(206, "application/octet-stream", "ab");
        r.headers_mut().insert(
            header::CONTENT_RANGE,
            HeaderValue::from_static("bytes 0-1/3"),
        );
        api.push(r);
        let mut headers = HeaderMap::new();
        if bounded {
            headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-1"));
        }
        assert_eq!(file.fetch(&api, &headers).is_ok(), bounded);
    }
    for raw in [
        "http://firestream.to/file",
        "https://x@firestream.to/file",
        "https://firestream.to:123/file",
        "https://evilfirestream.to/file",
        "https://vidara.to/file",
    ] {
        let data = json!({"signedVideoUrl":raw}).to_string();
        assert_eq!(
            Mock::new(&[FIRE, &data]).resolve(13).err(),
            Some(Error::Invalid)
        );
    }
}

#[test]
fn cancellation_before_any_request() {
    let cancel = CancelToken::default();
    cancel.cancel();
    let api = Mock::default();
    for i in 0..14 {
        assert_eq!(
            File::resolve_with(&api, &url(i), &cancel, None).err(),
            Some(Error::Cancelled)
        );
    }
    assert!(api.requests.lock().unwrap().is_empty());
}

#[test]
fn every_supported_alias_uses_its_primary_identity() {
    let mut domains = HashSet::new();
    for (i, aliases) in [
        (0, &["mypikpak.com", "mypikpak.net", "pickpackapp.com"][..]),
        (1, &["chunkzer.com"]),
        (2, &["upstore.net", "upsto.re"]),
        (3, &["uploadgig.com"]),
        (4, &["mountfile.net"]),
        (5, &["file4go.net", "file4go.com"]),
        (7, &["data.hu"]),
        (8, &["upfile.vn"]),
        (9, &["file-upload.net"]),
        (10, &["androidfilehost.com"]),
        (11, &["fast2share.com", "f2s.im"]),
        (
            12,
            &[
                "vidara.to",
                "vidara.so",
                "vidaraa.cc",
                "streamix.so",
                "stmix.io",
                "oisauh.co",
                "vabiou.com",
                "czzbgnw.com",
                "gasobni.com",
            ],
        ),
        (13, &["firestream.to", "frstream.life"]),
    ] {
        for &alias in aliases {
            domains.insert(alias);
            let mut input = url(i);
            input.set_host(Some(&format!("www.{alias}"))).unwrap();
            assert_eq!(canonical(&input), canonical(&url(i)));
            assert_eq!(link_id(&input), link_id(&url(i)));
        }
    }
    domains.extend(["uploader.jp", "getuploader.com"]);
    assert_eq!(domains, ALL_DOMAINS.iter().copied().collect());
    assert_eq!(site_host(&url(6)), Some("uploader.jp"));
    for dead in ["stmix.io", "streamix.so"] {
        assert!(!links::allowed("vidara.to", dead));
    }
}

#[test]
fn challenges_stop_before_submitting_untrusted_forms() {
    let jp = r#"<form name="agree" method="post" action="https://evil.example/"><div class="g-recaptcha"></div></form>"#;
    let api = Mock::new(&[jp]);
    assert_eq!(api.resolve(6).err(), Some(Error::Captcha));
    let api = Mock::new(&[jp]);
    assert_eq!(
        File::resolve_with(&api, &url(6), &CancelToken::default(), Some("test")).err(),
        Some(Error::Invalid)
    );
    assert_eq!(api.requests.lock().unwrap().len(), 1);
    let api = Mock::new(&[MOUNT, "<div class='h-captcha'></div>var sec = 9999999"]);
    assert_eq!(
        File::resolve_with(&api, &url(4), &CancelToken::default(), Some("test")).err(),
        Some(Error::Unavailable(9_999_999))
    );
    assert_eq!(*api.elapsed.lock().unwrap(), Duration::ZERO);
}

#[test]
fn video_fallback_and_lightbox() {
    let api = Mock::new(&[
        r#"{"title":"!!!","streaming_url":"https://cdn.vidara.to/index.m3u8"}"#,
        "<title>Watch Video &amp; more</title>",
    ]);
    assert_eq!(api.resolve(12).unwrap().name(), "Video & more.mp4");
    let api = Mock::new(&[
        r#"<h1>Bildeigenschaften von "file.jpg"</h1><b>Größe:</b> 3 Kbyte<center>
<a href="https://img.file-upload.net/file.jpg" rel="lightbox">"#,
    ]);
    let input = Url::parse("https://file-upload.net/view-12/file.jpg.html").unwrap();
    let file = File::resolve_with(&api, &input, &CancelToken::default(), None).unwrap();
    assert_eq!(file.size(), Some(3072));
    assert_eq!(file.name(), "file.jpg");
    assert_eq!(file.current_url().unwrap().path(), "/file.jpg");
}
