use super::{
    Api, Duration, Error, HeaderMap, HeaderValue, LOOPBACK_VAR, Net, Response, Url, header,
    hostweb, io, validate,
};

pub(super) struct Pages(pub Net);

impl Api for Pages {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.0.get(url, headers, cookie)
    }
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let (site, method) = match url.host_str() {
            Some("www.picdrop.com") if url.path().starts_with("/api/download/") => {
                ("picdrop.com", http::Method::PUT)
            }
            Some(host)
                if headers.contains_key("x-csrf-token")
                    && url.path().ends_with("/download/create") =>
            {
                let site = ["bestfile.io", "zippyshare.day"]
                    .into_iter()
                    .find(|d| super::on_domain(host, d))
                    .ok_or_else(|| io::Error::other(Error::InvalidUrl))?;
                (site, http::Method::POST)
            }
            _ => return self.0.post(url, headers, body, cookie),
        };
        validate(site, url).map_err(io::Error::other)?;
        let mut target = url.clone();
        if let Some(port) = std::env::var(LOOPBACK_VAR)
            .ok()
            .and_then(|n| n.parse::<u16>().ok())
            .filter(|p| *p != 0)
        {
            target = Url::parse(&format!(
                "http://127.0.0.1:{port}{}",
                &url[url::Position::BeforePath..]
            ))
            .map_err(io::Error::other)?;
        }
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .spawn_scoped(scope, move || {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()?
                        .block_on(request(method, target, body, headers, cookie))
                })?
                .join()
                .map_err(|_| io::Error::other(Error::Network))?
        })
    }
}
async fn request(
    method: http::Method,
    url: Url,
    body: String,
    headers: &HeaderMap,
    cookie: Option<HeaderValue>,
) -> io::Result<Response> {
    let failed = |_: reqwest::Error| io::Error::other(Error::Network);
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(30))
        .user_agent(hostweb::UA)
        .build()
        .map_err(failed)?;
    let mut req = client
        .request(method, url)
        .body(body)
        .headers(headers.clone())
        .header(header::ACCEPT_ENCODING, "identity");
    if let Some(c) = cookie {
        req = req.header(header::COOKIE, c);
    }
    let mut r = req.send().await.map_err(failed)?;
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > 4 << 20 {
            return Err(io::Error::other(Error::Protocol));
        }
        body.extend_from_slice(&chunk);
    }
    let mut response = Response::new(Box::new(io::Cursor::new(body)));
    *response.status_mut() = r.status();
    *response.headers_mut() = r.headers().clone();
    Ok(response)
}

use super::{first, rx, wait};

pub(super) fn direct(h: &HeaderMap) -> bool {
    let mime = h
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    !rx!(r"html|json|xml").is_match(mime)
        && (h.contains_key(header::CONTENT_DISPOSITION)
            || rx!(r"^(?:application/|image/|audio/|video/)").is_match(mime))
}
pub(super) fn filename(value: &str) -> Option<String> {
    first(rx!(r#"filename\*\s*=\s*UTF-8''([^;]+)"#), value)
        .and_then(crate::hostweb::text::url_name)
        .or_else(|| first(rx!(r#"filename\s*=\s*"?([^";]+)"#), value).map(str::to_owned))
}
pub(super) fn errors(site: &str, s: &str) -> Result<(), Error> {
    let challenge = rx!(
        r#"captcha_required|name="recaptcha2"|/cdn-cgi/challenge-platform/|g-recaptcha-response|cf-turnstile-response"#
    );
    if site != "vexfile.com" && challenge.is_match(s) {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium only|premium account required|login required|account required").is_match(s) {
        return Err(Error::AccountRequired);
    }
    match site {
        "edisk.cz" if rx!(r#"id="error_msg"|Tento soubor již neexistuje|This file does not exist"#).is_match(s) => Err(Error::NotFound),
        "dropnshare.me" if rx!(r"Datei nicht gefunden|DIE DATEI EXISTIERT LEIDER NICHT MEHR|Datei gesperrt|Entweder wurde die Datei|Take Down-Meldung").is_match(s) => Err(Error::NotFound),
        "dropnshare.me" if s.contains("Serverprobleme") => Err(wait(900)),
        "dropnshare.me" if s.contains("kein Server zum Download") => Err(wait(600)),
        "dropnshare.me" if rx!(r"freien Downloadslots|503 - Service Temporarily Unavailable|Download-Fehler").is_match(s) => Err(wait(300)),
        "gxplayer.xyz" if s.contains("Video is not found") => Err(Error::NotFound),
        "sugarsync.com" if rx!(r#"error_no_public"|error_msg""#).is_match(s) => Err(Error::NotFound),
        "emuparadise.me" if s.contains("Unforunately this file has been removed") => Err(Error::NotFound),
        "old-games.com" if rx!(r"Download limit exceeded").is_match(s) => Err(Error::RateLimited(None)),
        "filehippo.com" if rx!(r"404 Error|Sorry the page you requested could not be found|Sorry an error occurred processing your request").is_match(s) => Err(Error::NotFound),
        "recu.me" if rx!(r"shall_signin|shall_subscribe").is_match(s) => Err(wait(600)),
        "recu.me" if rx!(r"RecuSec Access Forbidden|Hey dude, you want to break my site|Sorry guys, but due to the high load").is_match(s) => Err(wait(300)),
        "webshare.cz" if rx!(r"FILE_INFO_FATAL_1\b|Požadovaný soubor nebyl nalezen|Requested file not found").is_match(s) => Err(Error::NotFound),
        "webshare.cz" if s.contains("FILE_LINK_FATAL_4") => Err(wait(300)),
        "webshare.cz" if s.contains("FILE_LINK_FATAL_5") => Err(wait(180)),
        "webshare.cz" if rx!(r"<status>FATAL|FILE_INFO_FATAL_2|FILE_LINK_FATAL_3|<password>1</password>").is_match(s) => Err(Error::Restricted),
        _ => Ok(()),
    }
}
