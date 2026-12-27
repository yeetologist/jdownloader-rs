use super::{
    ALL_DOMAINS, Api, Duration, Error, File, HeaderMap, HeaderValue, LOOPBACK_VAR, Method, Page,
    Response, Scope, Url, Value, Web, decode, delay, first, header, hostweb, io, json, on_domain,
    rx,
};
use std::io::Read;
pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    macro_rules! routes {
        ($($domain:literal),*) => {
            match site {
                $($domain => |h| on_domain(h, $domain),)*
                "lixstream.com" => |h| h == "api.lixstreamingcaio.com",
                _ => |_| false,
            }
        };
    }
    routes!(
        "upload.city",
        "novelcool.com",
        "vidsonic.net",
        "bibeltv.de",
        "filestore.to",
        "slideshare.net",
        "9cloud.us",
        "stackstorage.com",
        "idrive.com",
        "wrzuta.net",
        "zerofs.link",
        "streamup.ws",
        "vizey.co",
        "uploadcafe.com",
        "windfiles.com"
    )
}
fn allowed(site: &str, h: &str) -> bool {
    pages(site)(h)
        || match site {
            "slideshare.net" => on_domain(h, "slidesharecdn.com"),
            "idrive.com" => on_domain(h, "evssync.com"),
            "lixstream.com" => on_domain(h, "luxsmab.com"),
            _ => false,
        }
}
pub(super) fn scope() -> Scope {
    Scope {
        label: "Wave4E",
        loopback_var: LOOPBACK_VAR,
        plain_media: false,
        media: |h| ALL_DOMAINS.iter().any(|s| allowed(s, h)),
    }
}
pub(super) fn checked(site: &str, url: &Url) -> Result<(), Error> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.host_str().is_some_and(|h| allowed(site, h))
    {
        return Err(Error::InvalidUrl);
    }
    if rx!(r"\.(m3u8|mpd)$").is_match(url.path()) {
        return Err(Error::Unsupported);
    }
    Ok(())
}
pub(super) fn join(base: &Url, s: &str) -> Result<Url, Error> {
    if s.trim().is_empty() {
        return Err(Error::Protocol);
    }
    base.join(&decode(s.trim())).map_err(|_| Error::InvalidUrl)
}
pub(super) fn status(code: u16) -> Result<(), Error> {
    match code {
        200..=299 => Ok(()),
        401 | 412 => Err(Error::AccountRequired),
        403 | 451 => Err(Error::Restricted),
        404 | 410 => Err(Error::NotFound),
        429 | 503 => Err(Error::RateLimited(None)),
        500..=599 => Err(Error::Network),
        _ => Err(Error::Protocol),
    }
}
pub(super) fn restrictions(b: &str) -> Result<(), Error> {
    if rx!(r"cf-chl-|challenge-platform|cf-turnstile|g-recaptcha|h-captcha|down_2Form").is_match(b)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(
        r"premium[ -]only|account required|the current file is larger than|(?:important|box)[_-]notice"
    ).is_match(b) {
        return Err(Error::AccountRequired);
    }
    if rx!(r#"name=["'](?:pwd|password)["']|/share/pwd/\?shareId=|Please get the correct password"#)
        .is_match(b)
    {
        return Err(Error::Restricted);
    }
    if let Some(m) = first(
        rx!(r"You cannot download until (\d+)(?:\s|&nbsp;)+minutes?"),
        b,
    ) {
        return Err(delay(
            m.parse::<u64>()
                .map_err(|_| Error::Protocol)?
                .saturating_mul(60),
        ));
    }
    if let Some(c) = rx!(r"(\d+) Mins? (\d+) Second").captures(b) {
        let min = c[1].parse::<u64>().map_err(|_| Error::Protocol)?;
        return Err(delay(
            min.saturating_mul(60)
                .saturating_add(c[2].parse().map_err(|_| Error::Protocol)?),
        ));
    }
    if rx!(r"You have downloaded|daily limit|Too many requests").is_match(b) {
        return Err(Error::RateLimited(None));
    }
    Ok(())
}
pub(super) fn validate(p: Page) -> Result<Page, Error> {
    if p.status == 403 {
        restrictions(&p.body)?;
    }
    status(p.status)?;
    if rx!(r"cf-chl-|challenge-platform").is_match(&p.body) {
        return Err(Error::CaptchaRequired);
    }
    Ok(p)
}
pub(super) fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    validate(web.page(Method::Get, url)?)
}

