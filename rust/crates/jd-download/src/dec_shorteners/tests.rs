use super::*;
use crate::{hostweb::fixture::Fixture, probe::Response};
use std::{fs, io, sync::Mutex};
type Test = Result<(), Box<dyn std::error::Error>>;
struct Offline {
    fixture: Fixture,
    waited: Mutex<Duration>,
}
impl Api for Offline {
    fn get(&self, u: &Url, h: &HeaderMap, c: Option<HeaderValue>) -> io::Result<Response> {
        self.fixture.get(u, h, c)
    }
    fn post(
        &self,
        u: &Url,
        h: &HeaderMap,
        data: String,
        c: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if u.path() == "/links/go" {
            assert_eq!(
                h.get("x-requested-with"),
                Some(&HeaderValue::from_static("XMLHttpRequest"))
            );
            assert_eq!(
                h.get("origin").and_then(|s| s.to_str().ok()),
                Some(u.origin().ascii_serialization().as_str())
            );
            if data.contains("_csrfToken") {
                assert_eq!(
                    h.get("x-csrf-token"),
                    Some(&HeaderValue::from_static("secret"))
                );
                assert_eq!(
                    data,
                    "_csrfToken=secret&_Token%5Bfields%5D=a%2Bb+%26amp%3B+c"
                );
            }
        }
        self.fixture.post(u, h, data, c)
    }
    fn pause(&self, d: Duration) {
        if let Ok(mut t) = self.waited.lock() {
            *t += d;
        }
    }
}
fn replay(path: &str, routes: &str, bodies: &[&str]) -> Result<(String, Duration), Error> {
    let dir = tempfile::tempdir().map_err(|_| Error::Io)?;
    fs::write(dir.path().join("routes.txt"), routes).map_err(|_| Error::Io)?;
    for (i, s) in bodies.iter().enumerate() {
        fs::write(dir.path().join(i.to_string()), s).map_err(|_| Error::Io)?;
    }
    let api = Offline {
        fixture: Fixture::new(dir.path().to_owned()),
        waited: Mutex::default(),
    };
    let url = target(&format!("https://{path}"), None)?;
    let out = run(&url, &Options::default(), &CancelToken::default(), &api)?;
    assert_eq!(out.items.len(), 1);
    let waited = *api.waited.lock().map_err(|_| Error::Io)?;
    Ok((
        out.items
            .first()
            .ok_or(Error::Empty)?
            .url
            .as_str()
            .to_owned(),
        waited,
    ))
}

#[test]
fn annotations() -> Test {
    assert_eq!(ALL_DOMAINS.len(), 406);
    assert!(ALL_DOMAINS.windows(2).all(|p| p[0] < p[1]));
    for d in ALL_DOMAINS {
        let path = match *d {
            "shurt.pw" => "u/Ab123",
            "google.com" => "share.google?q=Ab123",
            "ouo.today" => "?s=https://example.org",
            _ => "Ab123",
        };
        let u = Url::parse(&format!("https://{d}/{path}"))?;
        assert_eq!(site_host(&u), Some(*d), "{u}");
        assert!(is_container(&u) && link_id(&u).is_some(), "{u}");
    }
    for raw in [
        "evil.ouo.io/abcd",
        "www.uskip.me/abc",
        "foo@goo.gl/Ab1",
        "shink.me/abc",
        "ouo.io/abc",
        "short.am/login",
        "shurt.pw/A1",
        "shortxlinks.in/contact",
        "goo.gl:123/a",
        "google.com/search?q=hi",
        "fakegoo.gl/abc",
        "exe.io/full",
        "shortpay.org/X",
    ] {
        assert!(
            !is_container(&Url::parse(&format!("https://{raw}"))?),
            "{raw}"
        );
    }
    for (raw, id) in [
        ("pwrpa.cc/A1", "uii.io://A1"),
        ("en.shrinke.me/Abc", "shrinkme.click://Abc"),
        ("linksly.co/A1", "go.linksly.co://A1"),
        ("bcvc.live/12345", "bc.vc://12345"),
        ("shink.in/s/Ab123", "shink.me://s/Ab123"),
    ] {
        assert_eq!(
            link_id(&Url::parse(&format!("http://{raw}#frag"))?).as_deref(),
            Some(id)
        );
    }
    Ok(())
}

