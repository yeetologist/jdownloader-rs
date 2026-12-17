use crate::{probe::Response, publish::validate_name, transport::Client};
use base64::Engine as _;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::entities;
use regex::Regex;
use reqwest::Url;
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    io::{self, Read},
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, SystemTime},
};

pub const DOMAINS: [&str; 4] = ["filester.me", "filester.si", "filester.sh", "filester.gg"];
pub const PASSWORD_VAR: &str = "JD_FILESTER_PASSWORD";
const LIMIT: u64 = 8 << 20;
const MAX_DEPTH: usize = 8;
const MAX_FOLDERS: usize = 64;
const MAX_FILES: usize = 10_000;
const MAX_PAGES: usize = 200;
const PAGE_DELAY: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Password,
    Empty,
    Request,
    RateLimited,
    Unavailable,
    Limit,
    Page,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Invalid or oversized Filester response",
            Self::Missing => "Filester file or folder not found",
            Self::Password => {
                "Filester password missing or wrong; set JD_FILESTER_PASSWORD or enter password"
            }
            Self::Empty => "Filester folder is empty",
            Self::Request => "Filester request failed",
            Self::RateLimited => "Filester rate limit reached; retry later",
            Self::Unavailable => "Filester file download is temporarily unavailable",
            Self::Limit => "Filester folder tree exceeds depth, folder, page or file bounds",
            Self::Page => "Use grab on Filester /f/ folder links before queueing",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    #[must_use]
    pub fn new(plain: &str) -> Option<Self> {
        (!plain.is_empty()).then(|| Self(plain.to_owned()))
    }

    #[must_use]
    pub fn from_env() -> Option<Self> {
        std::env::var(PASSWORD_VAR).ok().and_then(|p| Self::new(&p))
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: String,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub sha256: Option<String>,
}

pub(crate) trait Api {
    fn get_page(&self, url: &str, cookie: Option<HeaderValue>) -> io::Result<Response>;
    fn post_form(
        &self,
        url: &str,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response>;
    fn post_v2_download(
        &self,
        host: &str,
        slug: &str,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response>;
    fn download(&self, url: &Url, headers: &HeaderMap) -> io::Result<Response>;
    fn pause(&self, wait: Duration) {
        std::thread::sleep(wait);
    }
}

impl Api for Client {
    fn get_page(&self, url: &str, cookie: Option<HeaderValue>) -> io::Result<Response> {
        self.get_as(url, &HeaderMap::new(), cookie, None, None)
    }

    fn post_form(
        &self,
        url: &str,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        self.post_form(url, body, cookie)
    }

    fn post_v2_download(
        &self,
        host: &str,
        slug: &str,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        let url = format!("https://{host}/v2/api/public/download");
        let payload = serde_json::json!({ "file_slug": slug }).to_string();
        self.post_json(&url, payload, cookie)
    }

    fn download(&self, url: &Url, headers: &HeaderMap) -> io::Result<Response> {
        self.get_as(url.as_str(), headers, None, None, None)
    }
}

fn supported_host(host: &str) -> Option<&'static str> {
    let lower = host.to_ascii_lowercase();
    let stripped = lower.strip_prefix("www.").unwrap_or(&lower);
    DOMAINS.iter().copied().find(|d| *d == stripped)
}

fn valid_slug(s: &str) -> bool {
    (2..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn valid_folder_id(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn safe_name(name: &str) -> bool {
    !name.starts_with(['.', '-'])
        && !name.contains(['%', '\u{2028}', '\u{2029}'])
        && validate_name(name).is_ok()
}

fn origin_ok(url: &Url) -> Option<&'static str> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    supported_host(url.host_str()?)
}

fn file_slug(url: &Url) -> Option<&str> {
    origin_ok(url)?;
    let slug = url.path().strip_prefix("/d/")?;
    let slug = slug.strip_suffix('/').unwrap_or(slug);
    valid_slug(slug).then_some(slug)
}

fn folder_id(url: &Url) -> Option<&str> {
    origin_ok(url)?;
    let id = url.path().strip_prefix("/f/")?;
    let id = id.strip_suffix('/').unwrap_or(id);
    valid_folder_id(id).then_some(id)
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    file_slug(url).is_some()
}

#[must_use]
pub fn is_folder(url: &Url) -> bool {
    folder_id(url).is_some()
}

#[must_use]
pub fn is_supported_host(url: &Url) -> bool {
    url.host_str().and_then(supported_host).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    if let Some(slug) = file_slug(url) {
        return Url::parse(&format!("https://filester.me/d/{slug}")).ok();
    }
    if let Some(id) = folder_id(url) {
        return Url::parse(&format!("https://filester.me/f/{id}")).ok();
    }
    None
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    file_slug(url).map(|slug| format!("filester.me://{slug}"))
}

#[must_use]
pub fn encode_password(password: &str, nonce: &str, timestamp_ms: u128) -> String {
    let payload = format!("{password}|{timestamp_ms}|{nonce}");
    base64::engine::general_purpose::STANDARD.encode(payload.as_bytes())
}

fn now_ms() -> u128 {
    SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| d.as_millis())
}

fn token_cookie(token: Option<&str>) -> Option<HeaderValue> {
    let t = token?;
    let mut val = HeaderValue::from_str(&format!("folder_access_token={t}")).ok()?;
    val.set_sensitive(true);
    Some(val)
}

fn extract_access_token(headers: &HeaderMap) -> Option<String> {
    for val in headers.get_all(header::SET_COOKIE) {
        let Ok(text) = val.to_str() else {
            continue;
        };
        if let Some(first) = text.split(';').next()
            && let Some((k, v)) = first.split_once('=')
            && k.trim() == "folder_access_token"
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_owned());
        }
    }
    None
}