impl File {
    pub(super) fn download(&self, api: &dyn Api, headers: &HeaderMap) -> Result<Response, Error> {
        let mut url = self.media.clone();
        let mut post = self.post.as_ref();
        let mut jar = self.cookies.clone();
        for _ in 0..=5 {
            if self.cancel.is_cancelled() {
                return Err(Error::Cancelled);
            }
            checked(self.info.site, &url)?;
            let mut request = headers.clone();
            let mut referer = self.referer.clone();
            referer.set_fragment(None);
            if referer.origin() != url.origin() {
                referer.set_path("/");
                referer.set_query(None);
            }
            request.insert(
                header::REFERER,
                HeaderValue::from_str(referer.as_str()).map_err(|_| Error::Protocol)?,
            );
            request.remove(header::COOKIE);
            request.remove(header::AUTHORIZATION);
            let cookie = jar.header_for(&url);
            let response = if let Some(body) = post {
                request.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/x-www-form-urlencoded"),
                );
                api.post(&url, &request, body.clone(), cookie)
            } else {
                api.get(&url, &request, cookie)
            }
            .map_err(|_| Error::Network)?;
            jar.absorb(&url, response.headers());
            if let Some(wait) = crate::retry::response_delay(&response) {
                return Err(delay(wait));
            }
            if let Some(next) = hostweb::redirect(response.status(), response.headers(), &url) {
                let next = next?;
                if !matches!(response.status().as_u16(), 307 | 308) {
                    post = None;
                }
                if post.is_some() && url.origin() != next.origin() {
                    return Err(Error::InvalidUrl);
                }
                url = next;
                continue;
            }
            return media_response(self.info.site, response);
        }
        Err(Error::Protocol)
    }
}
pub(super) fn media_response(site: &str, response: Response) -> Result<Response, Error> {
    let code = response.status().as_u16();
    if code == 416 {
        return Ok(response);
    }
    if matches!(site, "9cloud.us" | "slideshare.net") && matches!(code, 403 | 404) {
        return Err(delay(3600));
    }
    status(code)?;
    if !matches!(code, 200 | 206) {
        return Err(Error::Protocol);
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("mpegurl") || mime.contains("dash+xml") {
        return Err(Error::Unsupported);
    }
    if mime.contains("html")
        || mime.contains("json")
        || mime.contains("xml")
        || mime.starts_with("text/")
    {
        restrictions(&hostweb::read_text(response)?)?;
        return Err(Error::Protocol);
    }
    let (parts, mut body) = response.into_parts();
    let mut prefix = Vec::new();
    body.by_ref()
        .take(512)
        .read_to_end(&mut prefix)
        .map_err(|_| Error::Io)?;
    let s = String::from_utf8_lossy(&prefix);
    if rx!(r"^\s*\x{feff}?\s*(?:#EXTM3U|<MPD\b)").is_match(&s) {
        return Err(Error::Unsupported);
    }
    if rx!(r"^\s*\x{feff}?\s*<(?:!doctype\s+html|html|head|body|script)\b").is_match(&s) {
        return Err(Error::Protocol);
    }
    Ok(http::Response::from_parts(
        parts,
        Box::new(io::Cursor::new(prefix).chain(body)),
    ))
}

pub(super) fn special(
    w: &Web<'_>,
    site: &str,
    url: &Url,
    method: http::Method,
    mut headers: HeaderMap,
    body: String,
) -> Result<Response, Error> {
    w.check()?;
    checked(site, url)?;
    if let Some(cookie) = w.cookies().header_for(url) {
        headers.insert(header::COOKIE, cookie);
    }
    let mut target = url.clone();
    if let Some(port) = std::env::var(LOOPBACK_VAR)
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|p| *p != 0)
    {
        target = Url::parse(&format!(
            "http://127.0.0.1:{port}{}",
            &url[url::Position::BeforePath..]
        ))
        .map_err(|_| Error::InvalidUrl)?;
    }
    let r = std::thread::Builder::new()
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Error::Io)?
                .block_on(async move {
                    let client = reqwest::Client::builder()
                        .no_proxy()
                        .redirect(reqwest::redirect::Policy::none())
                        .retry(reqwest::retry::never())
                        .timeout(Duration::from_secs(30))
                        .user_agent(hostweb::UA)
                        .build()
                        .map_err(|_| Error::Network)?;
                    let mut reply = client
                        .request(method, target)
                        .headers(headers)
                        .body(body)
                        .send()
                        .await
                        .map_err(|_| Error::Network)?;
                    let mut out = Response::new(Box::new(io::empty()));
                    *out.status_mut() = reply.status();
                    *out.headers_mut() = reply.headers().clone();
                    let mut data = Vec::new();
                    while let Some(c) = reply.chunk().await.map_err(|_| Error::Network)? {
                        if data.len() + c.len() > 4 << 20 {
                            return Err(Error::Protocol);
                        }
                        data.extend_from_slice(&c);
                    }
                    *out.body_mut() = Box::new(io::Cursor::new(data));
                    Ok(out)
                })
        })
        .map_err(|_| Error::Io)?
        .join()
        .map_err(|_| Error::Io)??;
    w.check()?;
    if let Some(wait) = crate::retry::response_delay(&r) {
        return Err(delay(wait));
    }
    Ok(r)
}
pub(super) fn special_json(w: &Web<'_>, url: &Url, headers: &HeaderMap) -> Result<Value, Error> {
    let r = special(
        w,
        "stackstorage.com",
        url,
        http::Method::GET,
        headers.clone(),
        String::new(),
    )?;
    status(r.status().as_u16())?;
    json(&hostweb::read_text(r)?)
}
