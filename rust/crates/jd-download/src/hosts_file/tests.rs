use super::{
    ALL_DOMAINS, Api, CancelToken, Error, File, HeaderMap, HeaderValue, Response, Url, canonical,
    check_with, is_file, link_id, site_host,
};
use std::{
    collections::{HashSet, VecDeque},
    io::{self, Cursor, Read},
    sync::Mutex,
    time::Duration,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone)]
struct Step {
    url: &'static str,
    headers: HeaderMap,
    post: Option<&'static str>,
    status: u16,
    response: HeaderMap,
    body: &'static str,
}

impl Step {
    fn get(url: &'static str, body: &'static str) -> Self {
        Self {
            url,
            headers: HeaderMap::new(),
            post: None,
            status: 200,
            response: HeaderMap::new(),
            body,
        }
        .reply("content-type", "text/html")
    }
    fn refer(self, url: &'static str) -> Self {
        self.header("referer", url)
    }
    fn header(mut self, key: &'static str, value: &'static str) -> Self {
        self.headers.insert(key, HeaderValue::from_static(value));
        self
    }
    fn reply(mut self, key: &'static str, value: &'static str) -> Self {
        self.response.insert(key, HeaderValue::from_static(value));
        self
    }
    fn status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }
    fn post(mut self, body: &'static str) -> Self {
        self.post = Some(body);
        self.header("content-type", "application/x-www-form-urlencoded")
    }
    fn media(url: &'static str) -> Self {
        Self::get(url, "data")
            .header("accept-encoding", "identity")
            .reply("content-type", "application/octet-stream")
    }
}