fn read_html(response: Response) -> Result<(StatusCode, Option<String>, String), Error> {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::RateLimited);
    }
    if status == StatusCode::NOT_FOUND {
        return Err(Error::Missing);
    }
    let token = extract_access_token(response.headers());
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Invalid);
    }
    let html = String::from_utf8(bytes).map_err(|_| Error::Invalid)?;
    Ok((status, token, html))
}

fn re_password_prompt() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)>\s*(Access\s*Folder|Folder\s*password)\s*<")
            .unwrap_or_else(|_| unreachable!())
    })
}

fn re_nonce() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)name=["']nonce["'][^>]*value=["']([^"']+)["']|value=["']([^"']+)["'][^>]*name=["']nonce["']"#)
            .unwrap_or_else(|_| unreachable!())
    })
}

fn re_form_action() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)<form[^>]*action=["']([^"']*)["']"#).unwrap_or_else(|_| unreachable!())
    })
}

fn find_password_nonce(html: &str) -> Option<(Option<String>, String)> {
    if !re_password_prompt().is_match(html) {
        return None;
    }
    let caps = re_nonce().captures(html)?;
    let nonce = caps
        .get(1)
        .or_else(|| caps.get(2))
        .map(|m| m.as_str().to_owned())?;
    let action = re_form_action()
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .filter(|s| !s.is_empty());
    Some((action, nonce))
}

fn unlock_if_needed(
    api: &impl Api,
    page_url: &Url,
    html: String,
    password: Option<&Password>,
    token: &mut Option<String>,
) -> Result<String, Error> {
    let Some((action, nonce)) = find_password_nonce(&html) else {
        return Ok(html);
    };
    let pwd = password.ok_or(Error::Password)?;
    let encoded = encode_password(&pwd.0, &nonce, now_ms());
    let target = match action {
        Some(act) => page_url.join(&act).map_err(|_| Error::Invalid)?,
        None => page_url.clone(),
    };
    if target.scheme() != "https" || target.host_str() != page_url.host_str() {
        return Err(Error::Invalid);
    }
    let form_body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("nonce", &nonce)
        .append_pair("password", &encoded)
        .finish();
    let (_, new_token, unlocked_html) = read_html(
        api.post_form(target.as_str(), form_body, token_cookie(token.as_deref()))
            .map_err(|_| Error::Request)?,
    )?;
    if let Some(t) = new_token {
        *token = Some(t);
    }
    if find_password_nonce(&unlocked_html).is_some() {
        return Err(Error::Password);
    }
    Ok(unlocked_html)
}

