mod net;
#[cfg(test)]
mod tests;

use crate::{probe::Response, publish::validate_name, transport::Client};
use base64::Engine as _;
use http::{HeaderMap, HeaderValue, StatusCode};
use jd_form::{cancel::CancelToken, entities};
use net::{Api, Net, Session, api_headers, is_downloadable, read_text, redirect};
use regex::Regex;
use reqwest::Url;
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    io,
    sync::{Arc, Mutex, OnceLock},
};

pub const DOMAINS: [&str; 2] = ["mediafire.com", "mfi.re"];
pub const MAX_CHUNKS: usize = 15;
pub const LOOPBACK_VAR: &str = "JD_MEDIAFIRE_LOOPBACK_PORT";
const MAX_DEPTH: usize = 10;
const MAX_FOLDERS: usize = 256;
const MAX_PAGES: usize = 200;
const MAX_FILES: usize = 10_000;
const MAX_DOWNLOAD_HOPS: usize = 6;
const SERVER_WAIT_SECS: u64 = 1800;
const REPAIR_WAIT_SECS: u64 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Private,
    Password,
    Captcha,
    Malware,
    RateLimited(u64),
    Unavailable(u64),
    AccountRestriction,
    Empty,
    Request,
    Limit,
    Page,
    Cancelled,
    Fatal,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid => f.write_str("Invalid or oversized MediaFire response"),
            Self::Missing => f.write_str("MediaFire file or folder not found or removed"),
            Self::Private => {
                f.write_str("MediaFire file or folder is private or requires permission")
            }
            Self::Password => f.write_str("MediaFire file requires a password"),
            Self::Captcha => f.write_str("MediaFire requires a browser CAPTCHA"),
            Self::Malware => f.write_str("MediaFire flagged this file as malicious"),
            Self::RateLimited(secs) => {
                write!(
                    f,
                    "MediaFire download threshold reached; retry after {secs}s"
                )
            }
            Self::Unavailable(secs) => {
                write!(
                    f,
                    "MediaFire file temporarily unavailable; retry after {secs}s"
                )
            }
            Self::AccountRestriction => {
                f.write_str("MediaFire restricted download due to uploader account limits")
            }
            Self::Empty => f.write_str("MediaFire folder is empty"),
            Self::Request => f.write_str("MediaFire request failed"),
            Self::Limit => {
                f.write_str("MediaFire folder tree exceeds depth, folder, page or file bounds")
            }
            Self::Page => f.write_str("Use grab on MediaFire folder links before queueing"),
            Self::Cancelled => f.write_str("MediaFire operation cancelled"),
            Self::Fatal => f.write_str("MediaFire returned a fatal error"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    File {
        id: String,
        name: Option<String>,
        direct: Option<Url>,
    },
    Folder {
        id: String,
    },
    Multi(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub stored: Url,
    pub id: String,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub sha256: Option<String>,
    pub private: bool,
    pub password_protected: bool,
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: String,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub sha256: Option<String>,
    pub private: bool,
    pub password_protected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlResult {
    pub entries: Vec<Entry>,
    pub failures: Vec<(Url, Error)>,
}

#[derive(Clone)]
pub struct File {
    page: Url,
    name: Option<String>,
    size: Option<u64>,
    md5: Option<String>,
    sha256: Option<String>,
    direct: Arc<Mutex<Option<Url>>>,
    cookies: Arc<Mutex<Option<HeaderValue>>>,
}

#[must_use]
pub fn is_folder_id(id: &str) -> bool {
    id.len() == 13 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn valid_content_id(id: &str) -> bool {
    (8..=32).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn is_direct_cdn_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("download") else {
        return false;
    };
    let Some((digits, domain)) = rest.split_once('.') else {
        return false;
    };
    !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && matches!(domain, "mediafire.com" | "mediafirecdn.com")
}

#[must_use]
pub fn media_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let base = lower
        .strip_prefix("www.")
        .or_else(|| lower.strip_prefix("app."))
        .unwrap_or(&lower);
    DOMAINS.contains(&base) || is_direct_cdn_host(&lower)
}

fn web_origin_ok(url: &Url) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    let base = lower
        .strip_prefix("www.")
        .or_else(|| lower.strip_prefix("app."))
        .unwrap_or(&lower);
    DOMAINS.contains(&base)
}

fn direct_origin_ok(url: &Url) -> bool {
    if url.scheme() != "https"
        || url.port().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return false;
    }
    url.host_str().is_some_and(is_direct_cdn_host)
}