struct Replay(Mutex<VecDeque<Step>>);
impl Replay {
    fn new(steps: Vec<Step>) -> Self {
        Self(Mutex::new(steps.into()))
    }
    fn done(&self) -> Result {
        assert!(self.0.lock().map_err(|_| "lock failed")?.is_empty());
        Ok(())
    }
    fn request(
        &self,
        url: &Url,
        h: &HeaderMap,
        post: Option<&str>,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let step = self
            .0
            .lock()
            .map_err(|_| io::Error::other("lock failed"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("extra request"))?;
        assert_eq!(url.as_str(), step.url);
        assert_eq!(post, step.post);
        let mut actual = h.clone();
        if let Some(value) = cookie {
            actual.insert("cookie", value);
        }
        assert_eq!(actual, step.headers, "{url}");
        let body: crate::probe::Body = Box::new(Cursor::new(step.body.as_bytes()));
        let mut response = http::Response::builder()
            .status(step.status)
            .body(body)
            .map_err(io::Error::other)?;
        *response.headers_mut() = step.response;
        Ok(response)
    }
}
impl Api for Replay {
    fn get(&self, url: &Url, h: &HeaderMap, cookie: Option<HeaderValue>) -> io::Result<Response> {
        self.request(url, h, None, cookie)
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.request(url, h, Some(&body), cookie)
    }
    fn pause(&self, wait: Duration) {
        assert_eq!(wait, Duration::from_millis(250));
    }
}

struct Case {
    input: &'static str,
    canonical: &'static str,
    key: &'static str,
    name: &'static str,
    cap: usize,
    resume: bool,
}

impl Case {
    fn verify(&self, mut steps: Vec<Step>, check_len: usize, failure: Error) -> Result {
        let url = Url::parse(self.input)?;
        let canonical_url = Url::parse(self.canonical)?;
        assert!(is_file(&url));
        assert_eq!(site_host(&url), canonical_url.host_str());
        assert_eq!(canonical(&url).as_ref(), Some(&canonical_url));
        assert_eq!(link_id(&url).as_deref(), Some(self.key));
        assert!(!is_file(&url.join("/bad!")?));
        let cancel = CancelToken::default();
        let check = Replay::new(steps[..check_len].to_vec());
        let info = check_with(&check, &url, &cancel)?;
        assert!(info.available);
        assert_eq!(info.name.as_deref(), Some(self.name));
        assert_eq!(info.size, Some(1200));
        check.done()?;
        let missing = Replay::new(vec![steps[0].clone().status(404)]);
        assert_eq!(check_with(&missing, &url, &cancel), Err(Error::Missing));
        missing.done()?;
        let challenge = info.restriction == Some(Error::Captcha);
        if challenge {
            let blocked = Replay::new(steps[..=check_len].to_vec());
            assert_eq!(
                File::open(&blocked, &url, &cancel).err(),
                Some(Error::Captcha)
            );
            blocked.done()?;
        }
        let api = Replay::new(steps.clone());
        let file = if challenge {
            File::inspect(&api, &url, &cancel, true, Some("x+y"))?
        } else {
            File::open(&api, &url, &cancel)?
        };
        assert_eq!(file.name(), Some(self.name));
        assert_eq!(file.size(), Some(1200));
        assert_eq!(file.resumable(), self.resume);
        assert_eq!(file.max_chunks(16), self.cap);
        assert_eq!(file.max_chunks(0), 1);
        if url.path().starts_with("/dl/") {
            assert_eq!(
                file.id(),
                "swisstransfer.com://link/abc-1/container/c/file/f"
            );
        } else {
            assert_eq!(file.id(), self.key);
        }
        let mut bytes = Vec::new();
        file.fetch(&api, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data");
        api.done()?;
        let mut final_step = steps.pop().ok_or("missing media")?;
        final_step.status = if failure == Error::RateLimited(60) {
            429
        } else {
            403
        };
        let mut failed = vec![final_step];
        if matches!(file.host, "buzzheavier.com" | "filebin.net") {
            failed.insert(0, steps.pop().ok_or("missing intermediate")?);
        }
        let api = Replay::new(failed);
        let err = file
            .fetch(&api, &HeaderMap::new())
            .err()
            .ok_or("expected error")?;
        assert_eq!(
            err.get_ref().and_then(|e| e.downcast_ref::<Error>()),
            Some(&failure)
        );
        api.done()
    }
}

#[test]
fn domains_and_controls() -> Result {
    let mut set = HashSet::new();
    for domain in ALL_DOMAINS {
        assert!(set.insert(domain));
        assert_eq!(domain.to_ascii_lowercase(), *domain);
        assert_eq!(
            crate::providers::host_provider(domain),
            Some(crate::collection::ProviderKind::Hosts)
        );
    }
    for bad in [
        "http://user@filebin.net/abcdefghijkl",
        "https://rootz.so:8443/d/abc",
        "ftp://transfer.sh/abcde/a",
        "https://qiwi.gg.evil.test/file/abc",
        "https://vikingfile.com/f/0123456789A",
        "https://swisstransfer.com/d/a/b",
    ] {
        assert!(!is_file(&Url::parse(bad)?));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        check_with(
            &Replay::new(vec![]),
            &Url::parse("https://rootz.so/d/a")?,
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn buzzheavier() -> Result {
    const PAGE: &str = "https://buzzheavier.com/abcdefghijkl";
    const DL: &str = "https://buzzheavier.com/abcdefghijkl/download";
    Case {
        input: "http://bzzhr.to/abcdefghijkl",
        canonical: PAGE,
        key: "buzzheavier.com://abcdefghijkl",
        name: "a&b",
        cap: 16,
        resume: true,
    }
    .verify(
        vec![
            Step::get(
                PAGE,
                r#"<meta name="title" content="a&amp;b">Size - 1.2 KB | Views - 3"#,
            ),
            Step::get(DL, "")
                .refer(PAGE)
                .header("accept-encoding", "identity")
                .reply("hx-redirect", "/blob"),
            Step::media("https://buzzheavier.com/blob").refer(DL),
        ],
        1,
        Error::Unavailable(3600),
    )
}

fn fast(body: &'static str) -> Step {
    Step::get("https://fuckingfast.co/abcdefghijkl", body)
        .header("sec-fetch-mode", "navigate")
        .header("sec-fetch-user", "?1")
        .header("upgrade-insecure-requests", "1")
}
#[test]
fn fuckingfast() -> Result {
    const PAGE: &str = "https://fuckingfast.co/abcdefghijkl";
    Case {
        input: "https://www.fuckingfast.co/abcdefghijkl#name",
        canonical: PAGE,
        key: "fuckingfast.co://abcdefghijkl",
        name: "name",
        cap: 16,
        resume: true,
    }
    .verify(
        vec![
            fast(">Size: 1.2 KB | /f/abcdefghijkl/go"),
            Step::get("https://fuckingfast.co/f/abcdefghijkl/go", "OK")
                .post("")
                .refer(PAGE)
                .reply("Hx-Redirect", "/get"),
            Step::media("https://fuckingfast.co/get").refer(PAGE),
        ],
        1,
        Error::Unavailable(3600),
    )?;
    let api = Replay::new(vec![fast(
        "challenges.cloudflare.com/turnstile/ turnstileSuccess: false /f/abcdefghijkl/go",
    )]);
    assert_eq!(
        File::open(&api, &Url::parse(PAGE)?, &CancelToken::default()).err(),
        Some(Error::Captcha)
    );
    api.done()
}

#[test]
fn qiwi() -> Result {
    const PAGE: &str = "https://qiwi.gg/file/abc-_";
    Case {
        input: "http://spyderrock.com/file/abc-_",
        canonical: PAGE,
        key: "qiwi.gg://abc-_",
        name: "file.zip",
        cap: 1,
        resume: true,
    }
    .verify(
        vec![
            Step::get(
                PAGE,
                r#"<meta property="og:title" content="file.zip • Download">Download (1.2 KB)"#,
            ),
            Step::media("https://spyderrock.com/abc-_.zip").refer("https://qiwi.gg/"),
        ],
        1,
        Error::Unavailable(300),
    )
}

#[test]
fn krakenfiles() -> Result {
    const PAGE: &str = "https://krakenfiles.com/view/Hash1/file.html";
    const API: &str = "https://krakenfiles.com/json/Hash1";
    const POST: &str = "https://krakenfiles.com/download/Hash1";
    Case {
        input: PAGE,
        canonical: PAGE,
        key: "krakenfiles.com://Hash1",
        name: "x",
        cap: 1,
        resume: false,
    }
    .verify(
        vec![
            Step::get(API, r#"{"hash":"hash1","title":"x","size":"1.2 KB"}"#),
            Step::get(
                PAGE,
                r#"<form action="/download/Hash1"><input name="token" value="a&amp;b"></form>"#,
            )
            .refer(API),
            Step::get(POST, r#"{"url":"https://dl.krakenfiles.com/x"}"#)
                .post("token=a%26b&cf-turnstile-response=x%2By")
                .refer(PAGE),
            Step::media("https://dl.krakenfiles.com/x").refer(POST),
        ],
        1,
        Error::Unavailable(3600),
    )?;
    assert_eq!(
        check_with(
            &Replay::new(vec![Step::get(API, "[]")]),
            &Url::parse(PAGE)?,
            &CancelToken::default()
        ),
        Err(Error::Missing)
    );
    Ok(())
}

#[test]
fn vikingfile() -> Result {
    const PAGE: &str = "https://vikingfile.com/f/ABCdef1234";
    const API: &str = "https://vikingfile.com/api/check-file";
    Case {
        input: "https://vik1ngfile.site/f/ABCdef1234",
        canonical: PAGE,
        key: "vikingfile.com://ABCdef1234",
        name: "x",
        cap: 16,
        resume: true,
    }
    .verify(
        vec![
            Step::get(API, r#"[{"exist":true,"name":"x","size":1200}]"#).post("hash[]=ABCdef1234"),
            Step::get(PAGE, "sitekey: 'challenge'").refer(API),
            Step::get(PAGE, r#"{"link":"https://dl.vikingfile.com/x"}"#)
                .post("cf-turnstile-response=x%2By")
                .refer(PAGE),
            Step::media("https://dl.vikingfile.com/x").refer(PAGE),
        ],
        1,
        Error::Unavailable(3600),
    )
}

#[test]
fn workupload() -> Result {
    const PAGE: &str = "https://workupload.com/file/Ab1";
    const START: &str = "https://workupload.com/start/Ab1";
    Case {
        input: "https://en.workupload.com/report/Ab1",
        canonical: PAGE,
        key: "workupload.com://Ab1",
        name: "x",
        cap: 1,
        resume: false,
    }
    .verify(
        vec![
            Step::get(PAGE, r#"<p class="intro"><b>x</b> 1.2 KB"#)
                .reply("set-cookie", "sid=1; Path=/"),
            Step::get(START, "").refer(PAGE).header("cookie", "sid=1"),
            Step::get(
                "https://workupload.com/api/file/getDownloadServer/Ab1",
                r#"{"success":true,"data":{"url":"https://dl.workupload.com/x"}}"#,
            )
            .refer(START)
            .header("cookie", "sid=1")
            .header("x-requested-with", "XMLHttpRequest")
            .header("accept", "application/json, text/javascript, */*; q=0.01"),
            Step::media("https://dl.workupload.com/x").refer(PAGE),
        ],
        1,
        Error::Refused,
    )?;
    let api = Replay::new(vec![
        Step::get(PAGE, "passwordprotected_file_password"),
        Step::get("https://workupload.com/report/Ab1", "<b>Datei: x</b>").refer(PAGE),
    ]);
    let info = check_with(&api, &Url::parse(PAGE)?, &CancelToken::default())?;
    assert_eq!(info.name.as_deref(), Some("x"));
    assert_eq!(info.restriction, Some(Error::Password));
    api.done()
}

#[test]
fn ranoz() -> Result {
    const BODY0: &str = r#"<meta property="og:title" content="x"><div>Size</div><div>1.2 KB</div>"https://paster.vip/x""#;

    const PAGE: &str = "https://ranoz.gg/file/ABcd1234";
    Case {
        input: PAGE,
        canonical: PAGE,
        key: "ranoz.gg://ABcd1234",
        name: "x",
        cap: 16,
        resume: true,
    }
    .verify(
        vec![
            Step::get(PAGE, BODY0).status(500),
            Step::media("https://paster.vip/x").refer("https://ranoz.gg/"),
        ],
        1,
        Error::Unavailable(3600),
    )
}

#[test]
fn rootz() -> Result {
    const PAGE: &str = "https://rootz.so/d/A1";
    const API: &str = "https://rootz.so/api/files/download-by-short/A1";
    Case {
        input: PAGE,
        canonical: PAGE,
        key: "rootz.so://A1",
        name: "x",
        cap: 5,
        resume: true,
    }
    .verify(
        vec![
            Step::get(PAGE, r#"\"pageToken\":\"synthetic\""#),
            Step::get(
                API,
                r#"{"data":{"fileName":"x","size":1200,"fileId":"internal"}}"#,
            )
            .refer(PAGE)
            .header("x-page-token", "synthetic"),
            Step::media("https://rootz.so/api/files/proxy-download/internal")
                .refer(API)
                .header("x-page-token", "synthetic"),
        ],
        2,
        Error::Unavailable(3600),
    )
}

#[test]
fn filebin() -> Result {
    const PAGE: &str = "https://filebin.net/abcdefghijkl";
    const DL: &str = "https://filebin.net/archive/abcdefghijkl/zip";
    Case {
        input: "http://filebin.net/qr/abcdefghijkl",
        canonical: PAGE,
        key: "filebin.net://abcdefghijkl",
        name: "abcdefghijkl.zip",
        cap: 16,
        resume: true,
    }
    .verify(
        vec![
            Step::get(
                PAGE,
                r#"Total size</dt><dd class="col-sm-9">1.2 KB (1200 bytes)"#,
            ),
            Step::get(DL, "prepare")
                .refer(PAGE)
                .header("accept-encoding", "identity")
                .reply("set-cookie", "archive=ready"),
            Step::media(DL).refer(DL).header("cookie", "archive=ready"),
        ],
        1,
        Error::Unavailable(3600),
    )
}

#[test]
fn transfer() -> Result {
    const BODY0: &str =
        r#"size: <b>1,200</b> bytes <a href="https://transfer.sh/get/Ab123/x">download</a>"#;

    const PAGE: &str = "https://transfer.sh/Ab123/one%20two";
    Case {
        input: PAGE,
        canonical: PAGE,
        key: "transfer_sh://Ab123",
        name: "one two",
        cap: 4,
        resume: true,
    }
    .verify(
        vec![
            Step::get(PAGE, BODY0),
            Step::media("https://transfer.sh/get/Ab123/x").refer(PAGE),
        ],
        1,
        Error::RateLimited(60),
    )
}

#[test]
fn sourceforge() -> Result {
    const BODY0: &str = r#"size: 1.2 KB Please use this <a href="https://downloads.sourceforge.net/project/app/x?a=1&amp;use_mirror=alt">"#;

    const MIRROR: &str = "https://downloads.sourceforge.net/project/app/x?a=1&use_mirror=alt";
    const PAGE: &str = "https://sourceforge.net/projects/app/files/x/download";
    Case {
        input: "https://sourceforgedecrypted.net/projects/app/files/x/download",
        canonical: PAGE,
        key: PAGE,
        name: "x",
        cap: 2,
        resume: true,
    }
    .verify(
        vec![
            Step::get(PAGE, BODY0),
            Step::media(MIRROR).refer(PAGE),
            Step::media(MIRROR).refer(MIRROR),
        ],
        1,
        Error::Unavailable(3600),
    )
}

#[test]
fn swisstransfer() -> Result {
    const BODY0: &str = r#"<script data-page="app">{"props":{"transfer":{"id":"c","files":[{"id":"f","path":"x","size":1200}]}}}</script>"#;
    const BODY1: &str = r#"{"result":"success","data":{"url":"https://dl.swisstransfer.com/x"}}"#;
    const BODY2: &str = r#"{"data":{"containerUUID":"c","downloadHost":"dl.swisstransfer.com","downloadCounterCredit":1,"container":{"sizeUploaded":1200,"files":[{},{}]}}}"#;

    const PAGE: &str = "https://swisstransfer.com/dl/abc-1";
    const ZIP: &str = "https://swisstransfer.com/d/abc-1";
    const INERTIA: &str = "https://www.swisstransfer.com/dl/abc-1";
    Case {
        input: PAGE,
        canonical: PAGE,
        key: "swisstransfer.com://link/abc-1",
        name: "x",
        cap: 16,
        resume: true,
    }
    .verify(
        vec![
            Step::get(INERTIA, BODY0),
            Step::get(
                "https://www.swisstransfer.com/api/1/links/abc-1/files/f",
                BODY1,
            )
            .header("accept", "application/json"),
            Step::media("https://dl.swisstransfer.com/x"),
        ],
        1,
        Error::Unavailable(3600),
    )?;
    Case {
        input: ZIP,
        canonical: ZIP,
        key: "swisstransfer.com://link/abc-1",
        name: "swisstransfer_c.zip",
        cap: 1,
        resume: false,
    }
    .verify(
        vec![
            Step::get("https://www.swisstransfer.com/api/links/abc-1", BODY2),
            Step::media("https://dl.swisstransfer.com/api/download/abc-1"),
        ],
        1,
        Error::Unavailable(3600),
    )
}

#[test]
fn redirect_scope_and_ranges() -> Result {
    const PAGE: &str = "https://rootz.so/d/A1";
    const API: &str = "https://rootz.so/api/files/download-by-short/A1";
    const MEDIA: &str = "https://rootz.so/api/files/proxy-download/internal";
    let initial = Step::get(PAGE, r#"{"pageToken":"synthetic"}"#);
    let lookup = Step::get(
        API,
        r#"{"data":{"fileName":"x","size":1200,"fileId":"internal"}}"#,
    )
    .refer(PAGE)
    .header("x-page-token", "synthetic");
    let redirect = Step::media(MEDIA)
        .status(302)
        .header("range", "bytes=4-7")
        .refer(API)
        .header("x-page-token", "synthetic");
    let replay = Replay::new(vec![
        initial,
        lookup,
        redirect.clone().reply("location", "https://cdn.rootz.so/x"),
        Step::media("https://cdn.rootz.so/x")
            .status(206)
            .header("range", "bytes=4-7")
            .refer(API),
        redirect.reply("location", "https://rootz.so.evil.test/x"),
    ]);
    let file = File::open(&replay, &Url::parse(PAGE)?, &CancelToken::default())?;
    let mut headers = HeaderMap::new();
    headers.insert("range", HeaderValue::from_static("bytes=4-7"));
    assert_eq!(file.fetch(&replay, &headers)?.status(), 206);
    let error = file
        .fetch(&replay, &headers)
        .err()
        .ok_or("unexpected redirect")?;
    assert_eq!(
        error.get_ref().and_then(|e| e.downcast_ref::<Error>()),
        Some(&Error::Refused)
    );
    replay.done()
}

#[test]
fn typed_restrictions() -> Result {
    const PAGE: &str = "https://workupload.com/file/Ab1";
    for (body, error) in [
        ("fa fa-shield-check", Error::Captcha),
        ("Premium users only", Error::Premium),
        ("Login required", Error::Account),
    ] {
        let api = Replay::new(vec![Step::get(PAGE, body)]);
        assert_eq!(
            File::open(&api, &Url::parse(PAGE)?, &CancelToken::default()).err(),
            Some(error)
        );
        api.done()?;
    }
    let api = Replay::new(vec![
        Step::get(PAGE, "").status(429).reply("retry-after", "87"),
    ]);
    assert_eq!(
        check_with(&api, &Url::parse(PAGE)?, &CancelToken::default()),
        Err(Error::RateLimited(87))
    );
    api.done()
}