fn extract_folder_title(html: &str, fallback_id: &str) -> String {
    static RE_TITLE: OnceLock<Regex> = OnceLock::new();
    static RE_HEADING: OnceLock<Regex> = OnceLock::new();
    static RE_OG: OnceLock<Regex> = OnceLock::new();
    let re_title = RE_TITLE.get_or_init(|| {
        Regex::new(r#"class="folder-title"[^>]*>\s*([^<]+)\s*</h1>"#)
            .unwrap_or_else(|_| unreachable!())
    });
    let re_heading = RE_HEADING.get_or_init(|| {
        Regex::new(r">\s*([^<]*)\s*</h\d+>\s*<div[^>]*>\s*<span[^>]*>\s*Created")
            .unwrap_or_else(|_| unreachable!())
    });
    let re_og = RE_OG.get_or_init(|| {
        Regex::new(r#"(?i)<meta[^>]*property=["']og:title["'][^>]*content=["']([^"']+)["']"#)
            .unwrap_or_else(|_| unreachable!())
    });
    let raw = re_title
        .captures(html)
        .and_then(|c| c.get(1))
        .or_else(|| re_heading.captures(html).and_then(|c| c.get(1)))
        .or_else(|| re_og.captures(html).and_then(|c| c.get(1)))
        .map(|m| m.as_str());
    if let Some(text) = raw
        && let Ok(decoded) = entities::try_decode(text)
    {
        let trimmed = decoded.trim();
        if !trimmed.is_empty() && safe_name(trimmed) {
            return trimmed.to_owned();
        }
    }
    fallback_id.to_owned()
}

fn parse_folder_page(
    html: &str,
    folder_path: &[String],
    dupes: &mut HashSet<String>,
) -> Result<(Vec<Entry>, Vec<String>, usize), Error> {
    static RE_NAME: OnceLock<Regex> = OnceLock::new();
    static RE_SIZE: OnceLock<Regex> = OnceLock::new();
    static RE_FID: OnceLock<Regex> = OnceLock::new();
    static RE_SUB: OnceLock<Regex> = OnceLock::new();
    let re_name = RE_NAME
        .get_or_init(|| Regex::new(r#"data-name="([^"]+)""#).unwrap_or_else(|_| unreachable!()));
    let re_size = RE_SIZE
        .get_or_init(|| Regex::new(r#"data-size="(\d+)""#).unwrap_or_else(|_| unreachable!()));
    let re_fid = RE_FID.get_or_init(|| {
        Regex::new(r"downloadFile\('([a-zA-Z0-9]+)'\)").unwrap_or_else(|_| unreachable!())
    });
    let re_sub =
        RE_SUB.get_or_init(|| Regex::new(r"/f/([a-f0-9]{16})").unwrap_or_else(|_| unreachable!()));

    let names: Vec<&str> = re_name
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    let sizes: Vec<&str> = re_size
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    let fids: Vec<&str> = re_fid
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    let subs: Vec<&str> = re_sub
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();

    if fids.is_empty() && subs.is_empty() {
        if html.contains("class=\"empty-state\"") {
            return Err(Error::Empty);
        }
        return Err(Error::Invalid);
    }

    let mut entries = Vec::new();
    let mut subfolders = Vec::new();
    let mut new_items = 0usize;

    for (i, fid) in fids.iter().enumerate() {
        if !valid_slug(fid) || !dupes.insert((*fid).to_owned()) {
            continue;
        }
        new_items += 1;
        let stored =
            Url::parse(&format!("https://filester.me/d/{fid}")).map_err(|_| Error::Invalid)?;
        let name = if names.len() == fids.len() {
            entities::try_decode(names[i])
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| safe_name(s))
                .unwrap_or_else(|| (*fid).to_owned())
        } else {
            (*fid).to_owned()
        };
        let size = if sizes.len() == fids.len() {
            sizes[i].parse::<u64>().ok()
        } else {
            None
        };
        entries.push(Entry {
            stored,
            name,
            folder: folder_path.to_vec(),
            size,
            sha256: None,
        });
    }

    for sub_id in subs {
        if dupes.insert(sub_id.to_owned()) {
            new_items += 1;
            subfolders.push(sub_id.to_owned());
        }
    }

    Ok((entries, subfolders, new_items))
}

fn crawl_folder(
    api: &impl Api,
    host: &str,
    root_id: &str,
    password: Option<&Password>,
) -> Result<Vec<Entry>, Error> {
    let mut files = Vec::new();
    let mut seen_folders = HashSet::from([root_id.to_owned()]);
    let mut queue: VecDeque<(String, Vec<String>)> =
        VecDeque::from([(root_id.to_owned(), Vec::new())]);
    let mut token: Option<String> = None;

    while let Some((fid, parent_path)) = queue.pop_front() {
        let base_url =
            Url::parse(&format!("https://{host}/f/{fid}")).map_err(|_| Error::Invalid)?;
        let (_, new_tok, first_html) = read_html(
            api.get_page(base_url.as_str(), token_cookie(token.as_deref()))
                .map_err(|_| Error::Request)?,
        )?;
        if let Some(t) = new_tok {
            token = Some(t);
        }
        let mut html = unlock_if_needed(api, &base_url, first_html, password, &mut token)?;
        let title = extract_folder_title(&html, &fid);
        let mut current_path = parent_path;
        current_path.push(title);

        let mut dupes = HashSet::from([fid.clone()]);
        let mut page = 1usize;
        loop {
            let (page_files, page_subs, new_items) =
                match parse_folder_page(&html, &current_path, &mut dupes) {
                    Ok(res) => res,
                    Err(Error::Empty) if fid != root_id => break,
                    Err(e) => return Err(e),
                };
            files.extend(page_files);
            if files.len() > MAX_FILES {
                return Err(Error::Limit);
            }
            for sub in page_subs {
                if seen_folders.insert(sub.clone()) {
                    if current_path.len() >= MAX_DEPTH || seen_folders.len() > MAX_FOLDERS {
                        return Err(Error::Limit);
                    }
                    queue.push_back((sub, current_path.clone()));
                }
            }
            if new_items == 0 || !html.contains(&format!("page={}", page + 1)) {
                break;
            }
            page += 1;
            if page > MAX_PAGES {
                return Err(Error::Limit);
            }
            api.pause(PAGE_DELAY);
            let next_url = format!("https://{host}/f/{fid}?page={page}");
            let (_, next_tok, next_html) = read_html(
                api.get_page(&next_url, token_cookie(token.as_deref()))
                    .map_err(|_| Error::Request)?,
            )?;
            if let Some(t) = next_tok {
                token = Some(t);
            }
            html = next_html;
        }
    }

    if files.is_empty() {
        return Err(Error::Empty);
    }
    Ok(files)
}

pub fn collect_entries(url: &Url, password: Option<&Password>) -> Result<Vec<Entry>, Error> {
    let host = origin_ok(url).ok_or(Error::Page)?;
    let id = folder_id(url).ok_or(Error::Page)?;
    let client = Client::new().map_err(|_| Error::Request)?;
    crawl_folder(&client, host, id, password)
}

pub fn collect(url: &Url) -> Result<Vec<Entry>, Error> {
    collect_entries(url, Password::from_env().as_ref())
}

fn parse_size(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    let split = trimmed
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(trimmed.len());
    let num_str = trimmed[..split].replace(',', ".");
    let value: f64 = num_str.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let unit = trimmed[split..].trim().to_ascii_lowercase();
    let mult: f64 = match unit.as_str() {
        "" | "b" | "bytes" => 1.0,
        "kb" => 1_000.0,
        "kib" => 1_024.0,
        "mb" => 1_000_000.0,
        "mib" => 1_048_576.0,
        "gb" => 1_000_000_000.0,
        "gib" => 1_073_741_824.0,
        "tb" => 1_000_000_000_000.0,
        "tib" => 1_099_511_627_776.0,
        _ => return None,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Some((value * mult).round() as u64)
}

fn parse_file_page(html: &str) -> (Option<String>, Option<u64>, Option<String>) {
    static RE_NAME: OnceLock<Regex> = OnceLock::new();
    static RE_SIZE: OnceLock<Regex> = OnceLock::new();
    static RE_SHA: OnceLock<Regex> = OnceLock::new();
    let re_name = RE_NAME.get_or_init(|| {
        Regex::new(r#"window\.fileName = "([^"]+)""#).unwrap_or_else(|_| unreachable!())
    });
    let re_size = RE_SIZE.get_or_init(|| {
        Regex::new(r"Size\s*</span[^>]*>\s*<span[^>]*>([^<]+)</span")
            .unwrap_or_else(|_| unreachable!())
    });
    let re_sha = RE_SHA.get_or_init(|| {
        Regex::new(r"SHA-256</span.*?>([a-f0-9]{64})").unwrap_or_else(|_| unreachable!())
    });
    let name = re_name
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| serde_json::from_str::<String>(&format!("\"{}\"", m.as_str())).ok())
        .filter(|n| safe_name(n));
    let size = re_size
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_size(m.as_str()));
    let sha256 = re_sha
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_ascii_lowercase());
    (name, size, sha256)
}

fn resolve_v2_link(
    api: &impl Api,
    host: &str,
    slug: &str,
    cookie: Option<HeaderValue>,
) -> Result<Url, Error> {
    let response = api
        .post_v2_download(host, slug, cookie)
        .map_err(|_| Error::Request)?;
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::RateLimited);
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Invalid);
    }
    let val: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
    if val.get("success") == Some(&Value::Bool(false)) {
        let err_code = val.get("error").and_then(Value::as_str).unwrap_or("");
        let msg = val
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if err_code.eq_ignore_ascii_case("E4006") || msg.contains("too many") {
            return Err(Error::RateLimited);
        }
        return Err(Error::Unavailable);
    }
    let server = val["server"].as_str().ok_or(Error::Invalid)?;
    let name = val["name"].as_str().ok_or(Error::Invalid)?;
    let internal = val["file"].as_str().ok_or(Error::Invalid)?;
    let token = val["token"].as_str().ok_or(Error::Invalid)?;
    if internal.is_empty()
        || token.is_empty()
        || internal.contains(['?', '#', '\\'])
        || internal.contains("..")
    {
        return Err(Error::Invalid);
    }
    let mut url = Url::parse(server).map_err(|_| Error::Invalid)?;
    if url.scheme() != "https"
        || !url.has_host()
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::Invalid);
    }
    url.set_path(&format!("/v2/{internal}"));
    url.query_pairs_mut()
        .clear()
        .append_pair("token", token)
        .append_pair("download", "true")
        .append_pair("n", name);
    Ok(url)
}