#[must_use]
pub fn parse(url: &Url) -> Option<Resource> {
    if direct_origin_ok(url) {
        let segs: Vec<&str> = url
            .path_segments()
            .map(|it| it.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        if segs.len() >= 3 && valid_content_id(segs[1]) {
            return Some(Resource::File {
                id: segs[1].to_owned(),
                name: safe_name(segs[2]),
                direct: Some(url.clone()),
            });
        }
        return None;
    }
    if !web_origin_ok(url) {
        return None;
    }
    parse_web(url)
}

fn parse_web(url: &Url) -> Option<Resource> {
    if let Some((_, qk)) = url
        .query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case("quickkey"))
        && valid_content_id(&qk)
    {
        return Some(Resource::File {
            id: qk.into_owned(),
            name: None,
            direct: None,
        });
    }
    let segs: Vec<&str> = url
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    if let [first, second, rest @ ..] = segs.as_slice() {
        let kind = first.to_ascii_lowercase();
        if kind == "folder" {
            return parse_folder_segment(second);
        }
        if matches!(
            kind.as_str(),
            "download" | "file" | "file_premium" | "listen" | "watch" | "view"
        ) && valid_content_id(second)
        {
            let name = rest.first().and_then(|s| safe_name(s));
            return Some(Resource::File {
                id: (*second).to_owned(),
                name,
                direct: None,
            });
        }
    }
    if let Some(q) = url.query() {
        let raw = q.split('&').next().unwrap_or("");
        if matches!(segs.as_slice(), ["download.php" | "i"]) && valid_content_id(raw) {
            return Some(Resource::File {
                id: raw.to_owned(),
                name: None,
                direct: None,
            });
        }
        if segs.is_empty() && !raw.is_empty() && !raw.contains('=') {
            return parse_query_ids(raw);
        }
    }
    None
}

fn parse_folder_segment(raw: &str) -> Option<Resource> {
    if raw.contains(',') {
        let ids: Vec<String> = raw
            .split(',')
            .filter(|s| valid_content_id(s))
            .map(str::to_owned)
            .collect();
        return (!ids.is_empty()).then_some(Resource::Multi(ids));
    }
    if is_folder_id(raw) && valid_content_id(raw) {
        return Some(Resource::Folder { id: raw.to_owned() });
    }
    None
}

fn parse_query_ids(raw: &str) -> Option<Resource> {
    if raw.contains(',') {
        let ids: Vec<String> = raw
            .split(',')
            .filter(|s| valid_content_id(s))
            .map(str::to_owned)
            .collect();
        return (!ids.is_empty()).then_some(Resource::Multi(ids));
    }
    if !valid_content_id(raw) {
        return None;
    }
    if is_folder_id(raw) {
        Some(Resource::Folder { id: raw.to_owned() })
    } else {
        Some(Resource::File {
            id: raw.to_owned(),
            name: None,
            direct: None,
        })
    }
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    matches!(parse(url), Some(Resource::File { .. }))
}

#[must_use]
pub fn is_folder(url: &Url) -> bool {
    matches!(
        parse(url),
        Some(Resource::Folder { .. } | Resource::Multi(_))
    )
}

#[must_use]
pub fn is_supported(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    match parse(url)? {
        Resource::File { id, .. } => file_url(&id).ok(),
        Resource::Folder { id } => folder_url(&id).ok(),
        Resource::Multi(ids) => Url::parse(&format!(
            "https://www.mediafire.com/folder/{}",
            ids.join(",")
        ))
        .ok(),
    }
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    match parse(url)? {
        Resource::File { id, .. } => Some(format!("mediafire.com://{id}")),
        Resource::Folder { id } => Some(format!("mediafire.com://folder/{id}")),
        Resource::Multi(ids) => Some(format!("mediafire.com://multi/{}", ids.join(","))),
    }
}

fn file_url(id: &str) -> Result<Url, Error> {
    Url::parse(&format!("https://www.mediafire.com/file/{id}")).map_err(|_| Error::Invalid)
}

fn folder_url(id: &str) -> Result<Url, Error> {
    Url::parse(&format!("https://www.mediafire.com/folder/{id}")).map_err(|_| Error::Invalid)
}

