use super::{
    ALL_DOMAINS, Api, CancelToken, Error, File, HeaderMap, HeaderValue, Response, Url, canonical,
    check_with, is_file, link_id, site_host,
};
use std::{
    collections::{HashSet, VecDeque},
    io::{self, Cursor, Read},
    sync::Mutex,
};
type Test = Result<(), Box<dyn std::error::Error>>;
#[derive(Clone)]
struct Step {
    url: String,
    headers: Vec<(&'static str, String)>,
    cookie: Option<String>,
    post: Option<String>,
    code: u16,
    body: String,
    media: bool,
    location: Option<String>,
}
impl Step {
    fn get(url: &str, body: &str) -> Self {
        Self {
            url: url.to_owned(),
            headers: vec![],
            cookie: None,
            post: None,
            code: 200,
            body: body.to_owned(),
            media: false,
            location: None,
        }
    }
    fn media(url: &str) -> Self {
        Self {
            media: true,
            ..Self::get(url, "data")
        }
    }
    fn header(mut self, key: &'static str, value: &str) -> Self {
        self.headers.push((key, value.to_owned()));
        self
    }
    fn cookie(mut self, value: &str) -> Self {
        self.cookie = Some(value.to_owned());
        self
    }
    fn post(mut self, body: &str, kind: &str) -> Self {
        self.post = Some(body.to_owned());
        self.header("content-type", kind)
    }
    fn response(mut self, code: u16, body: &str) -> Self {
        self.code = code;
        self.media = false;
        self.body = body.to_owned();
        self
    }
}
struct Replay(Mutex<VecDeque<Step>>);
impl Replay {
    fn new(steps: Vec<Step>) -> Self {
        Self(Mutex::new(steps.into()))
    }
    fn finish(&self) -> Test {
        assert!(self.0.lock().map_err(|_| "poison")?.is_empty());
        Ok(())
    }
    fn respond(
        &self,
        url: &Url,
        h: &HeaderMap,
        post: Option<&str>,
        cookie: Option<&HeaderValue>,
    ) -> io::Result<Response> {
        let step = self
            .0
            .lock()
            .map_err(|_| io::Error::other("poison"))?
            .pop_front()
            .ok_or_else(|| io::Error::other("extra request"))?;
        assert_eq!(step.url, url.as_str());
        assert_eq!(step.post.as_deref(), post);
        assert_eq!(step.cookie.as_deref(), cookie.and_then(|v| v.to_str().ok()));
        assert_eq!(h.len(), step.headers.len(), "{url} {h:?}");
        for (key, value) in step.headers {
            assert_eq!(h[key], value, "{key}");
        }
        let mut response = http::Response::builder().status(step.code);
        if let Some(dest) = step.location {
            response = response.header("location", dest);
        }
        if step.media {
            response = response
                .header("content-length", "4")
                .header("content-type", "application/octet-stream")
                .header("content-disposition", "attachment");
        } else {
            response = response.header("content-type", "text/html");
        }
        let body: Box<dyn Read + Send> = Box::new(Cursor::new(step.body.into_bytes()));
        response.body(body).map_err(io::Error::other)
    }
}
impl Api for Replay {
    fn get(&self, url: &Url, h: &HeaderMap, c: Option<HeaderValue>) -> io::Result<Response> {
        self.respond(url, h, None, c.as_ref())
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        b: String,
        c: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.respond(url, h, Some(&b), c.as_ref())
    }
}
struct Case<'a> {
    input: &'a str,
    canonical: &'a str,
    host: &'a str,
    id: &'a str,
    name: &'a str,
    size: Option<u64>,
    chunks: usize,
    resume: bool,
}
impl Case<'_> {
    fn verify(&self, check: Vec<Step>, extra: Vec<Step>, media: Step) -> Test {
        let url = Url::parse(self.input)?;
        assert!(is_file(&url));
        assert_eq!(site_host(&url), Some(self.host));
        assert_eq!(
            canonical(&url).as_ref().map(Url::as_str),
            Some(self.canonical)
        );
        assert_eq!(link_id(&url).as_deref(), Some(self.id));
        assert!(!is_file(&url.join("/invalid/path")?));
        let cancel = CancelToken::default();
        let missing = Replay::new(vec![check[0].clone().response(404, "removed")]);
        assert_eq!(check_with(&missing, &url, &cancel), Err(Error::Missing));
        missing.finish()?;
        let online = Replay::new(check.clone());
        let info = check_with(&online, &url, &cancel)?;
        assert!(info.available);
        assert_eq!(info.restriction, None);
        assert_eq!(info.name.as_deref(), Some(self.name));
        assert_eq!(info.size, self.size);
        online.finish()?;
        let flow = Replay::new(check.into_iter().chain(extra).chain([media]).collect());
        let file = File::open(&flow, &url, &cancel)?;
        assert_eq!(file.name(), Some(self.name));
        assert_eq!(file.size(), self.size);
        assert_eq!(file.max_chunks(8), self.chunks);
        assert_eq!(file.max_chunks(0), 1);
        assert_eq!(file.resumable(), self.resume);
        assert_ne!(file.id(), "");
        let mut bytes = Vec::new();
        file.fetch(&flow, &HeaderMap::new())?
            .into_body()
            .read_to_end(&mut bytes)?;
        assert_eq!(bytes, b"data");
        flow.finish()
    }
}
fn denied(input: &str, steps: Vec<Step>, err: Error) -> Test {
    let replay = Replay::new(steps);
    assert_eq!(
        File::open(&replay, &Url::parse(input)?, &CancelToken::default()).err(),
        Some(err)
    );
    replay.finish()
}
#[test]
fn registry_and_cancellation() -> Test {
    let mut seen = HashSet::new();
    for &domain in ALL_DOMAINS {
        assert_eq!(domain, domain.to_ascii_lowercase());
        assert!(seen.insert(domain));
        assert_eq!(
            crate::providers::host_provider(domain),
            Some(crate::collection::ProviderKind::Hosts),
            "{domain}"
        );
        assert!(!crate::providers::is_media_site(domain));
    }
    for bad in [
        "https://evilstreamtape.com/e/abc",
        "https://a@mixdrop.ag/e/abc",
        "https://pixhost.cc:123/show/1/2_a.jpg",
        "https://www.dropbox.com/scl/fo/folder/name",
        "https://box.com/s/short/file/1",
        "https://1fichier.com/?ab",
    ] {
        assert!(!is_file(&Url::parse(bad)?));
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        check_with(
            &Replay::new(vec![]),
            &Url::parse("https://icedrive.net/file/4")?,
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}
#[test]
fn streamtape() -> Test {
    let page = "https://streamtape.to/e/Ab-c";
    let html = r#""showtitle":"Movie" <p class="subheading">4 B</p><div id="robotlink">//streamtape.com/get_video?id=Ab-c&expires=99&ip=x&token=BAD</div><script>document.getElementById('robotlink').innerHTML='&token=GOOD'</script>"#;
    let media = "https://streamtape.com/get_video?id=Ab-c&expires=99&ip=x&token=GOOD&stream=1";
    Case {
        input: page,
        canonical: page,
        host: "streamtape.com",
        id: "streamtape.com://Ab-c",
        name: "Movie.mp4",
        size: Some(4),
        chunks: 8,
        resume: true,
    }
    .verify(
        vec![Step::get(page, html)],
        vec![],
        Step::media(media).header("range", "bytes=0-"),
    )?;
    denied(
        page,
        vec![Step::get(page, "").response(500, "")],
        Error::Missing,
    )
}
#[test]
fn mixdrop() -> Test {
    let page = "https://mixdrop.ag/f/abc";
    let html = r#"imgs/icon-file.png" /> <span title="Movie.mp4">Movie</span>4 B</div> ?download"#;
    let packed = r#"eval(function(p,a,c,k,e,d){}('0.1="//2.3.4/5"',6,6,'MDCore|wurl|cdn|mixdrop|ag|media'.split('|'),0,{}))"#;
    let step = Step::get(page, html);
    let next = Step::get("https://mixdrop.ag/f/abc?download", packed).header("referer", page);
    Case {
        input: "http://mixdrop.co/emb/abc",
        canonical: page,
        host: "mixdrop.ag",
        id: "mixdrop.ag://abc",
        name: "Movie.mp4",
        size: Some(4),
        chunks: 1,
        resume: true,
    }
    .verify(
        vec![step.clone()],
        vec![next.clone()],
        Step::media("https://cdn.mixdrop.ag/media"),
    )?;
    denied(
        page,
        vec![step, next.response(200, r#"data-cf-key="challenge""#)],
        Error::Captcha,
    )
}
#[test]
fn pixhost() -> Test {
    let page = "https://pixhost.cc/show/12/23_cat.jpg";
    let html = r#"class="show-gallery" {src:'https://img.pixhost.cc/images/12/1_wrong.jpg'} {src:'https://img.pixhost.cc/images/12/23_cat.jpg'}"#;
    let media = Step::media("https://img.pixhost.cc/images/12/23_cat.jpg");
    Case {
        input: "https://t1.pixhost.to/thumbs/12/23_cat.jpg",
        canonical: page,
        host: "pixhost.cc",
        id: "pixhostto://image/12_ 23",
        name: "23_cat.jpg",
        size: Some(4),
        chunks: 1,
        resume: false,
    }
    .verify(vec![Step::get(page, html), media.clone()], vec![], media)?;
    denied(
        page,
        vec![Step::get(
            page,
            "Pixhost is unavailable in the United Kingdom",
        )],
        Error::Refused,
    )
}
#[test]
fn soundgasm() -> Test {
    let page = "https://soundgasm.net/u/A/Song";
    let html = r#"<a href="https://soundgasm.net/u/A">A</a><span class="title">Song</span>"https://media.soundgasm.net/sounds/abc.m4a""#;
    Case {
        input: page,
        canonical: page,
        host: "soundgasm.net",
        id: page,
        name: "Song by A.m4a",
        size: None,
        chunks: 1,
        resume: true,
    }
    .verify(
        vec![Step::get(page, html)],
        vec![],
        Step::media("https://media.soundgasm.net/sounds/abc.m4a"),
    )?;
    denied(
        page,
        vec![Step::get(page, "Page Not Found")],
        Error::Missing,
    )
}
#[test]
fn four_sync() -> Test {
    let page = "https://www.4sync.com/file/id_2";
    let html = r#"<span id="fileNameTextSpan">Data.zip</span> title="Size: 4 B"> "https://fs.4sync.com/download/token""#;
    let step = Step::get(page, html).cookie("4langcookie=en");
    Case {
        input: "http://4sync.com/web/directDownload/id_2",
        canonical: page,
        host: "4sync.com",
        id: page,
        name: "Data.zip",
        size: Some(4),
        chunks: 1,
        resume: false,
    }
    .verify(
        vec![step.clone()],
        vec![],
        Step::media("https://fs.4sync.com/download/token").cookie("4langcookie=en"),
    )?;
    denied(
        page,
        vec![step.response(200, ">4Sync - Page not found<")],
        Error::Missing,
    )
}
#[test]
fn sendspace() -> Test {
    let page = "https://www.sendspace.com/file/abcd";
    let html = r#"Download: <strong>Data.zip</strong> (4 B)<a id="download_button" href="https://fs1n2.sendspace.com/dl/x/y/z/Data.zip">"#;
    Case {
        input: "https://sendspace.com/file/abcd",
        canonical: page,
        host: "sendspace.com",
        id: page,
        name: "Data.zip",
        size: Some(4),
        chunks: 1,
        resume: true,
    }
    .verify(
        vec![Step::get(page, html)],
        vec![],
        Step::media("https://fs1n2.sendspace.com/dl/x/y/z/Data.zip"),
    )?;
    denied(
        page,
        vec![Step::get(
            page,
            "You have reached your daily download limit, again in 1h:03m",
        )],
        Error::RateLimited(3781),
    )?;
    denied(
        page,
        vec![Step::get(page, r#"<input name="filepassword">"#)],
        Error::Password,
    )
}

#[test]
fn icedrive() -> Test {
    let page = "https://icedrive.net/file/42";
    let step=Step::get("https://apis.icedrive.net/v3/webapp/download-multi&items=file-42&public=1",r#"{"error":false,"urls":[{"url":"https://s1.icedrive.net/x","filename":"a.zip","filesize":"4"}]}"#).header("x-requested-with","XMLHttpRequest");
    Case {
        input: page,
        canonical: page,
        host: "icedrive.net",
        id: "icedrive.net://42",
        name: "a.zip",
        size: Some(4),
        chunks: 8,
        resume: true,
    }
    .verify(
        vec![step.clone()],
        vec![],
        Step::media("https://s1.icedrive.net/x"),
    )?;
    denied(
        page,
        vec![
            step.clone()
                .response(200, r#"{"error":true,"message":"Error 5050"}"#),
        ],
        Error::Missing,
    )?;
    denied(
        page,
        vec![step.response(200, r#"{"urls":[]}"#)],
        Error::Unavailable(300),
    )
}
#[test]
fn pcloud() -> Test {
    let page = "https://e.pcloud.link/publink/show?code=XyZ";
    let step = Step::get(
        "https://eapi.pcloud.com/showpublink?code=XyZ",
        r#"{"result":0,"metadata":{"name":"a.zip","size":4,"fileid":7}}"#,
    )
    .header("accept", "application/json, text/javascript, */*; q=0.01")
    .header("x-requested-with", "XMLHttpRequest")
    .header("accept-language", "en-us;q=0.7,en;q=0.3");
    let next = Step::get(
        "https://eapi.pcloud.com/getpublinkdownload?code=XyZ&forcedownload=1&fileid=7",
        r#"{"result":0,"hosts":["eu.pcloud.com"],"path":"/token"}"#,
    );
    Case {
        input: "http://e.pcloud.link/#page=publink&code=XyZ",
        canonical: page,
        host: "pcloud.com",
        id: "pcloud://XyZ",
        name: "a.zip",
        size: Some(4),
        chunks: 8,
        resume: true,
    }
    .verify(
        vec![step.clone(), next.clone()],
        vec![],
        Step::media("https://eu.pcloud.com/token"),
    )?;
    denied(
        page,
        vec![step.clone().response(200, r#"{"result":2258}"#)],
        Error::Password,
    )?;
    denied(
        page,
        vec![step, next.response(200, r#"{"result":7005}"#)],
        Error::Premium,
    )
}
#[test]
fn dropbox() -> Test {
    let page = "https://www.dropbox.com/scl/fi/xyz/a.zip?rlkey=key&dl=1";
    let direct = Step::media(page).cookie("locale=en");
    Case {
        input: "https://dropbox.com/scl/fi/xyz/a.zip?dl=0&rlkey=key",
        canonical: page,
        host: "dropbox.com",
        id: "dropbox:///scl/fi/xyz/a.zip",
        name: "a.zip",
        size: Some(4),
        chunks: 1,
        resume: true,
    }
    .verify(vec![direct.clone()], vec![], direct.clone())?;
    denied(page, vec![direct.clone().response(460, "")], Error::Missing)?;
    denied(
        page,
        vec![direct.clone().response(509, "")],
        Error::Unavailable(3600),
    )?;
    let blocked = Step {
        location: Some("https://untrusted.test/file".to_owned()),
        ..direct.response(302, "")
    };
    denied(page, vec![blocked], Error::Refused)
}
#[test]
fn fichier() -> Test {
    let page = "https://1fichier.com/?abc123";
    let form = "application/x-www-form-urlencoded";
    let standard = |step: Step| {
        step.cookie("LG=en")
            .header(
                "accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("accept-language", "en-us,en;q=0.5")
    };
    let step = standard(
        Step::get("https://1fichier.com/check_links.pl", "abc123;a.zip;4\n")
            .post("links[]=https%3A%2F%2F1fichier.com%2F%3Fabc123", form),
    );
    let landing = "https://1fichier.com/?abc123&lg=en";
    let next=Step::get(landing,r#"<form method="post"><input name="token" value="a+b"><input name="save" value="1"></form>"#).cookie("LG=en");
    let post = standard(
        Step::get(
            landing,
            r#"<a href="https://s.1fichier.com/file">Start your download</a>"#,
        )
        .post("token=a%2Bb&did=1", form)
        .header("referer", landing),
    );
    Case {
        input: "http://www.1fichier.com/?abc123&lg=fr",
        canonical: page,
        host: "1fichier.com",
        id: "1fichier.com://abc123",
        name: "a.zip",
        size: Some(4),
        chunks: 1,
        resume: true,
    }
    .verify(
        vec![step.clone()],
        vec![next.clone(), post],
        Step::media("https://s.1fichier.com/file").cookie("LG=en"),
    )?;
    for (body, err) in [
        (">You must wait 4 minutes", Error::RateLimited(240)),
        (
            ">all free guest slots are currently in use",
            Error::Unavailable(900),
        ),
        (r#"<input name="pass">"#, Error::Password),
        ("reserved access to the subscribers", Error::Premium),
    ] {
        denied(
            page,
            vec![step.clone(), next.clone().response(200, body)],
            err,
        )?;
    }
    denied(
        page,
        vec![step.response(200, "abc123;;;NOT FOUND")],
        Error::Missing,
    )
}
#[test]
fn box_file() -> Test {
    let page = "https://app.box.com/s/abcdefghijklmnopqrst/file/42";
    let root = "https://app.box.com/s/abcdefghijklmnopqrst";
    let common = |s: Step| s.header("accept-language", "en-gb, en;q=0.8");
    let first = common(Step::get(root, "Box.config.requestToken = 'token'"));
    let next = common(Step::get(page, "").header("referer", root));
    let token = common(
        Step::get(
            "https://app.box.com/app-api/enduserapp/elements/tokens",
            r#"{"file_42":{"read":"read"}}"#,
        )
        .post(r#"{"fileIDs":["file_42"]}"#, "application/json")
        .header("referer", page)
        .header("request-token", "token")
        .header("x-request-token", "token")
        .header("x-box-enduser-api", "sharedName=abcdefghijklmnopqrst")
        .header("x-box-client-name", "box_preview_client")
        .header("x-box-client-version", "development")
        .header("origin", "https://app.box.com"),
    );
    let auth = |step: Step| {
        common(
            step.header("authorization", "Bearer read")
                .header("referer", page)
                .header(
                    "boxapi",
                    "shared_link=https://app.box.com/s/abcdefghijklmnopqrst",
                )
                .header("origin", "https://app.box.com"),
        )
    };
    let meta=auth(Step::get("https://api.box.com/2.0/files/42?fields=permissions,shared_link,sha1,file_version,name,size,extension,representations,watermark_info,authenticated_download_url,is_download_available",r#"{"name":"a.zip","size":4,"permissions":{"can_download":true}}"#).header("x-box-client-name","ContentPreview"));
    let download = auth(
        Step::get(
            "https://api.box.com/2.0/files/42?fields=download_url",
            r#"{"download_url":"https://public.boxcloud.com/a"}"#,
        )
        .header("x-box-client-name", "box-content-preview")
        .header("x-box-client-version", "1.54.0"),
    );
    Case {
        input: "https://app.box.net/shared/abcdefghijklmnopqrst/file/42",
        canonical: page,
        host: "box.com",
        id: "box.com://file/42",
        name: "a.zip",
        size: Some(4),
        chunks: 8,
        resume: true,
    }
    .verify(
        vec![first.clone(), next, token, meta, download],
        vec![],
        Step::media("https://public.boxcloud.com/a"),
    )?;
    denied(
        page,
        vec![first.response(200, "passwordRequired")],
        Error::Password,
    )
}
#[test]
fn wetransfer() -> Test {
    let page =
        "https://wetransfer.com/downloads/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/def1";
    let cookies = "wt_tandc=20240117%3A1; wt_lang=en";
    let landing = Step::get(
        page,
        r#"<meta name="csrf-token" content="csrf">user: {"key":"test"}"#,
    )
    .cookie(cookies);
    let post = |action: &str, body: &str, response: &str| {
        Step::get(&format!("https://wetransfer.com/api/v4/transfers/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/{action}"),response)
        .cookie(cookies).post(body,"application/json").header("accept","application/json").header("origin","https://wetransfer.com")
        .header("referer",page).header("x-requested-with","XMLHttpRequest").header("x-csrf-token","csrf")
    };
    let prepare = post(
        "prepare-download",
        r#"{"security_hash":"def1"}"#,
        r#"{"state":"downloadable","items":[{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","name":"path/a.zip","size":4}]}"#,
    );
    let download = post(
        "download",
        r#"{"domain_user_id":"test","file_ids":["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"],"intent":"single_file","security_hash":"def1"}"#,
        r#"{"direct_link":"https://cdn.wetransfer.net/file"}"#,
    );
    Case {
        input: page,
        canonical: page,
        host: "wetransfer.com",
        id: page,
        name: "a.zip",
        size: Some(4),
        chunks: 1,
        resume: true,
    }
    .verify(
        vec![landing.clone(), prepare.clone(), download.clone()],
        vec![],
        Step::media("https://cdn.wetransfer.net/file"),
    )?;
    denied(
        page,
        vec![
            landing.clone(),
            prepare
                .clone()
                .response(200, r#"{"password_protected":true}"#),
        ],
        Error::Password,
    )?;
    denied(
        page,
        vec![
            landing,
            prepare,
            download.response(403, r#"{"message":"No download access to this Transfer"}"#),
        ],
        Error::Account,
    )
}

#[test]
fn redirects_ranges_and_cancelled_fetch() -> Test {
    let page = "https://www.dropbox.com/s/abc/file.bin?dl=1";
    let redirect = Step {
        location: Some("https://dl.dropboxusercontent.com/file.bin".into()),
        ..Step::get(page, "").cookie("locale=en").response(302, "")
    };
    let media = Step::media("https://dl.dropboxusercontent.com/file.bin");
    let ranged = |step: Step| {
        step.header("range", "bytes=2-")
            .header("if-range", "\"etag\"")
    };
    let replay = Replay::new(vec![
        redirect.clone(),
        media.clone(),
        ranged(redirect),
        ranged(media),
    ]);
    let cancel = CancelToken::default();
    let file = File::open(&replay, &Url::parse(page)?, &cancel)?;
    let headers = super::headers(&[("range", "bytes=2-"), ("if-range", "\"etag\"")])?;
    file.fetch(&replay, &headers)?;
    cancel.cancel();
    let err = file
        .fetch(&replay, &headers)
        .err()
        .ok_or("expected cancellation")?;
    assert_eq!(
        err.get_ref().and_then(|e| e.downcast_ref::<Error>()),
        Some(&Error::Cancelled)
    );
    replay.finish()
}
#[test]
fn media_errors_and_scope() -> Test {
    let page = "https://icedrive.net/file/42";
    let api = "https://apis.icedrive.net/v3/webapp/download-multi&items=file-42&public=1";
    let landing = |target: &str| {
        Step::get(
            api,
            &format!(r#"{{"urls":[{{"filename":"a","url":"{target}"}}]}}"#),
        )
        .header("x-requested-with", "XMLHttpRequest")
    };
    for url in [
        "https://icedrive.net.invalid/media",
        "https://media.soundgasm.net/sounds/abc.mp3",
        "https://localhost/file",
        "https://user:password@icedrive.net/file",
    ] {
        denied(page, vec![landing(url)], Error::Refused)?;
    }
    let target = "https://cdn.icedrive.net/file";
    for code in [403, 404] {
        let replay = Replay::new(vec![
            landing(target),
            Step::get(target, "").response(code, "expired"),
        ]);
        let file = File::open(&replay, &Url::parse(page)?, &CancelToken::default())?;
        let err = file
            .fetch(&replay, &HeaderMap::new())
            .err()
            .ok_or("expected expired media")?;
        assert_eq!(
            err.get_ref().and_then(|e| e.downcast_ref::<Error>()),
            Some(&Error::Unavailable(3600))
        );
        replay.finish()?;
    }
    Ok(())
}
#[test]
fn restricted_check_and_non_resumable_fetch() -> Test {
    let page = "https://www.sendspace.com/file/abc";
    let replay = Replay::new(vec![Step::get(page, r#"<input name="filepassword">"#)]);
    let info = check_with(&replay, &Url::parse(page)?, &CancelToken::default())?;
    assert!(info.available);
    assert_eq!(info.restriction, Some(Error::Password));
    replay.finish()?;
    let page = "https://www.4sync.com/file/abc";
    let replay = Replay::new(vec![
        Step::get(page, r#""https://fs.4sync.com/download/test""#).cookie("4langcookie=en"),
        Step::media("https://fs.4sync.com/download/test").cookie("4langcookie=en"),
    ]);
    let file = File::open(&replay, &Url::parse(page)?, &CancelToken::default())?;
    file.fetch(
        &replay,
        &super::headers(&[("range", "bytes=1-"), ("if-range", "etag")])?,
    )?;
    replay.finish()
}

#[test]
fn streamtape_robot_concatenation() -> Test {
    let url = "https://streamtape.com/v/abc";
    let html = "<div>id=abc&expires=42&ip=ip&token=DECOY</div><script>document.getElementById('robotlink').innerHTML = '//streamtape.com/get_video?id=abc' + ('xyz&expires=42&ip=ip&token=REAL').substring(1).substring(2);</script>";
    let replay = Replay::new(vec![
        Step::get(url, html),
        Step::media("https://streamtape.com/get_video?id=abc&expires=42&ip=ip&token=REAL&stream=1")
            .header("range", "bytes=0-")
            .header("referer", url),
    ]);
    let file = File::open(&replay, &Url::parse(url)?, &CancelToken::default())?;
    file.fetch(&replay, &HeaderMap::new())?;
    replay.finish()
}
