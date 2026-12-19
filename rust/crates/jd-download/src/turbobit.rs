mod net;
#[cfg(test)]
mod tests;

use crate::{probe::Response, providers::on_domain, publish::validate_name, transport::Client};
use http::{HeaderMap, StatusCode, header};
use jd_form::{cancel::CancelToken, entities};
use net::{Api, Net, looks_like_html_or_text, read_text, retry_after};
use reqwest::Url;
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    fmt,
    io::{self, Read},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const HOST: &str = "turbobit.net";
pub const DOMAINS: [&str; 51] = [
    "turbobit.net",
    "ifolder.com.ua",
    "turo-bit.net",
    "depositfiles.com.ua",
    "dlbit.net",
    "hotshare.biz",
    "sibit.net",
    "turbobit.ru",
    "xrfiles.ru",
    "turbabit.net",
    "filedeluxe.com",
    "filemaster.ru",
    "xn--80acmmcjdjkaga7e.xn--p1ai",
    "turboot.ru",
    "kilofile.com",
    "twobit.ru",
    "forum.flacmania.ru",
    "filhost.ru",
    "fayloobmennik.com",
    "rapidfile.tk",
    "turbo.to",
    "cccy.su",
    "turbo-bit.net",
    "turbobit.cc",
    "turbobit.pw",
    "turb.to",
    "turbo-bit.pw",
    "turbobit.cloud",
    "turbobit.online",
    "turbobit.live",
    "wayupload.com",
    "turb.cc",
    "turbobit5.net",
    "turbobith.net",
    "turbobi.pw",
    "turbobbit.com",
    "turbobyt.com",
    "trubobit.com",
    "turboget.net",
    "turbobiyt.net",
    "turbobif.com",
    "turbobite.net",
    "tourbobit.com",
    "turbobitn.com",
    "turbobeet.net",
    "turbobita.net",
    "turboobit.com",
    "turbobitt.net",
    "turbobyte.net",
    "trbt.cc",
    "torbobit.net",
];
pub const DEAD_DOMAINS: [&str; 22] = [
    "turbobbit.com",
    "ifolder.com.ua",
    "turbobitt.net",
    "cccy.su",
    "depositfiles.com.ua",
    "dlbit.net",
    "filedeluxe.com",
    "filhost.ru",
    "sibit.net",
    "turbabit.net",
    "turbo-bit.net",
    "turbo-bit.pw",
    "turbobit.cloud",
    "turbobit.live",
    "turbobit.online",
    "turbobit.pw",
    "turbobit.ru",
    "turbobit5.net",
    "turbobith.net",
    "turbobiyt.net",
    "turboobit.com",
    "turo-bit.net",
];
pub const MAX_CHUNKS: usize = 1;
pub const MAX_SIMULTANEOUS: usize = 1;
pub const LOOPBACK_VAR: &str = "JD_TURBOBIT_LOOPBACK_PORT";

const PAGE_LIMIT: usize = 100;
const MAX_PAGES: usize = 200;
const MAX_DEPTH: usize = 16;
const MAX_FOLDERS: usize = 256;
const MAX_FILES: usize = 20_000;
const MAX_INLINE_WAIT_SECS: u64 = 180;
type FolderPage = (Vec<Entry>, Vec<(String, Vec<String>)>, bool);
const RESERVED_PATHS: [&str; 14] = [
    "abuse",
    "faq",
    "files",
    "impressum",
    "linkchecker",
    "premium",
    "reseller",
    "rules",
    "rulesdownload",
    "favicon",
    "locale",
    "login",
    "reg",
    "upload",
];

#[derive(Debug, Clone, Copy)]
pub struct Config {
    pub host: &'static str,
    pub domains: &'static [&'static str],
    pub dead_domains: &'static [&'static str],
    pub needs_html_ending: bool,
    pub min_pre_download_wait_secs: u64,
    pub fallback_wait_secs: u64,
    pub loopback_var: &'static str,
}

pub const TURBOBIT: Config = Config {
    host: HOST,
    domains: &DOMAINS,
    dead_domains: &DEAD_DOMAINS,
    needs_html_ending: true,
    min_pre_download_wait_secs: 60,
    fallback_wait_secs: 600,
    loopback_var: LOOPBACK_VAR,
};