fn api_url(command: &str, params: &[(&str, &str)]) -> Result<Url, Error> {
    let mut url = Url::parse(&format!("https://www.mediafire.com/api/1.5/{command}"))
        .map_err(|_| Error::Invalid)?;
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
        pairs.append_pair("response_format", "json");
    }
    Ok(url)
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<FileInfo, Error> {
    let net = Net::new()?;
    check_with(&net, url, Some(cancel))
}

pub(crate) fn check_with<A: Api + ?Sized>(
    api: &A,
    url: &Url,
    cancel: Option<&CancelToken>,
) -> Result<FileInfo, Error> {
    let id = match parse(url) {
        Some(Resource::File { id, .. }) => id,
        Some(Resource::Folder { .. } | Resource::Multi(_)) => return Err(Error::Page),
        None => return Err(Error::Invalid),
    };
    let mut session = Session::new(api, cancel);
    fetch_file_info(&mut session, &id)
}

fn fetch_file_info<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    id: &str,
) -> Result<FileInfo, Error> {
    let url = api_url("file/get_info.php", &[("quick_key", id)])?;
    let page = session.get(&url, &api_headers())?;
    let resp = parse_api_response(&page.body)?;
    let info_val = resp
        .get("file_info")
        .or_else(|| {
            resp.get("file_infos")
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
        })
        .ok_or(Error::Missing)?;
    let info = parse_file_info_value(id, info_val)?;
    if info.deleted {
        return Err(Error::Missing);
    }
    Ok(info)
}

fn parse_api_response(body: &str) -> Result<Value, Error> {
    let root: Value = serde_json::from_str(body).map_err(|_| Error::Invalid)?;
    let resp = root.get("response").ok_or(Error::Invalid)?;
    let result = resp
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if result.eq_ignore_ascii_case("Error") {
        let code = resp.get("error").and_then(Value::as_i64).unwrap_or(-1);
        return Err(match code {
            104 | 110 | 111 | 114 => Error::Missing,
            173 => Error::Private,
            _ => Error::Fatal,
        });
    }
    Ok(resp.clone())
}

fn parse_file_info_value(fallback_id: &str, v: &Value) -> Result<FileInfo, Error> {
    let id = v
        .get("quickkey")
        .and_then(Value::as_str)
        .filter(|s| valid_content_id(s))
        .unwrap_or(fallback_id)
        .to_owned();
    let name = v
        .get("filename")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let size = v.get("size").and_then(parse_u64);
    let hash = v.get("hash").and_then(Value::as_str).unwrap_or_default();
    let md5 = is_hex(hash, 32).then(|| hash.to_ascii_lowercase());
    let sha256 = is_hex(hash, 64).then(|| hash.to_ascii_lowercase());
    let privacy = v.get("privacy").and_then(Value::as_str).unwrap_or("public");
    let private = !privacy.eq_ignore_ascii_case("public");
    let pw_str = v
        .get("password_protected")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let password_protected = pw_str.eq_ignore_ascii_case("yes")
        || pw_str.eq_ignore_ascii_case("true")
        || v.get("password_protected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let delete_date = v
        .get("delete_date")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let deleted = is_iso_date(delete_date);
    Ok(FileInfo {
        stored: file_url(&id)?,
        id,
        name,
        size,
        md5,
        sha256,
        private,
        password_protected,
        deleted,
    })
}

fn is_iso_date(raw: &str) -> bool {
    let b = raw.as_bytes();
    b.len() >= 10
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit)
}

fn parse_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
}

