use super::*;
use std::{
    collections::{HashSet, VecDeque},
    io::{Cursor, Read},
    sync::Mutex,
    time::Duration,
};

type Test = Result<(), Box<dyn std::error::Error>>;

struct Mock {
    steps: Mutex<VecDeque<Step>>,
    elapsed: Mutex<Duration>,
}
type Step = (&'static str, &'static str, &'static str);

impl Mock {
    fn new(steps: &[Step]) -> Self {
        Self {
            steps: Mutex::new(steps.iter().copied().collect()),
            elapsed: Mutex::default(),
        }
    }
    fn reply(
        &self,
        url: &Url,
        post: Option<&str>,
        headers: &HeaderMap,
        cookie: Option<&HeaderValue>,
    ) -> io::Result<Response> {
        let (path, expected, text) = self
            .steps
            .lock()
            .map_err(|_| io::Error::other("lock"))?
            .pop_front()
            .ok_or_else(|| io::Error::other(format!("unexpected {url}")))?;
        assert_eq!(&url[url::Position::BeforePath..], path);
        if expected == "GET" {
            assert!(post.is_none());
        } else {
            assert!(
                post.is_some_and(|s| s.contains(expected)),
                "{post:?} missing {expected}"
            );
        }
        if path.ends_with("/download/create") {
            assert_eq!(headers["x-csrf-token"], "test");
            assert_eq!(cookie.and_then(|v| v.to_str().ok()), Some("session=test"));
        }
        let mut response = http::Response::builder();
        let mime = match text {
            "bytes" => "application/octet-stream",
            "missing" => {
                response = response.status(404);
                "text/html"
            }
            "redirect" => {
                response = response
                    .status(302)
                    .header(header::LOCATION, "https://invalid.example/test");
                "text/html"
            }
            "throttle" => {
                response = response.status(429);
                "text/plain"
            }
            _ => "text/html",
        };
        response
            .header(header::CONTENT_TYPE, mime)
            .header(header::SET_COOKIE, "session=test; Path=/")
            .body(Box::new(Cursor::new(text.as_bytes())) as crate::probe::Body)
            .map_err(io::Error::other)
    }
}
impl Api for Mock {
    fn get(&self, url: &Url, h: &HeaderMap, c: Option<HeaderValue>) -> io::Result<Response> {
        self.reply(url, None, h, c.as_ref())
    }
    fn post(
        &self,
        url: &Url,
        h: &HeaderMap,
        body: String,
        c: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.reply(url, Some(&body), h, c.as_ref())
    }
    fn pause(&self, duration: Duration) {
        if let Ok(mut elapsed) = self.elapsed.lock() {
            *elapsed += duration;
        }
    }
}

struct Case {
    input: &'static str,
    canonical: &'static str,
    id: &'static str,
    steps: &'static [Step],
    wait: u64,
    captcha: bool,
}
fn cases() -> Vec<Case> {
    vec![
        www_alfafile_net(),
        depositfiles_org(),
        fikper_com(),
        classic_filefactory_com(),
        filer_net(),
        shared_case(),
        nitro_case(),
        motherless_com(),
        dropmefiles_top(),
        easyupload_us(),
        gfycat_com(),
        disk_yandex_ru(),
    ]
}

fn nitro_case() -> Case {
    Case {
        input: "https://nitro.download/watch/A1",
        canonical: "https://nitroflare.com/view/A1",
        id: "nitroflare.com://A1",
        wait: 7,
        captcha: true,
        steps: &[
            (
                "/api/v2/getFileInfo?files=A1",
                "GET",
                r#"{"result":{"files":{"A1":{"status":"online","name":"file.bin","size":5}}}}"#,
            ),
            ("/view/A1", "GET", "file"),
            ("/ajax/setCookie.php", "fileId=A1", "1"),
            (
                "/view/A1",
                "goToFreePage=",
                r#"<div id="CountDownTimer" data-timer="2">"#,
            ),
            ("/ajax/randHash.php", "randHash=", "1"),
            ("/ajax/setCookie.php", "fileId=A1", "1"),
            ("/ajax/freeDownload.php", "method=startTimer&fileId=A1", "1"),
            (
                "/ajax/freeDownload.php",
                "g-recaptcha-response=proof",
                r#""https://cdn.nitro.download/data""#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}
fn www_alfafile_net() -> Case {
    Case {
        input: "http://www.alfafile.net/file/A1/clip",
        canonical: "https://alfafile.net/file/A1",
        id: "alfafile.net://A1",
        wait: 2,
        captcha: false,
        steps: &[
            (
                "/file/A1",
                "GET",
                r#"<div id="st_file_name" title="file.bin"><span class="size">5 B</span>"#,
            ),
            (
                "/download/start_timer/A1",
                "GET",
                r#"{"timer":2,"html":">2<span>s","redirect_url":"/continue"}"#,
            ),
            (
                "/continue",
                "GET",
                r#"<form action="/send" method="POST"><input name="id" value="A1"><input type="submit" value="send"></form>"#,
            ),
            (
                "/send",
                "id=A1",
                r#"<a href="https://n.alfafile.net/dl/test" class="big_button">"#,
            ),
            ("/dl/test", "GET", "bytes"),
        ],
    }
}

fn depositfiles_org() -> Case {
    Case {
        input: "http://depositfiles.org/de/files/ab",
        canonical: "https://depositfiles.com/de/files/ab",
        id: "depositfiles.com://ab",
        wait: 1,
        captcha: true,
        steps: &[
            (
                "/de/files/ab",
                "GET",
                r#"Dateiname: <b title="file.bin">file</b>Datei Groesse: <b>5 B</b>"#,
            ),
            (
                "/de/files/ab",
                "gateway_result=1&asm=0",
                "var fid = 'ab';setTimeout('show_url(1)",
            ),
            ("/get_file.php?abspeed=0&fid=ab", "GET", "ok"),
            (
                "/get_file.php?fid=ab&g-recaptcha-response=null&cf-turnstile-response=proof",
                "GET",
                r#""https://fileshare1.dfiles.eu/auth/test""#,
            ),
            ("/auth/test", "GET", "bytes"),
        ],
    }
}

fn fikper_com() -> Case {
    Case {
        input: "https://fikper.com/AB/file.html",
        canonical: "https://fikper.com/AB",
        id: "fikper.com://AB",
        wait: 0,
        captcha: true,
        steps: &[
            (
                "/",
                r#""fileHashName":"AB""#,
                r#"{"name":"file.bin","size":"5","downloadToken":"t","delayTime":1000}"#,
            ),
            (
                "/",
                r#""captchaValue":"proof""#,
                r#"{"directLink":"https://dl.fikper.com/data"}"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

fn classic_filefactory_com() -> Case {
    Case {
        input: "https://classic.filefactory.com/stream/ab",
        canonical: "https://www.filefactory.com/file/ab",
        id: "filefactory.com://ab",
        wait: 3,
        captcha: false,
        steps: &[
            (
                "/file/ab",
                "GET",
                r#"{\"disp_filename\":\"file.bin\",\"size\":5,\"requestToken\":\"req\"}"#,
            ),
            (
                "/api/download/initiate",
                r#""token":"req""#,
                r#"{"error":"Wait","waitTicket":"tick","waitSeconds":3}"#,
            ),
            (
                "/api/download/initiate",
                r#""waitTicket":"tick""#,
                r#"{"downloadUrl":"https://cdn.filefactory.com/data"}"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

fn filer_net() -> Case {
    Case {
        input: "https://filer.net/app.php/dl/0123456789abcdef",
        canonical: "https://filer.net/get/0123456789abcdef",
        id: "filer.net://0123456789abcdef",
        wait: 12,
        captcha: true,
        steps: &[
            (
                "/api/status/0123456789abcdef.json",
                "GET",
                r#"{"data":{"file_hash":"0123456789abcdef","file_name":"file.bin","file_size":5}}"#,
            ),
            (
                "/api/file/0123456789abcdef",
                "GET",
                r#"{"premiumOnly":false}"#,
            ),
            (
                "/api/file/request/0123456789abcdef?hCaptchaToken=proof",
                "GET",
                r#"{"t":"test","wt":2}"#,
            ),
            (
                "/api/file/download",
                r#""ticket":"test""#,
                r#"{"downloadUrl":"https://dl.filer.net/data"}"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

fn shared_case() -> Case {
    Case {
        input: "https://4s.io/account/mp3/Ab_-1/music",
        canonical: "https://www.4shared.com/file/Ab_-1",
        id: "mp3_Ab_-1",
        wait: 4,
        captcha: false,
        steps: &[
            (
                "/file/Ab_-1",
                "GET",
                r#"<h1 id="fileNameText">file.bin</h1><span title="Size: 5 B"><a href="/get/Ab_-1/">"#,
            ),
            (
                "/get/Ab_-1/",
                "GET",
                r#"<a class="linkShowD3" href="https://dc1.4shared.com/data"> var c = 4;"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

fn motherless_com() -> Case {
    Case {
        input: "https://motherless.com/ABC123",
        canonical: "https://motherless.xxx/ABC123",
        id: "motherless.xxx://ABC123",
        wait: 0,
        captcha: false,
        steps: &[
            (
                "/ABC123",
                "GET",
                "mediatype='video'; __fileurl='https://cdn.motherlessmedia.com/data.mp4';",
            ),
            ("/data.mp4", "GET", "bytes"),
        ],
    }
}

fn dropmefiles_top() -> Case {
    Case {
        input: "https://dropmefiles.top/ua//ABC",
        canonical: "https://dropmefiles.top/en/ABC",
        id: "dropmefiles.com.ua://ABC",
        wait: 0,
        captcha: false,
        steps: &[
            (
                "/en/ABC",
                "GET",
                r#""Download file file.bin";<td style="font-size:70%;">5 B</td><a class="hidden-link" data-link="https://dl.dropmefiles.top/data">"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

fn easyupload_us() -> Case {
    Case {
        input: "https://easyupload.us/0123456789/preview",
        canonical: "https://easyupload.us/0123456789/file",
        id: "easyupload.us://0123456789",
        wait: 5,
        captcha: false,
        steps: &[
            (
                "/0123456789/file",
                "GET",
                r#"<p class="filebox-title mb-1">file.bin</p>File size:</strong>5 B</p><meta name="csrf-token" content="test">"#,
            ),
            (
                "/0123456789/download/create",
                "",
                r#"{"type":"success","download_link":"https://dl.easyupload.us/data"}"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

fn gfycat_com() -> Case {
    Case {
        input: "https://gfycat.com/ifr/GreenCat",
        canonical: "https://gfycat.com/GreenCat",
        id: "gfycat.com://greencat",
        wait: 0,
        captcha: false,
        steps: &[
            (
                "/GreenCat",
                "GET",
                r#"<script type="application/ld+json">{"datePublished":"2020-01-01","author":"author","headline":"title","video":{"contentUrl":"https://giant.gfycat.com/data.mp4"}}</script>"#,
            ),
            ("/data.webm", "GET", "bytes"),
            ("/data.webm", "GET", "bytes"),
        ],
    }
}

fn disk_yandex_ru() -> Case {
    Case {
        input: "https://disk.yandex.ru/public?hash=test%3A%2Ffile.bin",
        canonical: "https://disk.yandex.com/public/?hash=test%3A%2Ffile.bin",
        id: "disk.yandex.net://test:/file.bin",
        wait: 0,
        captcha: false,
        steps: &[
            (
                "/v1/disk/public/resources?public_key=test&path=%2Ffile.bin",
                "GET",
                r#"{"type":"file","name":"file.bin","size":5}"#,
            ),
            (
                "/v1/disk/public/resources/download?public_key=test&path=%2Ffile.bin",
                "GET",
                r#"{"href":"https://downloader.disk.yandex.ru/data"}"#,
            ),
            ("/data", "GET", "bytes"),
        ],
    }
}

#[test]
fn domains_and_links() -> Test {
    let mut seen = HashSet::new();
    for &d in ALL_DOMAINS {
        assert!(seen.insert(d));
        assert_eq!(d, d.to_ascii_lowercase());
        assert_eq!(
            crate::providers::host_provider(d),
            Some(crate::collection::ProviderKind::Hosts)
        );
        assert!(!crate::providers::is_media_site(d));
    }
    for case in cases() {
        let url = Url::parse(case.input)?;
        assert!(is_file(&url));
        assert_eq!(canonical(&url), Some(Url::parse(case.canonical)?));
        assert_eq!(link_id(&url).as_deref(), Some(case.id));
        let mut other = url.clone();
        other.set_host(Some(&format!("{}.invalid", url.host_str().ok_or("host")?)))?;
        assert!(!is_file(&other));
        other.set_host(url.host_str())?;
        other.set_username("bad").map_err(|()| "user")?;
        assert!(!is_file(&other));
    }
    for invalid in [
        "https://filer.net/get/short",
        "https://easyupload.us/short/file",
        "https://motherless.com/group",
        "https://nitroflare.net/view/lower",
        "https://4shared.com/folder/123",
        "https://dropmefiles.net/ab",
        "https://disk.yandex.com/public",
        "https://alfafile.net:8443/file/a",
    ] {
        assert!(!is_file(&Url::parse(invalid)?));
    }
    Ok(())
}

#[test]
fn metadata_and_transfer() -> Test {
    for case in cases() {
        let url = Url::parse(case.input)?;
        let cancel = CancelToken::default();
        let info = check_with(&Mock::new(case.steps), &url, &cancel)?;
        assert!(info.available);
        assert_eq!(info.restriction, None);
        let (name, bytes) = match site_host(&url) {
            Some("motherless.xxx") => ("ABC123.mp4", None),
            Some("gfycat.com") => ("2020-01-01_author - greencat - title.webm", None),
            _ => ("file.bin", Some(5)),
        };
        assert_eq!(info.name.as_deref(), Some(name), "{}", case.input);
        assert_eq!(info.size, bytes, "{}", case.input);
        let mock = Mock::new(case.steps);
        if case.captcha {
            assert_eq!(
                File::open(&Mock::new(case.steps), &url, &cancel).err(),
                Some(Error::Captcha)
            );
        }
        let file = File::resolve_with(&mock, &url, &cancel, case.captcha.then_some("proof"))?;
        assert_eq!(file.id(), case.id);
        assert_eq!(file.name(), Some(name));
        assert_eq!(file.size(), bytes);
        assert_eq!(
            file.resumable(),
            !matches!(file.host, Host::Alfa | Host::Fikper | Host::Nitro)
        );
        assert_eq!(
            file.max_chunks(100),
            match file.host {
                Host::Shared => 10,
                Host::Drop | Host::Disk => 20,
                _ => 1,
            }
        );
        assert_eq!(
            *mock.elapsed.lock().map_err(|_| "lock")?,
            Duration::from_secs(case.wait)
        );
        let mut content = String::new();
        file.fetch(&mock, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut content)?;
        assert_eq!(content, "bytes");
        assert!(mock.steps.lock().map_err(|_| "lock")?.is_empty());
        for text in ["redirect", "<html>failure</html>", "throttle"] {
            let (path, method, _) = case.steps.last().ok_or("steps")?;
            assert!(
                file.fetch(&Mock::new(&[(path, method, text)]), &HeaderMap::new())
                    .is_err()
            );
        }
        cancel.cancel();
        assert!(file.fetch(&mock, &HeaderMap::new()).is_err());
    }
    Ok(())
}

#[test]
fn offline_and_limits() -> Test {
    for case in cases() {
        let (path, method, _) = case.steps[0];
        let url = Url::parse(case.input)?;
        for (text, error) in [
            ("missing", Error::Missing),
            ("throttle", Error::RateLimited(300)),
            ("cf-chl-", Error::Captcha),
        ] {
            let api = Mock::new(&[(path, method, text)]);
            assert_eq!(
                File::open(&api, &url, &CancelToken::default()).err(),
                Some(error)
            );
        }
    }
    for (text, error) in [
        ("Try again in 5 minutes", Error::RateLimited(300)),
        ("No free download slots", Error::Slots),
        ("You should log in to download", Error::Account),
        ("This file is available with Premium only", Error::Premium),
        ("<input name='pass'>", Error::Password),
        ("assets/images/404.png", Error::Missing),
    ] {
        assert_eq!(api::restriction(text), Some(error));
    }
    Ok(())
}

#[test]
fn unsafe_media_and_long_waits() -> Test {
    let url = Url::parse("https://easyupload.us/0123456789/file")?;
    for link in [
        "http://dl.easyupload.us/a",
        "https://easyupload.us.invalid/a",
        "https://dl.filer.net/a",
        "https://user@easyupload.us/a",
        "https://easyupload.us:8080/a",
    ] {
        assert_eq!(
            validate(Host::Easy, &Url::parse(link)?),
            Err(Error::Invalid)
        );
    }
    let mock = Mock::new(&[]);
    let token = CancelToken::default();
    let flow = Flow::new(&mock, &url, &token, None)?;
    assert_eq!(flow.wait(121), Err(Error::RateLimited(121)));
    token.cancel();
    assert_eq!(flow.wait(1), Err(Error::Cancelled));
    Ok(())
}

#[test]
fn site_specific_restrictions() -> Test {
    let scenarios = [
        (
            www_alfafile_net(),
            "You have reached your daily downloads limit.",
            Error::RateLimited(10800),
        ),
        (
            depositfiles_org(),
            "Leider, sind alle Slots für",
            Error::Slots,
        ),
        (
            fikper_com(),
            r#"{"name":"large","size":2147483648}"#,
            Error::Account,
        ),
        (
            fikper_com(),
            r#"{"code":405,"message":"{\"remainingDelay\":\"7189\"}"}"#,
            Error::RateLimited(7189),
        ),
        (
            classic_filefactory_com(),
            r#"{"requiresPassword":true}"#,
            Error::Password,
        ),
        (
            filer_net(),
            r#"{"status":"hour download limit reached","data":{"wait":62}}"#,
            Error::RateLimited(62),
        ),
        (shared_case(), "enter a password to access", Error::Password),
        (
            nitro_case(),
            r#"{"result":{"files":{"A1":{"status":"online","premiumOnly":true}}}}"#,
            Error::Premium,
        ),
        (
            motherless_com(),
            "Here's another video instead.",
            Error::Account,
        ),
        (
            dropmefiles_top(),
            r#"<form><input name="pass"></form>"#,
            Error::Password,
        ),
        (
            easyupload_us(),
            r#"<div class="cf-turnstile"></div>"#,
            Error::Captcha,
        ),
        (gfycat_com(), "unrelated landing page", Error::Missing),
        (
            disk_yandex_ru(),
            r#"{"error":"DiskResourceDownloadLimitExceededError"}"#,
            Error::Unavailable(3600),
        ),
    ];
    for (case, body, error) in scenarios {
        let (path, method, _) = case.steps[0];
        let api = Mock::new(&[(path, method, body)]);
        assert_eq!(
            File::open(&api, &Url::parse(case.input)?, &CancelToken::default()).err(),
            Some(error),
            "{}",
            case.input
        );
    }
    Ok(())
}

#[test]
fn additional_aliases_and_legacy_forms() -> Test {
    for (url, host) in [
        ("https://dfiles.ru/ru/files/a_1", "depositfiles.com"),
        ("https://dfiles.com/files/a_1", "depositfiles.com"),
        (
            "https://filefactory.com/trafficshare/0123456789abcdef0123456789abcdef/a1/",
            "filefactory.com",
        ),
        ("https://api.4shared-china.com/download/item", "4shared.com"),
        ("https://www.4shared.com/office/abc/xyz", "4shared.com"),
        ("https://nitroflare.net/watch/ABC", "nitroflare.com"),
        ("https://dropmefiles.net/de/abc", "dropmefiles.com.ua"),
        ("https://yadi.sk/i/abc", "disk.yandex.net"),
        ("https://disk.yandex.net/public/#abc", "disk.yandex.net"),
        ("https://disk.yandex.com/d/abc/sub/file", "disk.yandex.net"),
    ] {
        assert_eq!(site_host(&Url::parse(url)?), Some(host), "{url}");
    }
    Ok(())
}