fn stale_download(response: &Response) -> bool {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return false;
    }
    status.is_redirection()
        || matches!(
            status,
            StatusCode::UNAUTHORIZED
                | StatusCode::FORBIDDEN
                | StatusCode::NOT_FOUND
                | StatusCode::GONE
        )
        || (status.is_success()
            && !response.headers().contains_key(header::CONTENT_DISPOSITION)
            && response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|ct| {
                    let mime = ct.split(';').next().unwrap_or("").trim();
                    mime.eq_ignore_ascii_case("text/html")
                        || mime.eq_ignore_ascii_case("application/xhtml+xml")
                        || mime.eq_ignore_ascii_case("application/json")
                }))
}

#[derive(Clone)]
pub struct File {
    host: &'static str,
    slug: String,
    name: Option<String>,
    size: Option<u64>,
    sha256: Option<String>,
    cookie: Option<HeaderValue>,
    current: Arc<Mutex<Url>>,
}

impl File {
    pub fn resolve(url: &Url) -> Result<Self, Error> {
        Self::resolve_with(url, Password::from_env().as_ref())
    }

    pub fn resolve_with(url: &Url, password: Option<&Password>) -> Result<Self, Error> {
        let client = Client::new().map_err(|_| Error::Request)?;
        Self::open(&client, url, password)
    }