fn is_hex(raw: &str, len: usize) -> bool {
    raw.len() == len && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn collect(url: &Url, cancel: &CancelToken) -> Result<CrawlResult, Error> {
    let net = Net::new()?;
    collect_with(&net, url, Some(cancel))
}

pub(crate) fn collect_with<A: Api + ?Sized>(
    api: &A,
    url: &Url,
    cancel: Option<&CancelToken>,
) -> Result<CrawlResult, Error> {
    let mut session = Session::new(api, cancel);
    match parse(url) {
        Some(Resource::Folder { id }) => crawl_folder_tree(&mut session, &id),
        Some(Resource::Multi(ids)) => crawl_multi(&mut session, &ids),
        Some(Resource::File { .. }) => Err(Error::Page),
        None => Err(Error::Invalid),
    }
}

fn crawl_multi<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    ids: &[String],
) -> Result<CrawlResult, Error> {
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    let mut seen = HashSet::new();
    for (index, id) in ids.iter().enumerate() {
        session.check()?;
        if index >= MAX_FOLDERS || entries.len() >= MAX_FILES {
            failures.push((
                if is_folder_id(id) {
                    folder_url(id)?
                } else {
                    file_url(id)?
                },
                Error::Limit,
            ));
            break;
        }
        if is_folder_id(id) {
            match crawl_folder_tree(session, id) {
                Ok(res) => {
                    for e in res.entries {
                        if entries.len() >= MAX_FILES {
                            failures.push((folder_url(id)?, Error::Limit));
                            break;
                        }
                        if seen.insert(e.stored.as_str().to_owned()) {
                            entries.push(e);
                        }
                    }
                    failures.extend(res.failures);
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(err) => failures.push((folder_url(id)?, err)),
            }
        } else {
            match fetch_file_info(session, id) {
                Ok(info) => {
                    if seen.insert(info.stored.as_str().to_owned()) {
                        let name = info
                            .name
                            .and_then(|n| safe_name(&n))
                            .unwrap_or_else(|| info.id.clone());
                        entries.push(Entry {
                            stored: info.stored,
                            name,
                            folder: Vec::new(),
                            size: info.size,
                            md5: info.md5,
                            sha256: info.sha256,
                            private: info.private,
                            password_protected: info.password_protected,
                        });
                    }
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(err) => failures.push((file_url(id)?, err)),
            }
        }
    }
    if entries.is_empty() && failures.is_empty() {
        return Err(Error::Empty);
    }
    Ok(CrawlResult { entries, failures })
}

struct FolderTask {
    id: String,
    path: Vec<String>,
    depth: usize,
}

fn crawl_folder_tree<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    root_id: &str,
) -> Result<CrawlResult, Error> {
    let mut queue = VecDeque::new();
    queue.push_back(FolderTask {
        id: root_id.to_owned(),
        path: Vec::new(),
        depth: 0,
    });
    let mut seen_folders = HashSet::new();
    let mut seen_files = HashSet::new();
    let mut entries = Vec::new();
    let mut failures = Vec::new();
    let mut folders_visited = 0usize;

    while let Some(task) = queue.pop_front() {
        session.check()?;
        if !seen_folders.insert(task.id.clone()) {
            continue;
        }
        folders_visited += 1;
        let is_root = task.depth == 0;
        let url = folder_url(&task.id)?;
        if folders_visited > MAX_FOLDERS {
            failures.push((url, Error::Limit));
            break;
        }
        match crawl_single_folder(session, &task, &mut seen_files, &mut entries, &mut queue) {
            Ok(()) => {}
            Err(err) if is_root && entries.is_empty() && queue.is_empty() => return Err(err),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(err) => failures.push((url, err)),
        }
    }
    if entries.is_empty() && failures.is_empty() {
        return Err(Error::Empty);
    }
    Ok(CrawlResult { entries, failures })
}

fn crawl_single_folder<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    task: &FolderTask,
    seen_files: &mut HashSet<String>,
    entries: &mut Vec<Entry>,
    queue: &mut VecDeque<FolderTask>,
) -> Result<(), Error> {
    let info_url = api_url("folder/get_info.php", &[("folder_key", &task.id)])?;
    let page = session.get(&info_url, &api_headers())?;
    let resp = parse_api_response(&page.body)?;
    let info = resp.get("folder_info").ok_or(Error::Missing)?;
    let folder_name = info
        .get("name")
        .and_then(Value::as_str)
        .and_then(safe_name)
        .unwrap_or_else(|| task.id.clone());
    let file_count = info.get("file_count").and_then(parse_u64).unwrap_or(0);
    let folder_count = info.get("folder_count").and_then(parse_u64).unwrap_or(0);
    if file_count == 0 && folder_count == 0 {
        return if task.depth == 0 {
            Err(Error::Empty)
        } else {
            Ok(())
        };
    }
    let mut current_path = task.path.clone();
    if current_path.is_empty() {
        current_path.push(folder_name);
    }
    if file_count > 0 {
        paginate_files(session, &task.id, &current_path, seen_files, entries)?;
    }
    if folder_count > 0 {
        paginate_folders(session, &task.id, &current_path, task.depth, queue)?;
    }
    Ok(())
}