const FINAL: &str = "https://example.org/file";
const GO: &str = r#"<form method="post" id="go-link" action="/links/go"><input type="hidden" name="_csrfToken" value="secret"><input value="a+b &amp; c" name="_Token[fields]"></form>"#;
const RESULT: &str = r#"{"url":"https:\/\/example.org\/file"}"#;
#[test]
fn adlinkfly() -> Test {
    let routes = "GET /Ab123 -> 200 text/html 0 set-cookie:id=123
POST /before c:id=123 q:stage=yes -> 200 text/html 1
POST /links/go c:id=123 q:_csrfToken=secret -> 200 application/json 2";
    let form = format!(
        r#"<script>var app_vars={{"counter_value":"2","captcha_shortlink":"no","captcha_type":"recaptcha"}}</script>{GO}"#
    );
    let result = replay(
        "exe.io/Ab123",
        routes,
        &[
            r#"<form method="post" id="before-captcha" action="/before"><input name="stage" value="yes"></form>"#,
            &form,
            RESULT,
        ],
    )?;
    assert_eq!(result, (FINAL.to_owned(), Duration::from_secs(3)));
    Ok(())
}
#[test]
fn redirects() -> Test {
    for host in [
        "goo.gl",
        "share.google",
        "tinyurl.com",
        "gourl.us",
        "ouo.io",
        "adf.ly",
        "bc.vc",
        "exe.io",
    ] {
        assert_eq!(
            replay(
                &format!("{host}/Ab123"),
                "GET /Ab123 -> 302 text/html redirect:https://example.org/file",
                &[]
            )?
            .0,
            FINAL
        );
    }
    Ok(())
}
#[test]
fn embedded_and_ysmm() -> Test {
    let encoded = STANDARD.encode(FINAL);
    for path in [
        format!("try2link.com/full?api=abc&url={encoded}"),
        format!("uii.io/full?api=abc&url={encoded}&type=1"),
        format!("ouo.today/?cr={encoded}"),
        format!("adf.ly/redirecting/{encoded}"),
        format!("bc.vc/123/{FINAL}"),
        format!("ouo.press/s/Ab123?s={FINAL}"),
    ] {
        assert_eq!(replay(&path, "", &[])?.0, FINAL);
    }
    let routes = "GET /Ab123 -> 200 text/html 0";
    let pages = [
        "var ysmm = 'e=HkhX0ee5HlhX4ee5HlhX0ee0HlhX4ee5HlhX4ee0GlhX0ZdsHlBmzZOvic8mvcZvX5hShZbsXB';",
    ];
    assert_eq!(replay("adf.ly/Ab123", routes, &pages)?.0, FINAL);
    Ok(())
}
#[test]
fn callbacks() -> Test {
    assert_eq!(
        replay(
            "sh.st/Ab123",
            "GET /Ab123 -> 200 text/html 0\nPOST /cb q:adSessionId=ABC -> 200 application/json 1",
            &[
                "callbackUrl:'/cb',sessionId:'ABC',seconds:2",
                r#"reqwest_123({"destinationUrl":"https://example.org/file"})"#
            ]
        )?,
        (FINAL.to_owned(), Duration::from_millis(2002))
    );
    let routes = "GET /Ab123 -> 200 text/html 0
POST /ln.php c:_kei_=1 q:xdf[jki]=ABC q:ojk=jfhg -> 200 application/json 1";
    let pages = [
        "let tkn = 'ABC'; let xyz = '12345678901234567890123456789012';",
        &format!(
            r#"{{"message":{{"url":"https://ouo.today/?cr={}"}}}}"#,
            STANDARD.encode(FINAL)
        ),
    ];
    assert_eq!(replay("bc.vc/Ab123", routes, &pages)?.0, FINAL);
    let routes = "GET /Ab123 -> 200 text/html 0
GET /serve/click/ q:id=Ab123 -> 302 text/html redirect:https://example.org/file";
    let pages = [r#"var click_url = "https://adfoc.us/serve/click/?id=Ab123";"#];
    assert_eq!(replay("adfoc.us/Ab123", routes, &pages)?.0, FINAL);
    let routes = "GET /btn/Ab123 -> 200 text/html 0
POST /v3/api/prototype/init q:uri=https://adshnk.com/Ab123 -> 200 application/json 1";
    let pages = [
        "init",
        r#"{"0":{"destination":"https://example.org/file"}}"#,
    ];
    assert_eq!(replay("adshnk.com/btn/Ab123", routes, &pages)?.0, FINAL);
    Ok(())
}
#[test]
fn form_sequences() -> Test {
    for host in ["ouo.io", "shink.me", "short.am"] {
        let result = replay(
            &format!("{host}/Ab123"),
            "GET /Ab123 -> 200 text/html 0\nPOST /skip -> 200 text/html 1\nPOST /next -> 200 text/html 2",
            &[
                "<form id='skip' action='/skip'></form>",
                "<form id='skip' action='/next'>Get Link</form>",
                "window.location.replace('https://example.org/file')",
            ],
        )?;
        assert_eq!(result.0, FINAL);
        if host == "short.am" {
            assert_eq!(result.1, Duration::from_millis(8123));
        }
    }
    assert_eq!(
        replay(
            "gourl.us/Ab123",
            "GET /Ab123 -> 200 text/html 0\nGET /interstitualAdTop.php q:url=4 -> 200 text/html 1",
            &[
                "<frame src='interstitualAdTop.php?url=4'>",
                "<a href='https://example.org/file' class='a'>skip advert</a>"
            ]
        )?
        .0,
        FINAL
    );
    let routes = "GET /Ab123 -> 200 text/html 0
POST /alias -> 200 application/json 1
POST /next q:speed_token=test -> 200 text/html 2
POST /verify -> 200 application/json 3";
    let pages = [
        "<form action='/alias'><input name='alias'></form>",
        r#"{"data":{"next_page":"/next","speed_token":"test"}}"#,
        "<form id='form' action='/verify'></form>",
        r#"{"data":{"final":"https://example.org/file"}}"#,
    ];
    assert_eq!(replay("shrtfly.vip/Ab123", routes, &pages)?.0, FINAL);
    Ok(())
}
#[test]
fn errors() -> Test {
    for marker in [
        "g-recaptcha",
        "h-captcha",
        "cf-turnstile",
        "\"captcha_shortlink\":\"yes\"",
        "app_vars['captcha_type']='turnstile'",
        "displayCaptcha: true",
    ] {
        assert_eq!(
            replay(
                "exe.io/Ab123",
                "GET /Ab123 -> 200 text/html 0",
                &[&format!("{marker}{GO}")]
            ),
            Err(Error::CaptchaRequired)
        );
    }
    for (code, body, err) in [
        (404, "", Error::NotFound),
        (403, "", Error::NotFound),
        (429, "", Error::RateLimited(None)),
        (200, "", Error::Empty),
        (200, "unknown", Error::Unsupported),
        (
            200,
            "<form action='https://example.org/links/go'></form>",
            Error::Unsupported,
        ),
    ] {
        assert_eq!(
            replay(
                "exe.io/Ab123",
                &format!("GET /Ab123 -> {code} text/html 0"),
                &[body]
            ),
            Err(err)
        );
    }
    let cancel = CancelToken::default();
    cancel.cancel();
    assert_eq!(
        crawl(
            &Url::parse("https://exe.io/Ab123")?,
            &Options::default(),
            &cancel
        ),
        Err(Error::Cancelled)
    );
    Ok(())
}

#[test]
fn landing_pages() -> Test {
    let routes = "GET /Ab123 -> 200 text/html 0
POST /Ab123 q:validator42=true -> 200 text/html 1
POST /go -> 200 text/html 2
GET /next -> 200 text/html 3
POST /links/go -> 200 application/json 4";
    let pages = [
        "Step: 1/2 el.name = 'validator42'; startingSeconds = 12;",
        "<form name='tp' action='/go'></form>",
        "<a href='https://ez4short.com/next' id='go_d2'>next</a>",
        GO,
        RESULT,
    ];
    assert_eq!(
        replay("ez4short.com/Ab123", routes, &pages)?,
        (FINAL.to_owned(), Duration::from_secs(8))
    );
    let routes = "GET /Ab123 -> 200 text/html 0
POST /landing -> 200 text/html 1
GET /next q:safelink_redirect=1 -> 200 text/html 2
POST /links/go -> 200 application/json 3";
    let pages = [
        "<form id='landing' action='/landing'></form>",
        "let wpsafelinkCount = 1; window.open('https://arlinks.in/next?safelink_redirect=1')",
        GO,
        RESULT,
    ];
    assert_eq!(
        replay("arlinks.in/Ab123", routes, &pages)?,
        (FINAL.to_owned(), Duration::from_secs(1))
    );
    let encoded = STANDARD.encode("https://example.org/?d=MTIz");
    let routes = format!(
        "GET /Ab123 -> 302 text/html redirect:https://example.org/?k={encoded}\nGET /Ab123/ q:d=123 -> 200 text/html 0\nPOST /links/go -> 200 application/json 1"
    );
    for host in ["miklpro.com", "try2link.com"] {
        assert_eq!(
            replay(&format!("{host}/Ab123"), &routes, &[GO, RESULT])?.0,
            FINAL
        );
    }
    Ok(())
}