impl Config {
    #[must_use]
    pub fn matches_file_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        self.domains
            .iter()
            .any(|d| prefixed_domain(host, d, &["www", "new", "m"]))
    }

    #[must_use]
    pub fn matches_folder_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        self.domains
            .iter()
            .any(|d| prefixed_domain(host, d, &["www"]))
    }

    #[must_use]
    pub fn api_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        self.matches_file_host(host)
            || self
                .domains
                .iter()
                .any(|d| prefixed_domain(host, d, &["app"]))
    }

    #[must_use]
    pub fn media_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        self.domains.iter().any(|d| on_domain(host, d))
    }

    #[must_use]
    pub fn v2_url(&self, path: &str) -> Option<Url> {
        Url::parse(&format!("https://app.{}{path}", self.host)).ok()
    }

    #[must_use]
    pub fn content_url(&self, fid: &str) -> Option<Url> {
        let suffix = if self.needs_html_ending { ".html" } else { "" };
        Url::parse(&format!("https://{}/{fid}{suffix}", self.host)).ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Premium,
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
            Self::Invalid => f.write_str("Invalid or oversized Turbobit API response"),
            Self::Missing => f.write_str("Turbobit file or folder not found"),
            Self::Premium => {
                f.write_str("Turbobit file requires a premium account or exceeds free size limit")
            }
            Self::Captcha => {
                f.write_str("Turbobit requires CAPTCHA verification; open in a browser")
            }
            Self::Empty => f.write_str("Turbobit folder is empty"),
            Self::Request => f.write_str("Turbobit request failed"),
            Self::RateLimited(s) => {
                write!(f, "Turbobit download or IP limit reached; retry in {s}s")
            }
            Self::Unavailable(s) => {
                write!(f, "Turbobit file is temporarily unavailable; retry in {s}s")
            }
            Self::Limit => {
                f.write_str("Turbobit folder exceeds depth, folder, page or file bounds")
            }
            Self::Page => f.write_str("Use grab --expand on Turbobit folder links before queueing"),
            Self::Fatal => f.write_str("Turbobit download rejected as non-file or fatal error"),
            Self::Cancelled => f.write_str("Turbobit operation cancelled"),
            Self::Partial(n) => write!(f, "Turbobit folder crawl had {n} failed subfolder(s)"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    File { id: String },
    Folder { id: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub name: String,
    pub size: Option<u64>,
    pub exact_size: bool,
    pub premium_only: bool,
    pub available: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: String,
    pub folder: Vec<String>,
    pub estimated_size: Option<u64>,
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
pub fn media_host(host: &str) -> bool {
    TURBOBIT.media_host(host)
}

#[must_use]
pub fn parse(url: &Url) -> Option<Resource> {
    parse_with(&TURBOBIT, url)
}

#[must_use]
pub fn parse_with(config: &Config, url: &Url) -> Option<Resource> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.query().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let segs: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    if segs.len() == 3
        && segs[0].eq_ignore_ascii_case("download")
        && segs[1].eq_ignore_ascii_case("folder")
        && !segs[2].is_empty()
        && segs[2].bytes().all(|b| b.is_ascii_digit())
        && config.matches_folder_host(host)
    {
        return Some(Resource::Folder {
            id: segs[2].to_owned(),
        });
    }
    if !config.matches_file_host(host) {
        return None;
    }
    if segs.len() == 3
        && segs[0].eq_ignore_ascii_case("download")
        && segs[1].eq_ignore_ascii_case("free")
        && valid_lower_id(segs[2])
    {
        return Some(Resource::File {
            id: segs[2].to_owned(),
        });
    }
    if segs.len() == 4
        && segs[0].eq_ignore_ascii_case("download")
        && segs[1].eq_ignore_ascii_case("redirect")
        && valid_alnum_id(segs[2])
        && valid_lower_id(segs[3])
    {
        return Some(Resource::File {
            id: segs[3].to_owned(),
        });
    }
    if segs.len() == 1 {
        if let Some(id) = segs[0].strip_suffix(".html")
            && valid_alnum_id(id)
        {
            return Some(Resource::File { id: id.to_owned() });
        }
        if !config.needs_html_ending
            && valid_alnum_id(segs[0])
            && !RESERVED_PATHS
                .iter()
                .any(|r| segs[0].eq_ignore_ascii_case(r))
        {
            return Some(Resource::File {
                id: segs[0].to_owned(),
            });
        }
    }
    if segs.len() == 2
        && valid_alnum_id(segs[0])
        && std::path::Path::new(segs[1])
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
        && segs[1].len() > 5
    {
        return Some(Resource::File {
            id: segs[0].to_owned(),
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
    canonical_with(&TURBOBIT, url)
}

#[must_use]
pub fn canonical_with(config: &Config, url: &Url) -> Option<Url> {
    match parse_with(config, url)? {
        Resource::File { id } => config.content_url(&id),
        Resource::Folder { id } => {
            Url::parse(&format!("https://{}/download/folder/{id}", config.host)).ok()
        }
    }
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    link_id_with(&TURBOBIT, url)
}

#[must_use]
pub fn link_id_with(config: &Config, url: &Url) -> Option<String> {
    match parse_with(config, url)? {
        Resource::File { id } => Some(format!("{}://{id}", config.host)),
        Resource::Folder { id } => Some(format!("{}://folder/{id}", config.host)),
    }
}

#[must_use]
pub fn extract_md5(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case("md5"))
        .map(|(_, v)| v.into_owned())
        .filter(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(|h| h.to_ascii_lowercase())
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    let net = Net::new(&TURBOBIT)?;
    check_with(&TURBOBIT, &net, url, cancel)
}

pub fn collect(url: &Url, cancel: &CancelToken) -> Result<Crawl, Error> {
    let net = Net::new(&TURBOBIT)?;
    collect_with(&TURBOBIT, &net, url, cancel)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let net = Net::new(&TURBOBIT)?;
        Self::resolve_with(&TURBOBIT, &net, url, cancel)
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
        let Resource::File { id } = parse_with(config, url).ok_or(Error::Invalid)? else {
            return Err(Error::Page);
        };
        let info = fetch_info(config, api, &id, cancel)?;
        if !info.available {
            return Err(Error::Missing);
        }
        if info.premium_only {
            return Err(Error::Premium);
        }
        let direct = request_free_download(config, api, &id, cancel)?;
        let md5 = extract_md5(&direct);
        Ok(Self {
            config,
            id,
            name: info.name,
            size: info.size,
            md5,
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
            let empty_body = response
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                == Some(0);
            if !bad_content
                && !empty_body
                && (status.is_success() || status == StatusCode::PARTIAL_CONTENT)
            {
                return Ok(response);
            }
            if attempt == 0
                && (status == StatusCode::FORBIDDEN
                    || status == StatusCode::GONE
                    || status == StatusCode::UNAUTHORIZED
                    || bad_content)
            {
                let renewed = request_free_download(self.config, api, &self.id, cancel)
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
    if body.contains("reached the limit of downloads from this IP") {
        return Error::RateLimited(3600);
    }
    if body.contains("Our service is currently unavailable in your country") {
        return Error::Fatal;
    }
    if body.contains("Your IP exceeded the max") {
        return Error::RateLimited(1800);
    }
    if body.contains("Try to download it once again after") {
        return Error::Unavailable(1200);
    }
    match status {
        StatusCode::TOO_MANY_REQUESTS => Error::RateLimited(retry),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE => {
            Error::Unavailable(300)
        }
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
    let Resource::File { id } = parse_with(config, url).ok_or(Error::Invalid)? else {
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
    let endpoint = config.v2_url("/api/download/info").ok_or(Error::Invalid)?;
    let body = json!({
        "fileId": fid,
        "referrer": Value::Null,
        "site": Value::Null,
        "shortDomain": "",
    })
    .to_string();
    let root = post_v2(api, &endpoint, body, None)?;
    let file = root
        .get("file")
        .and_then(Value::as_object)
        .ok_or(Error::Invalid)?;
    let size = file.get("size").and_then(Value::as_u64);
    let name = file
        .get("name")
        .and_then(Value::as_str)
        .map_or_else(|| fid.to_owned(), |s| safe_segment(s, fid));
    let flag_premium = root
        .get("premiumOnlyDownload")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let over_free_limit = match (size, root.get("freeDownloadSize").and_then(Value::as_u64)) {
        (Some(sz), Some(limit)) => sz > limit,
        _ => false,
    };
    Ok(Info {
        id: fid.to_owned(),
        name,
        size,
        exact_size: size.is_some(),
        premium_only: flag_premium || over_free_limit,
        available: true,
    })
}

fn request_free_download(
    config: &Config,
    api: &dyn Api,
    fid: &str,
    cancel: &CancelToken,
) -> Result<Url, Error> {
    let init_url = config
        .v2_url("/api/download/free/init")
        .ok_or(Error::Invalid)?;
    let init_json = post_v2(api, &init_url, json!({ "fileId": fid }).to_string(), None)?;
    if let Some(delay) = init_json
        .get("ipBan")
        .and_then(|v| v.get("delay"))
        .and_then(Value::as_u64)
    {
        return Err(Error::RateLimited(delay.max(60)));
    }
    if let Some(raw_url) = init_json
        .get("downloadUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return parse_direct_url(raw_url);
    }
    let captcha_url = config.v2_url("/api/captcha").ok_or(Error::Invalid)?;
    let captcha_resp = api.get_xhr(&captcha_url).map_err(|_| Error::Request)?;
    let (status, headers, text) = read_text(captcha_resp)?;
    let captcha_json = parse_v2_json(status, &headers, &text)?;
    let driver = captcha_json
        .get("driver")
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    if !driver.eq_ignore_ascii_case("none") {
        return Err(Error::Captcha);
    }
    let delay = captcha_json
        .get("delay")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    if delay > MAX_INLINE_WAIT_SECS {
        return Err(Error::RateLimited(delay));
    }
    if delay > 0 && !api.pause(Duration::from_secs(delay), cancel) {
        return Err(Error::Cancelled);
    }
    let prep_url = config
        .v2_url("/api/download/free/prepare")
        .ok_or(Error::Invalid)?;
    let _ = post_v2(api, &prep_url, json!({ "fileId": fid }).to_string(), None)?;
    let start_url = config
        .v2_url("/api/download/free/start")
        .ok_or(Error::Invalid)?;
    let referer = format!("https://new.{}/download/started/{fid}", config.host);
    let start_json = post_v2(
        api,
        &start_url,
        json!({ "fileId": fid }).to_string(),
        Some(&referer),
    )?;
    let raw_url = start_json
        .get("downloadUrl")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(Error::Invalid)?;
    parse_direct_url(raw_url)
}

fn parse_direct_url(raw: &str) -> Result<Url, Error> {
    let fixed = fix_raw_percent(raw);
    Url::parse(&fixed).map_err(|_| Error::Invalid)
}

fn fix_raw_percent(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && !(i + 2 < bytes.len()
                && bytes[i + 1].is_ascii_hexdigit()
                && bytes[i + 2].is_ascii_hexdigit())
        {
            out.push_str("%25");
            i += 1;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn collect_with(
    config: &Config,
    api: &dyn Api,
    url: &Url,
    cancel: &CancelToken,
) -> Result<Crawl, Error> {
    let Resource::Folder { id: root_id } = parse_with(config, url).ok_or(Error::Invalid)? else {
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
                if let Ok(failed_url) = Url::parse(&format!(
                    "https://{}/download/folder/{folder_id}",
                    config.host
                )) {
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
    cancel: &CancelToken,
    seen_files: &mut HashSet<String>,
) -> Result<FolderPage, Error> {
    let mut entries = Vec::new();
    let mut subfolders = Vec::new();
    let mut folder_path: Option<Vec<String>> = None;

    for page in 1..=MAX_PAGES {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let nd = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let grid_url = Url::parse(&format!(
            "https://{}/downloadfolder/gridFile?rootId={folder_id}&currentId={folder_id}&_search=false&nd={nd}&rows={PAGE_LIMIT}&page={page}&sidx=name&sord=asc",
            config.host
        ))
        .map_err(|_| Error::Invalid)?;
        let resp = api.get_xhr(&grid_url).map_err(|_| Error::Request)?;
        let (status, headers, text) = read_text(resp)?;
        if status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND {
            return Err(Error::Missing);
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Error::RateLimited(retry_after(&headers, 180)));
        }
        if !status.is_success() {
            return Err(Error::Unavailable(300));
        }
        let root: Value = serde_json::from_str(&text).map_err(|_| Error::Invalid)?;
        let max_page = usize::try_from(root.get("total").and_then(Value::as_u64).unwrap_or(1))
            .unwrap_or(MAX_PAGES);
        let records = root.get("records").and_then(Value::as_u64).unwrap_or(0);
        let path = folder_path.get_or_insert_with(|| {
            let mut next = parent_path.to_vec();
            if let Some(title) = root
                .pointer("/userdata/path/0/name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                next.push(safe_segment(title, folder_id));
            }
            next
        });
        if records == 0 && page == 1 {
            return Err(Error::Empty);
        }
        let rows = root
            .get("rows")
            .and_then(Value::as_array)
            .ok_or(Error::Invalid)?;
        for row in rows {
            let Some(item_id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            if !item_id.is_empty() && item_id.bytes().all(|b| b.is_ascii_digit()) {
                subfolders.push((item_id.to_owned(), path.clone()));
                continue;
            }
            if !valid_alnum_id(item_id) || !seen_files.insert(item_id.to_owned()) {
                continue;
            }
            let cell = row.get("cell").and_then(Value::as_array);
            let raw_name = cell
                .and_then(|c| c.get(2))
                .and_then(Value::as_str)
                .and_then(extract_anchor_text)
                .map(|s| entities::try_decode(&s).unwrap_or(s));
            let name = raw_name
                .as_deref()
                .map_or_else(|| item_id.to_owned(), |s| safe_segment(s, item_id));
            let estimated_size = cell
                .and_then(|c| c.get(3))
                .and_then(Value::as_str)
                .and_then(parse_human_size);
            let stored = config.content_url(item_id).ok_or(Error::Invalid)?;
            entries.push(Entry {
                stored,
                name,
                folder: path.clone(),
                estimated_size,
            });
        }
        if page >= max_page || rows.len() < PAGE_LIMIT {
            return Ok((entries, subfolders, false));
        }
    }
    Ok((entries, subfolders, true))
}

fn post_v2(
    api: &dyn Api,
    endpoint: &Url,
    body: String,
    referer: Option<&str>,
) -> Result<Value, Error> {
    let resp = api
        .post_json(endpoint, body, referer)
        .map_err(|_| Error::Request)?;
    let (status, headers, text) = read_text(resp)?;
    parse_v2_json(status, &headers, &text)
}

pub(crate) fn parse_v2_json(
    status: StatusCode,
    headers: &HeaderMap,
    text: &str,
) -> Result<Value, Error> {
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::RateLimited(retry_after(headers, 180)));
    }
    let Ok(root) = serde_json::from_str::<Value>(text) else {
        return Err(Error::Unavailable(60));
    };
    let Some(obj) = root.as_object() else {
        if root.as_array().is_some_and(Vec::is_empty) {
            return Ok(Value::Object(serde_json::Map::new()));
        }
        return Err(Error::Invalid);
    };
    let error_key = obj.get("error_name").and_then(Value::as_str);
    let message = obj.get("message").and_then(Value::as_str);
    if error_key.is_none() && message.is_none() {
        return Ok(root);
    }
    if let Some(key) = error_key {
        if key.eq_ignore_ascii_case("invalid_captcha") {
            return Err(Error::Captcha);
        }
        if key.eq_ignore_ascii_case("file_is_not_available_for_download") {
            return Err(Error::Missing);
        }
        return Err(Error::Fatal);
    }
    if message.is_some_and(|m| m.eq_ignore_ascii_case("File size is greater than allowed")) {
        return Err(Error::Premium);
    }
    Err(Error::Fatal)
}

fn extract_anchor_text(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let idx = lower
        .find("target='_blank'")
        .or_else(|| lower.find("target=\"_blank\""))?;
    let after = &html[idx..];
    let gt = after.find('>')?;
    let body = &after[gt + 1..];
    let end = body.to_ascii_lowercase().find("</a>")?;
    let trimmed = body[..end].trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub(crate) fn parse_human_size(raw: &str) -> Option<u64> {
    let clean = raw.trim().replace(',', ".");
    let mut parts = clean.split_whitespace();
    let num_str = parts.next()?;
    let unit = parts.next().unwrap_or("B").to_ascii_uppercase();
    let factor: u128 = match unit.as_str() {
        "B" => 1,
        "KB" | "K" => 1_000,
        "KIB" => 1_024,
        "MB" | "M" => 1_000_000,
        "MIB" => 1_048_576,
        "GB" | "G" => 1_000_000_000,
        "GIB" => 1_073_741_824,
        "TB" | "T" => 1_000_000_000_000,
        "TIB" => 1_099_511_627_776,
        _ => return None,
    };
    let (whole_str, frac_str) = num_str.split_once('.').unwrap_or((num_str, ""));
    let whole: u128 = whole_str.parse().ok()?;
    let mut total = whole.checked_mul(factor)?;
    if !frac_str.is_empty() {
        let take = frac_str.len().min(6);
        let frac: u128 = frac_str[..take].parse().ok()?;
        let denom = 10u128.pow(u32::try_from(take).ok()?);
        total = total.checked_add((frac.checked_mul(factor)? + denom / 2) / denom)?;
    }
    u64::try_from(total).ok()
}

fn prefixed_domain(host: &str, domain: &str, prefixes: &[&str]) -> bool {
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
        && prefixes.iter().any(|p| prefix.eq_ignore_ascii_case(p))
}

fn valid_alnum_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn valid_lower_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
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