fn paginate_files<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    folder_id: &str,
    current_path: &[String],
    seen_files: &mut HashSet<String>,
    entries: &mut Vec<Entry>,
) -> Result<(), Error> {
    for chunk in 1..=MAX_PAGES {
        session.check()?;
        let chunk_str = chunk.to_string();
        let url = api_url(
            "folder/get_content.php",
            &[
                ("folder_key", folder_id),
                ("content_type", "files"),
                ("chunk", &chunk_str),
            ],
        )?;
        let page = session.get(&url, &api_headers())?;
        let resp = parse_api_response(&page.body)?;
        let content = resp.get("folder_content").ok_or(Error::Invalid)?;
        let files = content
            .get("files")
            .and_then(Value::as_array)
            .ok_or(Error::Invalid)?;
        for item in files {
            let info = parse_file_info_value("", item)?;
            if info.id.is_empty() || info.deleted || !seen_files.insert(info.id.clone()) {
                continue;
            }
            if entries.len() >= MAX_FILES {
                return Err(Error::Limit);
            }
            let name = info
                .name
                .and_then(|n| safe_name(&n))
                .unwrap_or_else(|| info.id.clone());
            entries.push(Entry {
                stored: info.stored,
                name,
                folder: current_path.to_vec(),
                size: info.size,
                md5: info.md5,
                sha256: info.sha256,
                private: info.private,
                password_protected: info.password_protected,
            });
        }
        let more = content
            .get("more_chunks")
            .and_then(Value::as_str)
            .unwrap_or("no");
        if !more.eq_ignore_ascii_case("yes") || files.is_empty() {
            break;
        }
        if chunk == MAX_PAGES {
            return Err(Error::Limit);
        }
    }
    Ok(())
}

fn paginate_folders<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    folder_id: &str,
    current_path: &[String],
    depth: usize,
    queue: &mut VecDeque<FolderTask>,
) -> Result<(), Error> {
    for chunk in 1..=MAX_PAGES {
        session.check()?;
        let chunk_str = chunk.to_string();
        let url = api_url(
            "folder/get_content.php",
            &[
                ("folder_key", folder_id),
                ("content_type", "folders"),
                ("chunk", &chunk_str),
            ],
        )?;
        let page = session.get(&url, &api_headers())?;
        let resp = parse_api_response(&page.body)?;
        let content = resp.get("folder_content").ok_or(Error::Invalid)?;
        let folders = content
            .get("folders")
            .and_then(Value::as_array)
            .ok_or(Error::Invalid)?;
        for item in folders {
            let Some(key) = item
                .get("folderkey")
                .and_then(Value::as_str)
                .filter(|k| is_folder_id(k))
            else {
                continue;
            };
            if depth + 1 > MAX_DEPTH || queue.len() >= MAX_FOLDERS {
                return Err(Error::Limit);
            }
            let title = item
                .get("name")
                .and_then(Value::as_str)
                .and_then(safe_name)
                .unwrap_or_else(|| key.to_owned());
            let mut next_path = current_path.to_vec();
            next_path.push(title);
            queue.push_back(FolderTask {
                id: key.to_owned(),
                path: next_path,
                depth: depth + 1,
            });
        }
        let more = content
            .get("more_chunks")
            .and_then(Value::as_str)
            .unwrap_or("no");
        if !more.eq_ignore_ascii_case("yes") || folders.is_empty() {
            break;
        }
        if chunk == MAX_PAGES {
            return Err(Error::Limit);
        }
    }
    Ok(())
}

