pub(crate) mod text;

#[cfg(test)]
pub(crate) mod fixture;

#[cfg(test)]
pub(crate) mod tape;

use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{
    io::Read,
    net::IpAddr,
    time::{Duration, SystemTime},
};

pub(crate) const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:128.0) Gecko/20100101 Firefox/128.0";
const LIMIT: u64 = 4 << 20;
const MAX_REDIRECTS: usize = 5;
const MAX_COOKIES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    Invalid,
    Delayed(u64),
    Request,
    Cancelled,
}

pub(crate) trait Api: Send + Sync {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response>;
    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response>;
    fn pause(&self, wait: Duration) {
        std::thread::sleep(wait);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Scope {
    pub label: &'static str,
    pub loopback_var: &'static str,
    pub media: fn(&str) -> bool,
    pub plain_media: bool,
}

#[derive(Clone)]
pub(crate) struct Net {
    client: Client,
    loopback: Option<u16>,
    scope: Scope,
}

fn loopback(var: &str) -> Option<u16> {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|p| *p != 0)
}

impl Net {
    pub(crate) fn new(scope: Scope) -> Result<Self, Fault> {
        Ok(Self::with_client(
            Client::new().map_err(|_| Fault::Request)?,
            scope,
        ))
    }

    pub(crate) fn with_client(client: Client, scope: Scope) -> Self {
        Self {
            client,
            loopback: loopback(scope.loopback_var),
            scope,
        }
    }

    fn target(&self, url: &Url) -> std::io::Result<String> {
        let host = url.host_str().unwrap_or_default();
        let plain = self.scope.plain_media && url.scheme() == "http";
        if !(url.scheme() == "https" || plain)
            || !(self.scope.media)(host)
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(std::io::Error::other(format!(
                "{} URL rejected",
                self.scope.label
            )));
        }
        Ok(match self.loopback {
            Some(port) => {
                let mut local = format!("http://127.0.0.1:{port}{}", url.path());
                if let Some(q) = url.query() {
                    local.push('?');
                    local.push_str(q);
                }
                local
            }
            None => url.as_str().to_owned(),
        })
    }
}

impl Api for Net {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        let mut clean = headers.clone();
        let referer = clean
            .remove(header::REFERER)
            .and_then(|v| v.to_str().ok().map(str::to_owned));
        self.client.get_with_headers(
            &self.target(url)?,
            &clean,
            cookie,
            referer.as_deref(),
            Some(UA),
        )
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> std::io::Result<Response> {
        let mut clean = headers.clone();
        let referer = clean
            .remove(header::REFERER)
            .and_then(|v| v.to_str().ok().map(str::to_owned));
        if !clean.contains_key(header::CONTENT_TYPE) {
            clean.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded"),
            );
        }
        self.client.post_with_headers(
            &self.target(url)?,
            &clean,
            body,
            cookie,
            referer.as_deref(),
            Some(UA),
        )
    }
}

pub(crate) struct Page {
    pub url: Url,
    pub status: u16,
    pub body: String,
    pub html: bool,
    pub downloadable: bool,
}

pub(crate) enum Method {
    Get,
    Post(String),
}