    fn open(api: &impl Api, url: &Url, password: Option<&Password>) -> Result<Self, Error> {
        let host = origin_ok(url).ok_or(Error::Page)?;
        let slug = file_slug(url).ok_or(Error::Page)?.to_owned();
        let (_, mut token, first_html) = read_html(
            api.get_page(url.as_str(), None)
                .map_err(|_| Error::Request)?,
        )?;
        let html = unlock_if_needed(api, url, first_html, password, &mut token)?;
        let (name, size, sha256) = parse_file_page(&html);
        let cookie = token_cookie(token.as_deref());
        let link = resolve_v2_link(api, host, &slug, cookie.clone())?;
        Ok(Self {
            host,
            slug,
            name,
            size: size.filter(|s| *s > 0),
            sha256,
            cookie,
            current: Arc::new(Mutex::new(link)),
        })
    }

    #[must_use]
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    #[must_use]
    pub const fn size(&self) -> Option<u64> {
        self.size
    }

    #[must_use]
    pub fn sha256(&self) -> Option<&str> {
        self.sha256.as_deref()
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, 4)
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(client, headers)
    }

    fn fetch(&self, api: &impl Api, headers: &HeaderMap) -> io::Result<Response> {
        let failed = |e: Error| io::Error::other(e);
        let mut renewed = false;
        loop {
            let link = self
                .current
                .lock()
                .map_err(|_| failed(Error::Request))?
                .clone();
            let response = api.download(&link, headers)?;
            if !stale_download(&response) {
                return Ok(response);
            }
            if renewed {
                return Err(failed(Error::Unavailable));
            }
            renewed = true;
            let fresh =
                resolve_v2_link(api, self.host, &self.slug, self.cookie.clone()).map_err(failed)?;
            *self.current.lock().map_err(|_| failed(Error::Request))? = fresh;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{cell::RefCell, collections::HashMap};

    struct Fake {
        pages: HashMap<String, (u16, String, Option<String>)>,
        v2: RefCell<VecDeque<(u16, String)>>,
        downloads: RefCell<VecDeque<Response>>,
        posts: RefCell<Vec<(String, String)>>,
    }

    impl Fake {
        fn new(pages: HashMap<String, (u16, String, Option<String>)>) -> Self {
            Self {
                pages,
                v2: RefCell::new(VecDeque::new()),
                downloads: RefCell::new(VecDeque::new()),
                posts: RefCell::new(Vec::new()),
            }
        }
    }

    impl Api for Fake {
        fn get_page(&self, url: &str, _cookie: Option<HeaderValue>) -> io::Result<Response> {
            let (code, body, set_cookie) = self
                .pages
                .get(url)
                .cloned()
                .unwrap_or_else(|| (404, "Not found".to_owned(), None));
            let mut r = raw(code, "text/html", &body);
            if let Some(sc) = set_cookie {
                r.headers_mut()
                    .insert(header::SET_COOKIE, HeaderValue::from_str(&sc).unwrap());
            }
            Ok(r)
        }

        fn post_form(
            &self,
            url: &str,
            body: String,
            _cookie: Option<HeaderValue>,
        ) -> io::Result<Response> {
            self.posts.borrow_mut().push((url.to_owned(), body));
            let mut r = raw(
                200,
                "text/html",
                r#"<h1 class="folder-title">Secret</h1><div data-name="a.bin" data-size="12" onclick="downloadFile('SecFile1')"></div>"#,
            );
            r.headers_mut().insert(
                header::SET_COOKIE,
                HeaderValue::from_static("folder_access_token=tok123; Path=/"),
            );
            Ok(r)
        }

        fn post_v2_download(
            &self,
            _host: &str,
            _slug: &str,
            _cookie: Option<HeaderValue>,
        ) -> io::Result<Response> {
            let (code, body) = self
                .v2
                .borrow_mut()
                .pop_front()
                .unwrap_or_else(|| (500, "{}".to_owned()));
            Ok(raw(code, "application/json", &body))
        }

        fn download(&self, _url: &Url, _headers: &HeaderMap) -> io::Result<Response> {
            self.downloads
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| io::Error::other("no download mock"))
        }

        fn pause(&self, _wait: Duration) {}
    }

    fn raw(code: u16, ct: &str, body: &str) -> Response {
        let mut r = Response::new(
            Box::new(io::Cursor::new(body.as_bytes().to_vec())) as crate::probe::Body
        );
        *r.status_mut() = StatusCode::from_u16(code).unwrap();
        r.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_str(ct).unwrap());
        r
    }

    #[test]
    fn domains_and_canonical_urls_match_java() {
        for host in DOMAINS {
            let f = Url::parse(&format!("https://{host}/d/Abc1234")).unwrap();
            assert!(is_file(&f));
            assert_eq!(
                canonical(&f).unwrap().as_str(),
                "https://filester.me/d/Abc1234"
            );
            assert_eq!(link_id(&f).as_deref(), Some("filester.me://Abc1234"));
            let d = Url::parse(&format!("https://{host}/f/0123456789abcdef")).unwrap();
            assert!(is_folder(&d));
            assert_eq!(
                canonical(&d).unwrap().as_str(),
                "https://filester.me/f/0123456789abcdef"
            );
        }
        assert_eq!(
            encode_password("pass", "nonce1", 1_700_000_000_000),
            base64::engine::general_purpose::STANDARD.encode("pass|1700000000000|nonce1")
        );
    }

    #[test]
    fn folder_pagination_nested_and_password_work() -> Result<(), Error> {
        let mut pages = HashMap::new();
        pages.insert(
            "https://filester.me/f/0123456789abcdef".to_owned(),
            (
                200,
                r#"<h1 class="folder-title">Root &amp; Co</h1>
                <div data-name="one.bin" data-size="100" onclick="downloadFile('FileOne1')"></div>
                <a href="/f/fedcba9876543210">Sub</a>
                <a href="?page=2">Next</a>"#
                    .to_owned(),
                None,
            ),
        );
        pages.insert(
            "https://filester.me/f/0123456789abcdef?page=2".to_owned(),
            (
                200,
                r#"<h1 class="folder-title">Root &amp; Co</h1>
                <div data-name="two.bin" data-size="200" onclick="downloadFile('FileTwo2')"></div>"#
                    .to_owned(),
                None,
            ),
        );
        pages.insert(
            "https://filester.me/f/fedcba9876543210".to_owned(),
            (
                200,
                r#"<h1 class="folder-title">Child</h1>
                <div data-name="three.bin" data-size="300" onclick="downloadFile('FileThr3')"></div>"#
                    .to_owned(),
                None,
            ),
        );
        let api = Fake::new(pages);
        let items = crawl_folder(&api, "filester.me", "0123456789abcdef", None)?;
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].name, "one.bin");
        assert_eq!(items[0].folder, vec!["Root & Co"]);
        assert_eq!(items[1].name, "two.bin");
        assert_eq!(items[2].name, "three.bin");
        assert_eq!(items[2].folder, vec!["Root & Co", "Child"]);

        let mut locked = HashMap::new();
        locked.insert(
            "https://filester.me/f/aaaaaaaaaaaaaaaa".to_owned(),
            (
                200,
                r#"<form action="/f/aaaaaaaaaaaaaaaa"><input type="hidden" name="nonce" value="n1"><button>Access Folder</button></form>"#.to_owned(),
                None,
            ),
        );
        let api_locked = Fake::new(locked);
        assert_eq!(
            crawl_folder(&api_locked, "filester.me", "aaaaaaaaaaaaaaaa", None),
            Err(Error::Password)
        );
        let pwd = Password::new("hunter2").unwrap();
        assert!(!format!("{pwd:?}").contains("hunter2"));
        let unlocked = crawl_folder(&api_locked, "filester.me", "aaaaaaaaaaaaaaaa", Some(&pwd))?;
        assert_eq!(unlocked.len(), 1);
        assert_eq!(unlocked[0].name, "a.bin");
        assert_eq!(api_locked.posts.borrow().len(), 1);
        Ok(())
    }

    #[test]
    fn file_v2_download_and_token_renewal_work() -> Result<(), Box<dyn std::error::Error>> {
        let sha = "0123456789abcdef".repeat(4);
        let mut pages = HashMap::new();
        pages.insert(
            "https://filester.me/d/Abc1234".to_owned(),
            (
                200,
                format!(
                    r#"<html><script>window.fileName = "demo.bin";</script><span>Size</span><span>2.50 KB</span><span>SHA-256</span><span>{sha}</span></html>"#
                ),
                None,
            ),
        );
        let api = Fake::new(pages);
        let v2_ok = json!({
            "success": true,
            "server": "https://cdn1.filester.me",
            "name": "demo.bin",
            "file": "internal.bin",
            "token": "secret-tok"
        })
        .to_string();
        api.v2
            .borrow_mut()
            .extend([(200, v2_ok.clone()), (200, v2_ok)]);
        let opened = File::open(&api, &Url::parse("https://filester.me/d/Abc1234")?, None)?;
        assert_eq!(opened.name(), Some("demo.bin"));
        assert_eq!(opened.size(), Some(2500));
        assert_eq!(opened.sha256(), Some(sha.as_str()));
        assert_eq!(opened.max_chunks(8), 4);

        api.downloads.borrow_mut().extend([
            raw(200, "text/html", "<html>expired</html>"),
            raw(200, "application/octet-stream", "payload"),
        ]);
        let mut out = String::new();
        opened
            .fetch(&api, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut out)?;
        assert_eq!(out, "payload");
        Ok(())
    }
}