pub(crate) fn classify_page_error(url: &Url, body: &str) -> Option<Error> {
    static LIMIT_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static RETRY_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static CAPTCHA_RE: OnceLock<Option<Regex>> = OnceLock::new();
    if let Some((_, errno)) = url
        .query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case("errno"))
        && let Ok(code) = errno.parse::<u32>()
    {
        return Some(match code {
            320 | 323 | 326 | 378 | 380 | 382 | 386 | 388 => Error::Missing,
            394 => Error::AccountRestriction,
            999 => Error::Private,
            _ => Error::Fatal,
        });
    }
    if url
        .as_str()
        .to_ascii_lowercase()
        .contains("download_repair.php")
    {
        return Some(Error::Unavailable(REPAIR_WAIT_SECS));
    }
    if body.contains("class=\"MalwareAdvisory\"") {
        return Some(Error::Malware);
    }
    let limit_re = LIMIT_RE
        .get_or_init(|| Regex::new(r"var\s+limitReachedTTL\s*=\s*(\d+)\s*;").ok())
        .as_ref()?;
    if let Some(secs) = limit_re
        .captures(body)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok())
    {
        return Some(Error::RateLimited(secs.max(1)));
    }
    if body.contains("Temporarily Unavailable") && body.contains("error-title") {
        return Some(Error::Unavailable(SERVER_WAIT_SECS));
    }
    if body.contains("This download is currently unavailable") {
        let retry_re = RETRY_RE
            .get_or_init(|| Regex::new(r"we will retry your download again in (\d+) seconds").ok())
            .as_ref()?;
        let secs = retry_re
            .captures(body)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u64>().ok())
            .unwrap_or(60);
        return Some(Error::Unavailable(secs.saturating_add(2)));
    }
    let captcha_re = CAPTCHA_RE
        .get_or_init(|| Regex::new(r#"(?is)<form\b[^>]*name\s*=\s*["']form_captcha["']"#).ok())
        .as_ref()?;
    if captcha_re.is_match(body) {
        return Some(Error::Captcha);
    }
    None
}

pub(crate) fn extract_direct_url(body: &str) -> Option<Url> {
    static BTN1_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static BTN2_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static DIRECT_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static SCRAMBLED_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static KNO_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let kno = KNO_RE
        .get_or_init(|| Regex::new(r#"kNO\s*=\s*"(https?://[^"]+)""#).ok())
        .as_ref()?;
    if let Some(u) = kno
        .captures(body)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_media_url(m.as_str()))
    {
        return Some(u);
    }
    let btn1 = BTN1_RE
        .get_or_init(|| {
            Regex::new(r#"(?is)href\s*=\s*"(https?://[^"]+)"[^>]*id\s*=\s*"downloadButton""#).ok()
        })
        .as_ref()?;
    if let Some(u) = btn1
        .captures(body)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_media_url(m.as_str()))
    {
        return Some(u);
    }
    let btn2 = BTN2_RE
        .get_or_init(|| {
            Regex::new(r#"(?is)id\s*=\s*"downloadButton"[^>]*href\s*=\s*"(https?://[^"]+)""#).ok()
        })
        .as_ref()?;
    if let Some(u) = btn2
        .captures(body)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_media_url(m.as_str()))
    {
        return Some(u);
    }
    let direct = DIRECT_RE
        .get_or_init(|| {
            Regex::new(
                r#"(?i)https?://download\d+\.mediafire(?:cdn)?\.com/[^/\s"']+/[a-z0-9]+/[^/\s"']+"#,
            )
            .ok()
        })
        .as_ref()?;
    if let Some(u) = direct.find(body).and_then(|m| parse_media_url(m.as_str())) {
        return Some(u);
    }
    let scrambled = SCRAMBLED_RE
        .get_or_init(|| Regex::new(r#"data-scrambled-url\s*=\s*"([^"]+)""#).ok())
        .as_ref()?;
    let encoded = scrambled.captures(body)?.get(1)?.as_str();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.trim())
        .ok()?;
    let decoded = String::from_utf8(bytes).ok()?;
    parse_media_url(&decoded)
}

fn has_password_form(body: &str) -> bool {
    static PW_FORM_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = PW_FORM_RE.get_or_init(|| {
        Regex::new(r#"(?is)<form\b[^>]*>.*?name\s*=\s*["']downloadp["'].*?</form>"#).ok()
    });
    re.as_ref().is_none_or(|r| r.is_match(body))
}

fn parse_media_url(raw: &str) -> Option<Url> {
    let cleaned = decode_html(raw).replace("http://", "https://");
    let url = Url::parse(cleaned.trim()).ok()?;
    (url.scheme() == "https" && url.host_str().is_some_and(media_host)).then_some(url)
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        let net = Net::new()?;
        Self::resolve_with(&net, url, Some(cancel))
    }

    pub(crate) fn resolve_with<A: Api + ?Sized>(
        api: &A,
        url: &Url,
        cancel: Option<&CancelToken>,
    ) -> Result<Self, Error> {
        let (id, fallback_name, initial_direct) = match parse(url) {
            Some(Resource::File { id, name, direct }) => (id, name, direct),
            Some(Resource::Folder { .. } | Resource::Multi(_)) => return Err(Error::Page),
            None => return Err(Error::Invalid),
        };
        let mut session = Session::new(api, cancel);
        let info = fetch_file_info(&mut session, &id)?;
        if info.private {
            return Err(Error::Private);
        }
        if info.password_protected {
            return Err(Error::Password);
        }
        let (direct, cookies) = if let Some(d) = initial_direct {
            (d, session.cookie())
        } else {
            let d = resolve_page_direct(&mut session, &info.stored)?;
            (d, session.cookie())
        };
        Ok(Self {
            page: info.stored,
            name: info.name.or(fallback_name),
            size: info.size,
            md5: info.md5,
            sha256: info.sha256,
            direct: Arc::new(Mutex::new(Some(direct))),
            cookies: Arc::new(Mutex::new(cookies)),
        })
    }

    #[must_use]
    pub fn page(&self) -> &Url {
        &self.page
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
    pub fn md5(&self) -> Option<&str> {
        self.md5.as_deref()
    }

    #[must_use]
    pub fn sha256(&self) -> Option<&str> {
        self.sha256.as_deref()
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, MAX_CHUNKS)
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        let net = Net::with_client(client.clone());
        self.get_with(&net, headers)
    }

    pub(crate) fn get_with<A: Api + ?Sized>(
        &self,
        api: &A,
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        match self.open_once(api, headers) {
            Ok(resp) => Ok(resp),
            Err(err) if is_renewable(&err) => {
                self.renew(api).map_err(io::Error::other)?;
                self.open_once(api, headers)
            }
            Err(err) => Err(err),
        }
    }

    fn renew<A: Api + ?Sized>(&self, api: &A) -> Result<(), Error> {
        let mut session = Session::new(api, None);
        let fresh = resolve_page_direct(&mut session, &self.page)?;
        if let Ok(mut slot) = self.direct.lock() {
            *slot = Some(fresh);
        }
        if let Ok(mut slot) = self.cookies.lock() {
            *slot = session.cookie();
        }
        Ok(())
    }

    fn open_once<A: Api + ?Sized>(&self, api: &A, headers: &HeaderMap) -> io::Result<Response> {
        let mut current = self
            .direct
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| io::Error::other(Error::Invalid))?;
        let cookie = self.cookies.lock().ok().and_then(|g| g.clone());
        for _ in 0..=MAX_DOWNLOAD_HOPS {
            let host = current.host_str().unwrap_or_default();
            if current.scheme() != "https" || !media_host(host) {
                return Err(io::Error::other(Error::Invalid));
            }
            let response = api.get(
                &current,
                headers,
                cookie.clone().filter(|_| host == "www.mediafire.com"),
                Some(self.page.as_str()),
            )?;
            if let Some(secs) = crate::retry::response_delay(&response) {
                return Err(io::Error::other(Error::RateLimited(secs)));
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS {
                return Err(io::Error::other(Error::RateLimited(300)));
            }
            if let Some(next) = redirect(response.status(), response.headers(), &current) {
                current = next.map_err(io::Error::other)?;
                continue;
            }
            let status = response.status();
            if status.is_success() && is_downloadable(response.headers()) {
                return Ok(response);
            }
            let body = read_text(response).map_err(io::Error::other)?;
            if let Some(err) = classify_page_error(&current, &body) {
                return Err(io::Error::other(err));
            }
            if matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND) {
                return Err(io::Error::other(Error::Unavailable(SERVER_WAIT_SECS)));
            }
            return Err(io::Error::other(Error::Invalid));
        }
        Err(io::Error::other(Error::Invalid))
    }
}

fn resolve_page_direct<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    page_url: &Url,
) -> Result<Url, Error> {
    let page = session.get(page_url, &HeaderMap::new())?;
    if page.downloadable {
        return Ok(page.url);
    }
    if let Some(err) = classify_page_error(&page.url, &page.body) {
        return Err(err);
    }
    if let Some(direct) = extract_direct_url(&page.body) {
        return Ok(direct);
    }
    if has_password_form(&page.body) {
        return Err(Error::Password);
    }
    if page.status == 404 {
        return Err(Error::Missing);
    }
    Err(Error::Invalid)
}

fn is_renewable(err: &io::Error) -> bool {
    err.get_ref()
        .and_then(|e| e.downcast_ref::<Error>())
        .is_some_and(|e| matches!(e, Error::Unavailable(_) | Error::Invalid))
}

fn decode_html(raw: &str) -> String {
    entities::try_decode(raw).unwrap_or_else(|_| raw.to_owned())
}

fn safe_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    validate_name(trimmed).ok().map(|()| trimmed.to_owned())
}