#[derive(Clone, Debug)]
struct CookieEntry {
    name: String,
    value: String,
    domain: String,
    path: String,
    host_only: bool,
    secure: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CookieJar {
    entries: Vec<CookieEntry>,
}

fn is_ip_host(host: &str) -> bool {
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse::<IpAddr>().is_ok()
}

fn domain_matches(host: &str, domain: &str, host_only: bool) -> bool {
    let host = host.to_ascii_lowercase();
    if host_only || is_ip_host(&host) {
        return host == domain;
    }
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn default_cookie_path(url: &Url) -> String {
    let path = url.path();
    if !path.starts_with('/') {
        return "/".to_owned();
    }
    match path.rfind('/') {
        Some(idx) if idx > 0 => path[..idx].to_owned(),
        _ => "/".to_owned(),
    }
}

fn path_matches(req_path: &str, cookie_path: &str) -> bool {
    if req_path == cookie_path {
        return true;
    }
    let Some(rest) = req_path.strip_prefix(cookie_path) else {
        return false;
    };
    cookie_path.ends_with('/') || rest.starts_with('/')
}

fn valid_domain_attr(host_lc: &str, raw: &str) -> Option<String> {
    let candidate = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    if candidate.is_empty() || candidate.ends_with('.') || is_ip_host(&candidate) {
        return None;
    }
    if !candidate.contains('.') || candidate.split('.').any(str::is_empty) {
        return None;
    }
    if !domain_matches(host_lc, &candidate, false) {
        return None;
    }
    Some(candidate)
}

fn parse_set_cookie(url: &Url, host_lc: &str, raw: &str) -> Option<(CookieEntry, bool)> {
    let mut parts = raw.split(';');
    let (name, val) = parts.next()?.split_once('=')?;
    let (name, val) = (name.trim(), val.trim());
    if name.is_empty() || name.len() > 128 || val.len() > 4096 {
        return None;
    }
    let mut domain = host_lc.to_owned();
    let mut host_only = true;
    let mut path = default_cookie_path(url);
    let mut secure = false;
    let mut expired = false;
    let mut saw_max_age = false;
    for attr in parts {
        let trimmed = attr.trim();
        if trimmed.eq_ignore_ascii_case("secure") {
            secure = true;
            continue;
        }
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if k.eq_ignore_ascii_case("domain") {
            domain = valid_domain_attr(host_lc, v)?;
            host_only = false;
        } else if k.eq_ignore_ascii_case("path") && v.starts_with('/') {
            v.clone_into(&mut path);
        } else if k.eq_ignore_ascii_case("max-age") {
            if let Ok(secs) = v.parse::<i64>() {
                saw_max_age = true;
                expired = secs <= 0;
            }
        } else if k.eq_ignore_ascii_case("expires")
            && !saw_max_age
            && let Ok(ts) = httpdate::parse_http_date(v)
        {
            expired = ts <= SystemTime::now();
        }
    }
    let delete = expired || val.is_empty() || val.eq_ignore_ascii_case("deleted");
    Some((
        CookieEntry {
            name: name.to_owned(),
            value: val.to_owned(),
            domain,
            path,
            host_only,
            secure,
        },
        delete,
    ))
}

impl CookieJar {
    pub(crate) fn set_domain(&mut self, domain: &str, name: &str, value: &str) {
        let domain = domain.trim().trim_start_matches('.').to_ascii_lowercase();
        if domain.is_empty() || !domain.contains('.') || name.is_empty() {
            return;
        }
        self.entries
            .retain(|e| !(e.name == name && e.domain == domain && e.path == "/" && !e.host_only));
        if !value.is_empty() && value != "deleted" && self.entries.len() < MAX_COOKIES {
            self.entries.push(CookieEntry {
                name: name.to_owned(),
                value: value.to_owned(),
                domain,
                path: "/".to_owned(),
                host_only: false,
                secure: false,
            });
        }
    }

    pub(crate) fn absorb(&mut self, url: &Url, headers: &HeaderMap) {
        let Some(host) = url.host_str() else {
            return;
        };
        let host_lc = host.to_ascii_lowercase();
        for value in headers.get_all(header::SET_COOKIE) {
            let Ok(raw) = value.to_str() else {
                continue;
            };
            let Some((entry, delete)) = parse_set_cookie(url, &host_lc, raw) else {
                continue;
            };
            self.entries.retain(|e| {
                !(e.name == entry.name
                    && e.domain == entry.domain
                    && e.path == entry.path
                    && e.host_only == entry.host_only)
            });
            if !delete && self.entries.len() < MAX_COOKIES {
                self.entries.push(entry);
            }
        }
    }

    pub(crate) fn header_for(&self, url: &Url) -> Option<HeaderValue> {
        let host = url.host_str()?;
        let is_https = url.scheme() == "https";
        let req_path = url.path();
        let mut matched: Vec<&CookieEntry> = self
            .entries
            .iter()
            .filter(|e| {
                (!e.secure || is_https)
                    && domain_matches(host, &e.domain, e.host_only)
                    && path_matches(req_path, &e.path)
            })
            .collect();
        matched.sort_by_key(|a| std::cmp::Reverse(a.path.len()));
        let joined = matched
            .into_iter()
            .map(|e| format!("{}={}", e.name, e.value))
            .collect::<Vec<_>>()
            .join("; ");
        if joined.is_empty() {
            return None;
        }
        HeaderValue::from_str(&joined).ok()
    }
}

pub(crate) struct Session<'a, A: Api + ?Sized> {
    pub api: &'a A,
    cookies: CookieJar,
    last_url: Option<Url>,
    cancel: Option<&'a CancelToken>,
    pages: fn(&str) -> bool,
}

pub(crate) fn redirect(
    status: StatusCode,
    headers: &HeaderMap,
    base: &Url,
) -> Option<Result<Url, Fault>> {
    if !status.is_redirection() {
        return None;
    }
    let location = headers.get(header::LOCATION).and_then(|v| v.to_str().ok());
    Some(
        location
            .and_then(|l| base.join(l).ok())
            .ok_or(Fault::Invalid),
    )
}

fn page_type(headers: &HeaderMap) -> (bool, bool) {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let html = mime.contains("html");
    let text = mime.is_empty()
        || html
        || mime.contains("json")
        || mime.starts_with("text/")
        || mime.contains("javascript");
    let attachment = headers
        .get(header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("attachment"));
    (
        html,
        !html && (!text || attachment && !mime.contains("json")),
    )
}

pub(crate) fn read_text(response: Response) -> Result<String, Fault> {
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Fault::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Fault::Invalid);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

impl<'a, A: Api + ?Sized> Session<'a, A> {
    pub(crate) fn new(
        api: &'a A,
        cancel: Option<&'a CancelToken>,
        pages: fn(&str) -> bool,
    ) -> Self {
        Self {
            api,
            cookies: CookieJar::default(),
            last_url: None,
            cancel,
            pages,
        }
    }

