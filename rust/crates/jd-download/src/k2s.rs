mod net;
#[cfg(test)]
mod tests;

use crate::{probe::Response, providers::on_domain, publish::validate_name, transport::Client};
use http::{HeaderMap, StatusCode};
use jd_form::cancel::CancelToken;
use net::{Api, Net, is_valid_header, looks_like_html_or_text, read_text, retry_after};
use reqwest::Url;
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    fmt,
    io::{self, Read},
    sync::{Arc, Mutex},
    time::Duration,
};

pub const HOST: &str = "k2s.cc";
pub const DOMAINS: [&str; 5] = [
    "k2s.cc",
    "keep2share.cc",
    "k2share.cc",
    "keep2s.cc",
    "keep2.cc",
];
pub const DEAD_DOMAINS: [&str; 1] = ["keep2.cc"];
pub const MAX_CHUNKS: usize = 1;
pub const MAX_SIMULTANEOUS: usize = 1;
pub const LOOPBACK_VAR: &str = "JD_K2S_LOOPBACK_PORT";

const PAGE_LIMIT: usize = 50;
const MAX_PAGES: usize = 200;
const MAX_DEPTH: usize = 16;
const MAX_FOLDERS: usize = 256;
const MAX_FILES: usize = 20_000;
const FREE_RECONNECT_WAIT_SECS: u64 = 3600;
const MAX_INLINE_WAIT_SECS: u64 = 180;
const MAX_WAIT_LOOPS: usize = 4;
type FolderPage = (Vec<Entry>, Vec<(String, Vec<String>)>, bool);

#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub host: &'static str,
    pub api_domain: &'static str,
    pub domains: &'static [&'static str],
    pub dead_domains: &'static [&'static str],
    pub enforces_https: bool,
    pub loopback_var: &'static str,
}

pub const KEEP2SHARE: Config = Config {
    host: HOST,
    api_domain: HOST,
    domains: &DOMAINS,
    dead_domains: &DEAD_DOMAINS,
    enforces_https: true,
    loopback_var: LOOPBACK_VAR,
};

impl Config {
    #[must_use]
    pub fn matches_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        self.domains.iter().any(|d| single_label_domain(host, d))
    }

    #[must_use]
    pub fn api_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        host.eq_ignore_ascii_case(self.api_domain) || self.matches_host(host)
    }

    #[must_use]
    pub fn media_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        self.domains.iter().any(|d| on_domain(host, d)) || on_domain(host, self.api_domain)
    }

    #[must_use]
    pub fn api_url(&self, path: &str) -> Option<Url> {
        let scheme = if self.enforces_https { "https" } else { "http" };
        Url::parse(&format!("{scheme}://{}/api/v2{path}", self.api_domain)).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Premium,
    Private,
    Captcha,
    Empty,
    Request,
    RateLimited(u64),
    Unavailable(u64),
    Limit,
    Page,
    Fatal,
    Cancelled,
    Partial(usize),
}