    pub(crate) fn check(&self) -> Result<(), Fault> {
        if self.cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(Fault::Cancelled);
        }
        Ok(())
    }

    pub(crate) fn pause(&self, seconds: u64) -> Result<(), Fault> {
        for _ in 0..seconds.saturating_mul(4) {
            self.check()?;
            self.api.pause(Duration::from_millis(250));
        }
        self.check()
    }

    pub(crate) fn seed_domain(&mut self, domain: &str, name: &str, value: &str) {
        self.cookies.set_domain(domain, name, value);
    }

    pub(crate) fn cookies(&self) -> CookieJar {
        self.cookies.clone()
    }

    pub(crate) fn last_url(&self) -> Option<&Url> {
        self.last_url.as_ref()
    }

    pub(crate) fn set_last_url(&mut self, url: Option<Url>) {
        self.last_url = url;
    }

    pub(crate) fn page(&mut self, method: Method, start: &Url) -> Result<Page, Fault> {
        self.page_with_headers(method, start, &HeaderMap::new())
    }

    pub(crate) fn page_with_headers(
        &mut self,
        method: Method,
        start: &Url,
        extra: &HeaderMap,
    ) -> Result<Page, Fault> {
        let mut url = start.clone();
        let mut method = method;
        let mut headers = extra.clone();
        let is_xhr = is_xhr_request(&headers);
        let mut hop_referer = self.last_url.clone();
        for _ in 0..=MAX_REDIRECTS {
            self.check()?;
            if url.scheme() != "https"
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || !url.host_str().is_some_and(self.pages)
            {
                return Err(Fault::Invalid);
            }
            let mut req_headers = headers.clone();
            if !req_headers.contains_key(header::REFERER)
                && let Some(prev) = &hop_referer
                && let Some(r) = compute_referer(prev, &url)
                && let Ok(val) = HeaderValue::from_str(&r)
            {
                req_headers.insert(header::REFERER, val);
            }
            if matches!(method, Method::Post(_)) && !req_headers.contains_key(header::CONTENT_TYPE)
            {
                req_headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/x-www-form-urlencoded"),
                );
            }
            let cookie = self.cookies.header_for(&url);
            let response = match &method {
                Method::Get => self.api.get(&url, &req_headers, cookie),
                Method::Post(body) => self.api.post(&url, &req_headers, body.clone(), cookie),
            }
            .map_err(|_| Fault::Request)?;
            self.cookies.absorb(&url, response.headers());
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Fault::Delayed(secs));
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                return Err(Fault::Delayed(300));
            }
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                let preserve_method = matches!(
                    response.status(),
                    StatusCode::TEMPORARY_REDIRECT | StatusCode::PERMANENT_REDIRECT
                );
                let next_url = next?;
                if !same_origin(&url, &next_url) {
                    headers.remove(header::ORIGIN);
                }
                if !is_xhr {
                    hop_referer = Some(url);
                }
                url = next_url;
                if !preserve_method {
                    method = Method::Get;
                    headers.remove(header::CONTENT_TYPE);
                }
                headers.remove(header::REFERER);
                continue;
            }
            if !is_xhr {
                self.last_url = Some(url.clone());
            }
            let status = response.status().as_u16();
            let (html, downloadable) = page_type(response.headers());
            if downloadable && response.status().is_success() {
                return Ok(Page {
                    url,
                    status,
                    body: String::new(),
                    html,
                    downloadable,
                });
            }
            let body = read_text(response)?;
            return Ok(Page {
                url,
                status,
                body,
                html,
                downloadable: false,
            });
        }
        Err(Fault::Invalid)
    }

    pub(crate) fn get_headers(
        &mut self,
        start: &Url,
        headers: &HeaderMap,
    ) -> Result<Response, Fault> {
        let mut url = start.clone();
        for _ in 0..=MAX_REDIRECTS {
            self.check()?;
            if url.scheme() != "https"
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || start
                    .host_str()
                    .is_none_or(|host| url.host_str() != Some(host))
            {
                return Err(Fault::Invalid);
            }
            let cookie = self.cookies.header_for(&url);
            let response = self
                .api
                .get(&url, headers, cookie)
                .map_err(|_| Fault::Request)?;
            self.cookies.absorb(&url, response.headers());
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(Fault::Delayed(secs));
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                return Err(Fault::Delayed(300));
            }
            if let Some(next) = redirect(response.status(), response.headers(), &url) {
                url = next?;
                continue;
            }
            return Ok(response);
        }
        Err(Fault::Invalid)
    }
}