impl Error {
    #[must_use]
    pub const fn wait_seconds(self) -> Option<u64> {
        match self {
            Self::RateLimited(s) | Self::Unavailable(s) => Some(s),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("Invalid or oversized Keep2Share API response"),
            Self::Missing => f.write_str("Keep2Share file or folder not found"),
            Self::Premium => f.write_str("Keep2Share file requires a premium account"),
            Self::Private => f.write_str("Keep2Share file or folder is private"),
            Self::Captcha => {
                f.write_str("Keep2Share requires CAPTCHA verification; open in a browser")
            }
            Self::Empty => f.write_str("Keep2Share folder is empty"),
            Self::Request => f.write_str("Keep2Share request failed"),
            Self::RateLimited(s) => {
                write!(
                    f,
                    "Keep2Share download or rate limit reached; retry in {s}s"
                )
            }
            Self::Unavailable(s) => {
                write!(
                    f,
                    "Keep2Share file is temporarily unavailable; retry in {s}s"
                )
            }
            Self::Limit => {
                f.write_str("Keep2Share folder exceeds depth, folder, page or file bounds")
            }
            Self::Page => {
                f.write_str("Use grab --expand on Keep2Share folder links before queueing")
            }
            Self::Fatal => f.write_str("Keep2Share download rejected as non-file or fatal error"),
            Self::Cancelled => f.write_str("Keep2Share operation cancelled"),
            Self::Partial(n) => write!(f, "Keep2Share folder crawl had {n} failed subfolder(s)"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Public,
    Premium,
    Private,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    File {
        id: String,
        name: Option<String>,
        referer: Option<String>,
    },
    Folder {
        id: String,
        referer: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub mime: Option<String>,
    pub access: Access,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: String,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub access: Access,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFailure {
    pub url: Url,
    pub folder: Vec<String>,
    pub error: Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crawl {
    pub entries: Vec<Entry>,
    pub failures: Vec<FolderFailure>,
    pub truncated: bool,
}

#[derive(Clone)]
pub struct File {
    config: &'static Config,
    id: String,
    referer: Option<String>,
    name: String,
    size: Option<u64>,
    md5: Option<String>,
    direct: Arc<Mutex<Url>>,
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("File")
            .field("host", &self.config.host)
            .field("id", &self.id)
            .field("name", &self.name)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

#[must_use]
pub fn is_special_file_id(id: &str) -> bool {
    id.contains('-') || id.contains('_')
}

#[must_use]
pub fn fix_content_id(id: &str) -> String {
    if id.len() == 13 && !is_special_file_id(id) {
        id.to_ascii_lowercase()
    } else {
        id.to_owned()
    }
}

#[must_use]
pub fn referer_from_url(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(k, v)| k == "site" && !v.is_empty())
        .map(|(_, v)| v.into_owned())
        .filter(|v| v.len() <= 512 && is_valid_header(v))
}

#[must_use]
pub fn media_host(host: &str) -> bool {
    KEEP2SHARE.media_host(host)
}

#[must_use]
pub fn parse(url: &Url) -> Option<Resource> {
    parse_with(&KEEP2SHARE, url)
}

#[must_use]
pub fn parse_with(config: &Config, url: &Url) -> Option<Resource> {
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() {
        return None;
    }
    let host = url.host_str()?;
    if !config.matches_host(host) {
        return None;
    }
    if url.query().is_some()
        && !url
            .query_pairs()
            .all(|(k, v)| k == "site" && !v.is_empty() && v.len() <= 512 && is_valid_header(&v))
    {
        return None;
    }
    let segs: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let head = segs.first()?.to_ascii_lowercase();
    let referer = referer_from_url(url);
    if head == "folder" {
        let rest = segs.get(1..)?;
        let id_raw = if rest.first().is_some_and(|s| s.eq_ignore_ascii_case("info")) {
            rest.get(1)?
        } else {
            rest.first()?
        };
        if !valid_folder_id(id_raw) {
            return None;
        }
        return Some(Resource::Folder {
            id: fix_content_id(id_raw),
            referer,
        });
    }
    if matches!(head.as_str(), "f" | "file" | "preview") {
        let rest = segs.get(1..)?;
        let (id_raw, name_idx) = if rest.first().is_some_and(|s| s.eq_ignore_ascii_case("info")) {
            (rest.get(1)?, 2)
        } else {
            (rest.first()?, 1)
        };
        if !valid_file_id(id_raw) {
            return None;
        }
        let name = rest
            .get(name_idx)
            .and_then(|raw| percent_decode_name(raw))
            .filter(|n| validate_name(n).is_ok());
        return Some(Resource::File {
            id: fix_content_id(id_raw),
            name,
            referer,
        });
    }
    None
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    matches!(parse(url), Some(Resource::File { .. }))
}

#[must_use]
pub fn is_folder(url: &Url) -> bool {
    matches!(parse(url), Some(Resource::Folder { .. }))
}

#[must_use]
pub fn is_supported(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    canonical_with(&KEEP2SHARE, url)
}

#[must_use]
pub fn canonical_with(config: &Config, url: &Url) -> Option<Url> {
    match parse_with(config, url)? {
        Resource::File { id, .. } => Url::parse(&format!("https://{}/file/{id}", config.host)).ok(),
        Resource::Folder { id, .. } => {
            Url::parse(&format!("https://{}/folder/{id}", config.host)).ok()
        }
    }
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    link_id_with(&KEEP2SHARE, url)
}

#[must_use]
pub fn link_id_with(config: &Config, url: &Url) -> Option<String> {
    match parse_with(config, url)? {
        Resource::File { id, .. } => Some(format!("{}://{id}", config.host)),
        Resource::Folder { id, .. } => Some(format!("{}://folder/{id}", config.host)),
    }
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let net = Net::new(&KEEP2SHARE)?;
    check_with(&KEEP2SHARE, &net, url, cancel)
}

pub fn collect(url: &Url, cancel: &CancelToken) -> Result<Crawl, Error> {
    let net = Net::new(&KEEP2SHARE)?;
    collect_with(&KEEP2SHARE, &net, url, cancel)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let net = Net::new(&KEEP2SHARE)?;
        Self::resolve_with(&KEEP2SHARE, &net, url, cancel)
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn size(&self) -> Option<u64> {
        self.size
    }

    #[must_use]
    pub fn md5(&self) -> Option<&str> {
        self.md5.as_deref()
    }

    #[must_use]
    pub const fn max_chunks(&self, requested: usize) -> usize {
        if requested == 0 || requested > MAX_CHUNKS {
            MAX_CHUNKS
        } else {
            requested
        }
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        let net = Net::with_client(client.clone(), self.config);
        self.get_with(&net, headers, &CancelToken::default())
    }

    fn resolve_with(
        config: &'static Config,
        api: &dyn Api,
        url: &Url,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let Resource::File { id, referer, .. } = parse_with(config, url).ok_or(Error::Invalid)?
        else {
            return Err(Error::Page);
        };
        let info = fetch_info(config, api, &id, cancel)?;
        if !info.available {
            return Err(Error::Missing);
        }
        match info.access {
            Access::Premium => return Err(Error::Premium),
            Access::Private => return Err(Error::Private),
            Access::Public => {}
        }
        let direct = request_download_url(config, api, &info.id, referer.as_deref(), cancel)?;
        Ok(Self {
            config,
            id: info.id,
            referer,
            name: info.name,
            size: info.size,
            md5: info.md5,
            direct: Arc::new(Mutex::new(direct)),
        })
    }

    fn get_with(
        &self,
        api: &dyn Api,
        headers: &HeaderMap,
        cancel: &CancelToken,
    ) -> io::Result<Response> {
        for attempt in 0..2 {
            let current = self
                .direct
                .lock()
                .map_err(|_| io::Error::other(Error::Request))?
                .clone();
            let response = api.download(&current, headers)?;
            let status = response.status();
            let bad_content = looks_like_html_or_text(response.headers());
            if !bad_content && (status.is_success() || status == StatusCode::PARTIAL_CONTENT) {
                return Ok(response);
            }
            if attempt == 0
                && (status == StatusCode::UNAUTHORIZED
                    || status == StatusCode::GONE
                    || status == StatusCode::FORBIDDEN
                    || bad_content)
            {
                let renewed = request_download_url(
                    self.config,
                    api,
                    &self.id,
                    self.referer.as_deref(),
                    cancel,
                )
                .map_err(io::Error::other)?;
                if let Ok(mut guard) = self.direct.lock() {
                    *guard = renewed;
                }
                continue;
            }
            return Err(io::Error::other(classify_download_error(response)));
        }
        Err(io::Error::other(Error::Fatal))
    }
}

fn classify_download_error(response: Response) -> Error {
    let status = response.status();
    let retry = retry_after(response.headers(), 300);
    let mut buf = Vec::new();
    let _ = response.into_body().take(4096).read_to_end(&mut buf);
    let body = String::from_utf8_lossy(&buf);
    if body.contains("current tariff") && body.contains("download more files") {
        return Error::RateLimited(900);
    }
    match status {
        StatusCode::TOO_MANY_REQUESTS => Error::RateLimited(retry),
        StatusCode::NOT_FOUND => Error::Unavailable(1800),
        StatusCode::SERVICE_UNAVAILABLE => Error::Unavailable(300),
        StatusCode::INTERNAL_SERVER_ERROR => Error::Unavailable(900),
        _ if body.contains("An error occurred") => Error::Unavailable(900),
        _ => Error::Fatal,
    }
}

fn check_with(
    config: &Config,
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
) -> Result<Info, Error> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let Resource::File { id, .. } = parse_with(config, url).ok_or(Error::Invalid)? else {
        return Err(Error::Page);
    };
    fetch_info(config, api, &id, cancel)
}

fn fetch_info(
    config: &Config,
    api: &dyn Api,
    fid: &str,
    cancel: &CancelToken,
) -> Result<Info, Error> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let endpoint = config.api_url("/getfilesinfo").ok_or(Error::Invalid)?;
    let body = json!({ "ids": [fid], "extended_info": true }).to_string();
    let response = api.post_json(&endpoint, body).map_err(|_| Error::Request)?;
    let (status, headers, text) = read_text(response)?;
    if status == StatusCode::BAD_REQUEST
        && serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("message")?.as_str().map(str::to_owned))
            .as_deref()
            == Some("Invalid request params")
    {
        return Err(Error::Missing);
    }
    let root = parse_api_json(status, &headers, &text)?;
    let files = root
        .get("files")
        .and_then(Value::as_array)
        .ok_or(Error::Invalid)?;
    let item = files
        .iter()
        .find(|f| {
            f.get("id").and_then(Value::as_str) == Some(fid)
                || f.get("requested_id").and_then(Value::as_str) == Some(fid)
        })
        .ok_or(Error::Missing)?;
    if item.get("is_folder").and_then(Value::as_bool) == Some(true) {
        return Err(Error::Page);
    }
    Ok(parse_file_info(item, fid))
}

fn request_download_url(
    config: &Config,
    api: &dyn Api,
    fid: &str,
    referer: Option<&str>,
    cancel: &CancelToken,
) -> Result<Url, Error> {
    let endpoint = config.api_url("/geturl").ok_or(Error::Invalid)?;
    let mut payload = serde_json::Map::new();
    payload.insert("file_id".to_owned(), Value::String(fid.to_owned()));
    if let Some(site) = referer {
        payload.insert("url_referrer".to_owned(), Value::String(site.to_owned()));
    }
    let mut response_json = post_api(api, &endpoint, &Value::Object(payload.clone()))?;
    for loop_idx in 0..=MAX_WAIT_LOOPS {
        if let Some(raw_url) = response_json
            .get("url")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            return Url::parse(raw_url).map_err(|_| Error::Invalid);
        }
        let Some(free_key) = response_json
            .get("free_download_key")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Err(Error::Invalid);
        };
        let wait_secs = response_json
            .get("time_wait")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if wait_secs > MAX_INLINE_WAIT_SECS || loop_idx == MAX_WAIT_LOOPS {
            return Err(Error::RateLimited(wait_secs.max(60)));
        }
        if wait_secs > 0 && !api.pause(Duration::from_secs(wait_secs), cancel) {
            return Err(Error::Cancelled);
        }
        payload.insert(
            "free_download_key".to_owned(),
            Value::String(free_key.to_owned()),
        );
        response_json = post_api(api, &endpoint, &Value::Object(payload.clone()))?;
    }
    Err(Error::RateLimited(60))
}

fn collect_with(
    config: &Config,
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
) -> Result<Crawl, Error> {
    let Resource::Folder {
        id: root_id,
        referer,
    } = parse_with(config, url).ok_or(Error::Invalid)?
    else {
        return Err(Error::Invalid);
    };
    let mut queue = VecDeque::from([(root_id, Vec::<String>::new(), 0usize)]);
    let mut visited = HashSet::new();
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    let mut truncated = false;
    let mut seen_files = HashSet::new();
    let mut crawled_folders = 0usize;

    while let Some((folder_id, parent_path, depth)) = queue.pop_front() {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        if !visited.insert(folder_id.clone()) {
            continue;
        }
        if depth > MAX_DEPTH || crawled_folders >= MAX_FOLDERS {
            truncated = true;
            break;
        }
        crawled_folders += 1;
        match crawl_folder_pages(
            config,
            api,
            &folder_id,
            &parent_path,
            referer.as_deref(),
            cancel,
            &mut seen_files,
        ) {
            Ok((folder_entries, subfolders, hit_limit)) => {
                for entry in folder_entries {
                    if entries.len() >= MAX_FILES {
                        truncated = true;
                        break;
                    }
                    entries.push(entry);
                }
                if hit_limit || entries.len() >= MAX_FILES {
                    truncated = true;
                    break;
                }
                for (sub_id, sub_path) in subfolders {
                    queue.push_back((sub_id, sub_path, depth + 1));
                }
            }
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(err) if depth == 0 => return Err(err),
            Err(err) => {
                if let Ok(failed_url) =
                    Url::parse(&format!("https://{}/folder/{folder_id}", config.host))
                {
                    failures.push(FolderFailure {
                        url: failed_url,
                        folder: parent_path,
                        error: err,
                    });
                }
            }
        }
    }
    if entries.is_empty() && failures.is_empty() && !truncated {
        return Err(Error::Empty);
    }
    Ok(Crawl {
        entries,
        failures,
        truncated,
    })
}

fn crawl_folder_pages(
    config: &Config,
    api: &dyn Api,
    folder_id: &str,
    parent_path: &[String],
    referer: Option<&str>,
    cancel: &CancelToken,
    seen_files: &mut HashSet<String>,
) -> Result<FolderPage, Error> {
    let endpoint = config.api_url("/getfilestatus").ok_or(Error::Invalid)?;
    let mut entries = Vec::new();
    let mut subfolders = Vec::new();
    let mut offset = 0usize;
    let mut folder_path: Option<Vec<String>> = None;

    for _ in 0..MAX_PAGES {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let body = json!({ "id": folder_id, "limit": PAGE_LIMIT, "offset": offset }).to_string();
        let response = api.post_json(&endpoint, body).map_err(|_| Error::Request)?;
        let (status, headers, text) = read_text(response)?;
        if status == StatusCode::BAD_REQUEST {
            return Err(Error::Missing);
        }
        if status == StatusCode::FORBIDDEN {
            return Err(Error::Private);
        }
        let root = parse_api_json(status, &headers, &text)?;
        let path = folder_path.get_or_insert_with(|| {
            let mut next = parent_path.to_vec();
            if let Some(title) = root
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                next.push(safe_segment(title, folder_id));
            }
            next
        });
        let Some(items) = root.get("files").and_then(Value::as_array) else {
            if root.get("is_available").is_some() && root.get("id").is_none() {
                let info = parse_file_info(&root, folder_id);
                if seen_files.insert(info.id.clone()) {
                    entries.push(entry_from_info(config, info, path.clone(), referer)?);
                }
                return Ok((entries, subfolders, false));
            }
            return Err(Error::Invalid);
        };
        let mut added = 0usize;
        for item in items {
            let Some(item_id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let is_sub = item.get("is_folder").and_then(Value::as_bool) == Some(true)
                || item.get("type").and_then(Value::as_str) == Some("folder");
            if is_sub {
                subfolders.push((fix_content_id(item_id), path.clone()));
                added += 1;
            } else {
                let info = parse_file_info(item, item_id);
                if seen_files.insert(info.id.clone()) {
                    entries.push(entry_from_info(config, info, path.clone(), referer)?);
                    added += 1;
                }
            }
        }
        if added == 0 || items.len() < PAGE_LIMIT {
            return Ok((entries, subfolders, false));
        }
        offset += PAGE_LIMIT;
    }
    Ok((entries, subfolders, true))
}

fn entry_from_info(
    config: &Config,
    info: Info,
    folder: Vec<String>,
    referer: Option<&str>,
) -> Result<Entry, Error> {
    let mut stored = Url::parse(&format!("https://{}/file/{}", config.host, info.id))
        .map_err(|_| Error::Invalid)?;
    if let Some(site) = referer {
        stored.query_pairs_mut().append_pair("site", site);
    }
    Ok(Entry {
        stored,
        name: info.name,
        folder,
        size: info.size,
        md5: info.md5,
        access: info.access,
        available: info.available,
    })
}

fn post_api(api: &dyn Api, endpoint: &Url, body: &Value) -> Result<Value, Error> {
    let response = api
        .post_json(endpoint, body.to_string())
        .map_err(|_| Error::Request)?;
    let (status, headers, text) = read_text(response)?;
    parse_api_json(status, &headers, &text)
}

pub(crate) fn parse_api_json(
    status: StatusCode,
    headers: &HeaderMap,
    text: &str,
) -> Result<Value, Error> {
    let Ok(root) = serde_json::from_str::<Value>(text) else {
        return Err(status_error(status, headers));
    };
    let Some(obj) = root.as_object() else {
        return Err(Error::Invalid);
    };
    if let Some(err_str) = obj.get("errorCode").and_then(Value::as_str) {
        if err_str.eq_ignore_ascii_case("captcha_need_wait") {
            return Err(Error::RateLimited(60));
        }
        if err_str.eq_ignore_ascii_case("captcha_need_wait_daily") {
            return Err(Error::RateLimited(1800));
        }
    }
    let api_status = obj.get("status").and_then(Value::as_str);
    let err_num = obj
        .get("errorCode")
        .and_then(Value::as_i64)
        .or_else(|| obj.get("code").and_then(Value::as_i64));
    let Some(mut code) = err_num else {
        if status.is_success() {
            return Ok(root);
        }
        return Err(status_error(status, headers));
    };
    if code == 200 && api_status.is_some_and(|s| s.eq_ignore_ascii_case("success")) {
        return Ok(root);
    }
    let mut message = obj.get("message").and_then(Value::as_str);
    let mut time_remaining = None;
    if matches!(code, 21 | 22 | 42)
        && let Some(sub) = obj
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(Value::as_object)
        && let Some(sub_code) = sub.get("code").and_then(Value::as_i64)
    {
        code = sub_code;
        message = sub.get("message").and_then(Value::as_str).or(message);
        time_remaining = sub.get("timeRemaining").and_then(Value::as_str);
    }
    if message.is_some_and(|m| m.eq_ignore_ascii_case("File not available")) {
        return Err(Error::Missing);
    }
    Err(map_error_code(code, time_remaining, status, headers))
}

fn map_error_code(
    code: i64,
    time_remaining: Option<&str>,
    status: StatusCode,
    headers: &HeaderMap,
) -> Error {
    match code {
        1 | 6 => Error::RateLimited(900),
        2 => Error::RateLimited(FREE_RECONNECT_WAIT_SECS),
        3 | 7 | 9 | 11 | 42 => Error::Premium,
        4 | 8 | 10 => Error::Private,
        5 => {
            let secs = time_remaining
                .and_then(|s| s.split('.').next())
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|s| *s > 0)
                .unwrap_or(900);
            Error::RateLimited(secs)
        }
        20 => Error::Missing,
        21 | 22 => Error::Unavailable(300),
        23 => Error::Page,
        30 | 31 | 33 => Error::Captcha,
        71 => Error::RateLimited(1860),
        73 | 74 => Error::Fatal,
        _ => status_error(status, headers),
    }
}