fn is_xhr_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-requested-with")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("XMLHttpRequest"))
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme().eq_ignore_ascii_case(b.scheme())
        && a.host_str()
            .zip(b.host_str())
            .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
        && a.port_or_known_default() == b.port_or_known_default()
}

fn compute_referer(prev: &Url, next: &Url) -> Option<String> {
    if prev.scheme().eq_ignore_ascii_case("https") && !next.scheme().eq_ignore_ascii_case("https") {
        return None;
    }
    if same_origin(prev, next) {
        let mut clean = prev.clone();
        clean.set_fragment(None);
        let _ = clean.set_username("");
        let _ = clean.set_password(None);
        return Some(clean.into());
    }
    let host = prev.host_str()?;
    let default_port = match prev.scheme() {
        "https" => Some(443),
        "http" => Some(80),
        _ => None,
    };
    let port = match prev.port() {
        Some(p) if Some(p) != default_port => format!(":{p}"),
        _ => String::new(),
    };
    Some(format!("{}://{host}{port}/", prev.scheme()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        sync::Mutex,
        thread,
    };

    struct SeenReq {
        headers: HeaderMap,
    }

    struct MockApi {
        seen: Mutex<Vec<SeenReq>>,
        replies: Mutex<VecDeque<Response>>,
    }

    impl MockApi {
        fn new(replies: Vec<Response>) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.into()),
            }
        }
    }

    impl Api for MockApi {
        fn get(
            &self,
            url: &Url,
            headers: &HeaderMap,
            cookie: Option<HeaderValue>,
        ) -> std::io::Result<Response> {
            let _ = (url, cookie);
            self.seen.lock().unwrap().push(SeenReq {
                headers: headers.clone(),
            });
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| std::io::Error::other("no reply"))
        }

        fn post(
            &self,
            url: &Url,
            headers: &HeaderMap,
            _body: String,
            cookie: Option<HeaderValue>,
        ) -> std::io::Result<Response> {
            let _ = (url, cookie);
            self.seen.lock().unwrap().push(SeenReq {
                headers: headers.clone(),
            });
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| std::io::Error::other("no reply"))
        }
    }

    fn text_resp(status: u16, body: &str, headers: &[(&str, &str)]) -> Response {
        let mut b = http::Response::builder().status(status);
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let reader: Box<dyn Read + Send> = Box::new(std::io::Cursor::new(body.as_bytes().to_vec()));
        b.body(reader).unwrap()
    }

    #[test]
    fn cookie_jar_enforces_domain_path_secure_and_expiry() {
        let mut jar = CookieJar::default();
        let origin = Url::parse("https://sub.example.com/dir/page.html").unwrap();
        let mut h = HeaderMap::new();
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("tld=bad; Domain=com"),
        );
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("foreign=bad; Domain=other.com"),
        );
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("scoped=ok; Path=/dir; Secure"),
        );
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("same=root; Path=/"),
        );
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("same=sub; Path=/dir"),
        );
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("gone=1; Max-Age=0"),
        );
        h.append(
            header::SET_COOKIE,
            HeaderValue::from_static("old=1; Expires=Thu, 01 Jan 1970 00:00:00 GMT"),
        );
        jar.absorb(&origin, &h);

        let dir_https = Url::parse("https://sub.example.com/dir/next").unwrap();
        assert_eq!(
            jar.header_for(&dir_https).unwrap().to_str().unwrap(),
            "scoped=ok; same=sub; same=root"
        );
        let dir_http = Url::parse("http://sub.example.com/dir/next").unwrap();
        assert_eq!(
            jar.header_for(&dir_http).unwrap().to_str().unwrap(),
            "same=sub; same=root"
        );
        let sibling = Url::parse("https://sub.example.com/dir2/next").unwrap();
        assert_eq!(
            jar.header_for(&sibling).unwrap().to_str().unwrap(),
            "same=root"
        );
        let other = Url::parse("https://other.com/dir/next").unwrap();
        assert!(jar.header_for(&other).is_none());
    }

    #[test]
    fn referer_follows_strict_origin_and_preserves_xhr_base() {
        let api = MockApi::new(vec![
            text_resp(200, "doc", &[("content-type", "text/html")]),
            text_resp(200, "xhr1", &[("content-type", "text/html")]),
            text_resp(200, "xhr2", &[("content-type", "text/html")]),
            text_resp(200, "other", &[("content-type", "text/html")]),
        ]);
        let mut session = Session::new(&api, None, |_| true);
        let doc = Url::parse("https://a.example.com/folder/1").unwrap();
        session.page(Method::Get, &doc).unwrap();
        let mut xhr_headers = HeaderMap::new();
        xhr_headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let ajax = Url::parse("https://a.example.com/ajax/load").unwrap();
        session
            .page_with_headers(Method::Post("p=1".to_owned()), &ajax, &xhr_headers)
            .unwrap();
        session
            .page_with_headers(Method::Post("p=2".to_owned()), &ajax, &xhr_headers)
            .unwrap();
        let other = Url::parse("https://b.example.com/landing").unwrap();
        session.page(Method::Get, &other).unwrap();

        let seen = api.seen.lock().unwrap();
        assert_eq!(
            seen[1]
                .headers
                .get(header::REFERER)
                .unwrap()
                .to_str()
                .unwrap(),
            "https://a.example.com/folder/1"
        );
        assert_eq!(
            seen[2]
                .headers
                .get(header::REFERER)
                .unwrap()
                .to_str()
                .unwrap(),
            "https://a.example.com/folder/1"
        );
        assert_eq!(
            seen[3]
                .headers
                .get(header::REFERER)
                .unwrap()
                .to_str()
                .unwrap(),
            "https://a.example.com/"
        );
    }

    #[test]
    fn production_transport_handles_ajax_post_redirect_to_get() {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            let mut methods = Vec::new();
            for step in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut req_line = String::new();
                reader.read_line(&mut req_line).unwrap();
                let mut content_len = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("content-length")
                    {
                        content_len = v.trim().parse().unwrap_or(0);
                    }
                }
                if content_len > 0 {
                    let mut buf = vec![0u8; content_len];
                    reader.read_exact(&mut buf).unwrap();
                }
                methods.push(req_line.trim().to_owned());
                if step == 0 {
                    stream
                        .write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: /done\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .unwrap();
                } else {
                    stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                        )
                        .unwrap();
                }
            }
            methods
        });
        let net = Net {
            client: Client::new().unwrap(),
            loopback: Some(port),
            scope: Scope {
                label: "test",
                loopback_var: "JD_TEST_UNUSED_LOOPBACK",
                media: |h| h == "example.com",
                plain_media: false,
            },
        };
        let mut session = Session::new(&net, None, |h| h == "example.com");
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT, HeaderValue::from_static("*/*"));
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
        );
        let start = Url::parse("https://example.com/ajax").unwrap();
        let page = session
            .page_with_headers(Method::Post("a=1".to_owned()), &start, &headers)
            .unwrap();
        assert_eq!(page.body, "ok");
        assert_eq!(page.url.path(), "/done");
        let methods = server.join().unwrap();
        assert_eq!(methods, vec!["POST /ajax HTTP/1.1", "GET /done HTTP/1.1"]);
    }
}