fn status_error(status: StatusCode, headers: &HeaderMap) -> Error {
    match status {
        StatusCode::TOO_MANY_REQUESTS => Error::RateLimited(retry_after(headers, 180)),
        StatusCode::BAD_REQUEST => Error::Unavailable(300),
        StatusCode::FORBIDDEN => Error::Private,
        StatusCode::NOT_FOUND => Error::Missing,
        StatusCode::SERVICE_UNAVAILABLE => Error::Unavailable(retry_after(headers, 300)),
        _ => Error::Unavailable(180),
    }
}

fn parse_file_info(item: &Value, fallback_id: &str) -> Info {
    let real_id = item
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map_or_else(|| fix_content_id(fallback_id), fix_content_id);
    let available = item.get("is_available").and_then(Value::as_bool) != Some(false)
        && item.get("isDeleted").and_then(Value::as_bool) != Some(true);
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .map_or_else(|| real_id.clone(), |s| safe_segment(s, &real_id));
    let size = item.get("size").and_then(Value::as_u64);
    let md5 = item
        .get("md5")
        .and_then(Value::as_str)
        .filter(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    let mime = item
        .get("extended_info")
        .and_then(|v| v.get("content_type"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let access = match item.get("access").and_then(Value::as_str) {
        Some(a) if a.eq_ignore_ascii_case("premium") => Access::Premium,
        Some(a) if a.eq_ignore_ascii_case("private") => Access::Private,
        _ => Access::Public,
    };
    Info {
        id: real_id,
        name,
        size,
        md5,
        mime,
        access,
        available,
    }
}

fn single_label_domain(host: &str, domain: &str) -> bool {
    if host.eq_ignore_ascii_case(domain) {
        return true;
    }
    let Some(cut) = host.len().checked_sub(domain.len() + 1) else {
        return false;
    };
    let Some((prefix, rest)) = host.split_at_checked(cut) else {
        return false;
    };
    rest.starts_with('.')
        && rest[1..].eq_ignore_ascii_case(domain)
        && !prefix.is_empty()
        && !prefix.contains('.')
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn valid_file_id(id: &str) -> bool {
    id.len() >= 13
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_folder_id(id: &str) -> bool {
    id.len() >= 13 && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn percent_decode_name(raw: &str) -> Option<String> {
    let mut out = Vec::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn safe_segment(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if !cleaned.is_empty() && validate_name(&cleaned).is_ok() {
        cleaned
    } else {
        fallback.to_owned()
    }
}
