mod net;
#[cfg(test)]
mod tests;

use crate::{probe::Response, publish::validate_name, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::{cancel::CancelToken, entities};
use net::{Api, Net, Session, default_headers, is_downloadable, read_text, redirect};
use regex::Regex;
use reqwest::Url;
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    io,
    sync::{Arc, Mutex, OnceLock},
};

pub const DOMAINS: [&str; 3] = [
    "drive.google.com",
    "docs.google.com",
    "drive.usercontent.google.com",
];
pub const MAX_CHUNKS: usize = 6;
pub const LOOPBACK_VAR: &str = "JD_GOOGLEDRIVE_LOOPBACK_PORT";
pub const DEFAULT_QUOTA_WAIT_SECS: u64 = 3600;
pub const DEFAULT_RATE_LIMIT_WAIT_SECS: u64 = 300;
const MAX_DEPTH: usize = 10;
const MAX_FOLDERS: usize = 256;
const MAX_PAGES: usize = 200;
const MAX_FILES: usize = 10_000;
const MAX_DOWNLOAD_HOPS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Private,
    Quota(u64),
    RateLimited(u64),
    Captcha,
    Infected,
    Restricted,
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
            Self::Invalid => f.write_str("Invalid or oversized Google Drive response"),
            Self::Missing => f.write_str("Google Drive file or folder not found"),
            Self::Private => {
                f.write_str("Google Drive file or folder is private or requires an account")
            }
            Self::Quota(secs) => write!(
                f,
                "Google Drive download quota reached; retry after {secs}s"
            ),
            Self::RateLimited(secs) => {
                write!(f, "Google Drive rate limit reached; retry after {secs}s")
            }
            Self::Captcha => f.write_str("Google Drive requires a browser CAPTCHA"),
            Self::Infected => {
                f.write_str("Google Drive flagged this file as virus-infected; owner only")
            }
            Self::Restricted => f.write_str("Google Drive download disabled by file owner"),
            Self::Empty => f.write_str("Google Drive folder is empty"),
            Self::Request => f.write_str("Google Drive request failed"),
            Self::Limit => {
                f.write_str("Google Drive folder tree exceeds depth, folder, page or file bounds")
            }
            Self::Page => f.write_str("Use grab on Google Drive folder links before queueing"),
            Self::Cancelled => f.write_str("Google Drive operation cancelled"),
            Self::Fatal => f.write_str("Google Drive returned a fatal error"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resource {
    File {
        id: String,
        resource_key: Option<String>,
        is_doc: bool,
    },
    Folder {
        id: String,
        resource_key: Option<String>,
    },
    Open {
        id: String,
        resource_key: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileInfo {
    pub stored: Url,
    pub id: String,
    pub resource_key: Option<String>,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub sha256: Option<String>,
    pub mime: Option<String>,
    pub is_doc: bool,
    pub direct: Option<Url>,
    pub status: FileStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Online,
    Quota(u64),
    Infected,
    Restricted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: String,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub sha256: Option<String>,
    pub mime: Option<String>,
    pub is_doc: bool,
    pub can_download: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlResult {
    pub entries: Vec<Entry>,
    pub failures: Vec<(Url, Error)>,
}

#[derive(Clone)]
pub struct File {
    page: Url,
    id: String,
    resource_key: Option<String>,
    name: Option<String>,
    size: Option<u64>,
    md5: Option<String>,
    sha256: Option<String>,
    is_doc: bool,
    direct: Arc<Mutex<Option<Url>>>,
    cookies: Arc<Mutex<Option<HeaderValue>>>,
}

#[must_use]
pub fn is_account_host(host: &str) -> bool {
    host.trim_end_matches('.')
        .eq_ignore_ascii_case("accounts.google.com")
}

#[must_use]
pub fn media_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    DOMAINS.contains(&lower.as_str())
        || lower == "clients6.google.com"
        || lower == "content.googleapis.com"
        || lower == "www.googleapis.com"
        || lower.ends_with(".googleusercontent.com")
        || lower.ends_with(".drive.google.com")
}

#[must_use]
pub fn is_google_host(host: &str) -> bool {
    media_host(host)
}

fn origin_ok(url: &Url) -> bool {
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
    DOMAINS.contains(&lower.as_str())
}

fn valid_id(raw: &str) -> bool {
    (10..=128).contains(&raw.len())
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_resource_key(raw: &str) -> bool {
    (4..=128).contains(&raw.len())
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn query_param(url: &Url, key: &str) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.into_owned())
}

fn resource_key(url: &Url) -> Option<String> {
    query_param(url, "resourcekey").filter(|v| valid_resource_key(v))
}

#[must_use]
pub fn parse(url: &Url) -> Option<Resource> {
    if !origin_ok(url) {
        return None;
    }
    let segs: Vec<&str> = url
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let rk = resource_key(url);
    parse_segments(&segs, url, rk)
}

fn parse_segments(segs: &[&str], url: &Url, rk: Option<String>) -> Option<Resource> {
    let trimmed = strip_workspace_prefix(segs);
    if let [kind, "d", id, ..] = trimmed {
        if !valid_id(id) {
            return None;
        }
        return match kind.to_ascii_lowercase().as_str() {
            "file" => Some(Resource::File {
                id: (*id).to_owned(),
                resource_key: rk,
                is_doc: false,
            }),
            "document" => Some(Resource::File {
                id: (*id).to_owned(),
                resource_key: rk,
                is_doc: true,
            }),
            "folder" => Some(Resource::Folder {
                id: (*id).to_owned(),
                resource_key: rk,
            }),
            _ => None,
        };
    }
    if let Some(id) = extract_folders_id(trimmed) {
        return Some(Resource::Folder {
            id,
            resource_key: rk,
        });
    }
    if matches!(trimmed, ["folderview" | "embeddedfolderview"]) {
        let id = query_param(url, "id").filter(|v| valid_id(v))?;
        return Some(Resource::Folder {
            id,
            resource_key: rk,
        });
    }
    if matches!(trimmed, ["open"]) {
        let id = query_param(url, "id").filter(|v| valid_id(v))?;
        return Some(Resource::Open {
            id,
            resource_key: rk,
        });
    }
    if matches!(trimmed, ["uc" | "download" | "leaf"] | ["u", _, "uc"]) {
        if let ["u", num, "uc"] = trimmed
            && !num.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let id = query_param(url, "id").filter(|v| valid_id(v))?;
        return Some(Resource::File {
            id,
            resource_key: rk,
            is_doc: false,
        });
    }
    None
}

fn strip_workspace_prefix<'a>(segs: &'a [&'a str]) -> &'a [&'a str] {
    if let ["a", domain, rest @ ..] = segs
        && !domain.is_empty()
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return rest;
    }
    segs
}

fn extract_folders_id(segs: &[&str]) -> Option<String> {
    let pos = segs
        .iter()
        .position(|s| s.eq_ignore_ascii_case("folders"))?;
    let first = segs.get(pos + 1)?;
    if !valid_id(first) {
        return None;
    }
    if let Some(second) = segs.get(pos + 2)
        && valid_id(second)
    {
        return Some((*second).to_owned());
    }
    Some((*first).to_owned())
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    matches!(parse(url), Some(Resource::File { .. }))
}

#[must_use]
pub fn is_folder(url: &Url) -> bool {
    matches!(
        parse(url),
        Some(Resource::Folder { .. } | Resource::Open { .. })
    )
}

#[must_use]
pub fn is_supported(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    match parse(url)? {
        Resource::File {
            id,
            resource_key,
            is_doc,
        } => file_url(&id, resource_key.as_deref(), is_doc).ok(),
        Resource::Folder { id, resource_key } => folder_url(&id, resource_key.as_deref()).ok(),
        Resource::Open { id, resource_key } => open_url(&id, resource_key.as_deref()).ok(),
    }
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    match parse(url)? {
        Resource::File { id, .. } => Some(format!("drive.google.com://{id}")),
        Resource::Folder { id, .. } => Some(format!("drive.google.com://folder/{id}")),
        Resource::Open { id, .. } => Some(format!("drive.google.com://open/{id}")),
    }
}

fn file_url(id: &str, resource_key: Option<&str>, is_doc: bool) -> Result<Url, Error> {
    let base = if is_doc {
        format!("https://docs.google.com/document/d/{id}")
    } else {
        format!("https://drive.google.com/file/d/{id}")
    };
    append_rk(&base, resource_key)
}

fn folder_url(id: &str, resource_key: Option<&str>) -> Result<Url, Error> {
    let base = format!("https://drive.google.com/drive/folders/{id}");
    append_rk(&base, resource_key)
}

fn open_url(id: &str, resource_key: Option<&str>) -> Result<Url, Error> {
    let mut url = Url::parse("https://drive.google.com/open").map_err(|_| Error::Invalid)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("id", id);
        if let Some(rk) = resource_key {
            pairs.append_pair("resourcekey", rk);
        }
    }
    Ok(url)
}

fn append_rk(base: &str, resource_key: Option<&str>) -> Result<Url, Error> {
    let mut url = Url::parse(base).map_err(|_| Error::Invalid)?;
    if let Some(rk) = resource_key {
        url.query_pairs_mut().append_pair("resourcekey", rk);
    }
    Ok(url)
}

fn uc_url(id: &str, resource_key: Option<&str>, authuser: bool) -> Result<Url, Error> {
    let mut url = Url::parse("https://drive.google.com/uc").map_err(|_| Error::Invalid)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("id", id);
        if let Some(rk) = resource_key {
            pairs.append_pair("resourcekey", rk);
        }
        if authuser {
            pairs.append_pair("authuser", "0");
        }
        pairs.append_pair("export", "download");
    }
    Ok(url)
}

fn view_url(id: &str, resource_key: Option<&str>) -> Result<Url, Error> {
    let base = format!("https://drive.google.com/file/d/{id}/view");
    append_rk(&base, resource_key)
}

fn doc_export_url(id: &str) -> Result<Url, Error> {
    let mut url = Url::parse("https://docs.google.com/feeds/download/documents/export/Export")
        .map_err(|_| Error::Invalid)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("id", id);
        pairs.append_pair("exportFormat", "zip");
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
    let (id, rk, is_doc) = match parse(url) {
        Some(Resource::File {
            id,
            resource_key,
            is_doc,
        }) => (id, resource_key, is_doc),
        Some(Resource::Folder { .. } | Resource::Open { .. }) => return Err(Error::Page),
        None => return Err(Error::Invalid),
    };
    let mut session = Session::new(api, cancel);
    let (info, _) = inspect_file(&mut session, &id, rk.as_deref(), is_doc)?;
    Ok(info)
}

fn inspect_file<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    id: &str,
    rk: Option<&str>,
    url_is_doc: bool,
) -> Result<(FileInfo, Option<HeaderValue>), Error> {
    let mut quick_headers = default_headers();
    quick_headers.insert(
        header::HeaderName::from_static("x-drive-first-party"),
        HeaderValue::from_static("DriveViewer"),
    );
    let page = session.post_empty(&uc_url(id, rk, true)?, &quick_headers)?;
    if page.status == 403 {
        return Err(Error::Private);
    }
    if page.status == 429 {
        return Err(rate_limit_error(&page.body));
    }
    if page.status == 404 {
        let info = inspect_overview(session, id, rk, url_is_doc, true)?;
        return Ok((info, session.cookie()));
    }
    if let Some(mut info) = parse_quick_json(&page.body, id, rk, url_is_doc)? {
        if (info.name.is_none() || (info.is_doc && info.direct.is_none()))
            && let Ok(ov) = inspect_overview(session, id, rk, info.is_doc, false)
        {
            if info.name.is_none() {
                info.name = ov.name;
            }
            if info.size.is_none() {
                info.size = ov.size;
            }
            if ov.is_doc {
                info.is_doc = true;
                info.direct = Some(doc_export_url(&info.id)?);
            }
        }
        return Ok((info, session.cookie()));
    }
    let info = inspect_overview(session, id, rk, url_is_doc, false)?;
    Ok((info, session.cookie()))
}

fn parse_quick_json(
    body: &str,
    id: &str,
    rk: Option<&str>,
    url_is_doc: bool,
) -> Result<Option<FileInfo>, Error> {
    let trimmed = body.trim();
    let Some(start) = trimmed.find('{') else {
        return Ok(None);
    };
    let Ok(json) = serde_json::from_str::<Value>(&trimmed[start..]) else {
        return Ok(None);
    };
    let name = json
        .get("fileName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let raw_size = json.get("sizeBytes").and_then(parse_u64);
    let is_doc = url_is_doc || raw_size == Some(0);
    let size = raw_size.filter(|s| *s > 0);
    let direct = json
        .get("downloadUrl")
        .and_then(Value::as_str)
        .and_then(|u| Url::parse(u).ok())
        .filter(|u| u.scheme() == "https" && u.host_str().is_some_and(is_google_host));
    let scan = json.get("scanResult").and_then(Value::as_str);
    let status = if scan.is_some_and(|s| s.eq_ignore_ascii_case("ERROR")) {
        let disp = json
            .get("disposition")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if disp.eq_ignore_ascii_case("FILE_INFECTED_NOT_OWNER") {
            FileStatus::Infected
        } else if disp.eq_ignore_ascii_case("DOWNLOAD_RESTRICTED") {
            FileStatus::Restricted
        } else if disp.eq_ignore_ascii_case("QUOTA_EXCEEDED") {
            FileStatus::Quota(DEFAULT_QUOTA_WAIT_SECS)
        } else {
            return Err(Error::Fatal);
        }
    } else {
        FileStatus::Online
    };
    let final_name = name.map(|n| apply_doc_ext(n, is_doc));
    let final_direct = if is_doc {
        Some(doc_export_url(id)?)
    } else {
        direct
    };
    Ok(Some(FileInfo {
        stored: file_url(id, rk, is_doc)?,
        id: id.to_owned(),
        resource_key: rk.map(str::to_owned),
        name: final_name,
        size,
        md5: None,
        sha256: None,
        mime: None,
        is_doc,
        direct: final_direct,
        status,
    }))
}

fn inspect_overview<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    id: &str,
    rk: Option<&str>,
    url_is_doc: bool,
    special_offline: bool,
) -> Result<FileInfo, Error> {
    let page = session.get(&view_url(id, rk)?, &default_headers())?;
    if page.status == 404
        || page
            .body
            .contains("Sorry, we are unable to retrieve this document")
    {
        return Err(Error::Missing);
    }
    if special_offline && page.status == 403 && !page.body.contains(id) {
        return Err(Error::Missing);
    }
    if let Some(err) = classify_html_error(page.status, &page.url, &page.body) {
        return Err(err);
    }
    let real_id = match parse(&page.url) {
        Some(Resource::File { id: new_id, .. }) => new_id,
        _ => id.to_owned(),
    };
    let looks_doc = page.body.contains("\"docs-dm\":\"application/vnd.")
        || page.body.contains("\"docs-dm\": \"application/vnd.");
    let official_dl =
        page.body.contains("export=download") || page.body.contains("export\\u003ddownload");
    let is_doc = (url_is_doc || looks_doc) && !official_dl;
    let raw_name = extract_overview_title(&page.body, &real_id);
    let name = raw_name.map(|n| apply_doc_ext(n, is_doc));
    let size = extract_overview_size(&page.body, &real_id);
    let direct = if is_doc {
        Some(doc_export_url(&real_id)?)
    } else {
        None
    };
    Ok(FileInfo {
        stored: file_url(&real_id, rk, is_doc)?,
        id: real_id,
        resource_key: rk.map(str::to_owned),
        name,
        size,
        md5: None,
        sha256: None,
        mime: None,
        is_doc,
        direct,
        status: FileStatus::Online,
    })
}

fn apply_doc_ext(name: String, is_doc: bool) -> String {
    if is_doc && !name.to_ascii_lowercase().ends_with(".zip") {
        format!("{name}.zip")
    } else {
        name
    }
}

fn extract_overview_title(html: &str, fid: &str) -> Option<String> {
    static TITLE_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static OG_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let escaped = regex::escape(fid);
    if let Ok(re) = Regex::new(&format!(
        r"'id'\s*:\s*'{escaped}'\s*,\s*'title'\s*:\s*'([^']*)'"
    )) && let Some(m) = re.captures(html).and_then(|c| c.get(1))
    {
        let decoded = unescape_js(m.as_str());
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    let title_re = TITLE_RE
        .get_or_init(|| {
            Regex::new(r"(?is)<title>\s*([^<]+?)\s*(?:-|–)\s*Google\s+Drive\s*</title>").ok()
        })
        .as_ref()?;
    if let Some(m) = title_re.captures(html).and_then(|c| c.get(1)) {
        let decoded = decode_html(m.as_str()).trim().to_owned();
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    let og_re = OG_RE
        .get_or_init(|| {
            Regex::new(r#"(?is)<meta[^>]+property=["']og:title["'][^>]+content=["']([^"']+)["']"#)
                .ok()
        })
        .as_ref()?;
    og_re
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| decode_html(m.as_str()).trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn extract_overview_size(html: &str, fid: &str) -> Option<u64> {
    static SIZE_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let escaped = regex::escape(fid);
    if let Ok(re) = Regex::new(&format!(r#"{escaped}/view"[^\]]*,\s*"(\d+)"\s*\]"#))
        && let Some(m) = re.captures(html).and_then(|c| c.get(1))
        && let Ok(val) = m.as_str().parse::<u64>()
        && val > 0
    {
        return Some(val);
    }
    let size_re = SIZE_RE
        .get_or_init(|| Regex::new(r#""sizeInBytes"\s*:\s*(\d+)"#).ok())
        .as_ref()?;
    size_re
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok())
        .filter(|v| *v > 0)
}

fn unescape_js(raw: &str) -> String {
    let wrapped = format!("\"{}\"", raw.replace('"', "\\\""));
    serde_json::from_str::<String>(&wrapped)
        .unwrap_or_else(|_| decode_html(raw))
        .trim()
        .to_owned()
}

pub(crate) fn classify_html_error(status: u16, url: &Url, body: &str) -> Option<Error> {
    if url.host_str().is_some_and(is_account_host) {
        return Some(Error::Private);
    }
    if status == 429 {
        return Some(rate_limit_error(body));
    }
    if status == 401 {
        return Some(Error::Private);
    }
    if status == 404 {
        return Some(Error::Missing);
    }
    if body.contains("Sorry, this file is infected with a virus") {
        return Some(Error::Infected);
    }
    if is_quota_html(body) {
        return Some(Error::Quota(DEFAULT_QUOTA_WAIT_SECS));
    }
    if status == 403 {
        return Some(Error::Private);
    }
    None
}

fn rate_limit_error(body: &str) -> Error {
    if crate::providers::detection::detect_html_challenge(429, None, None, body).is_some() {
        Error::Captcha
    } else {
        Error::RateLimited(DEFAULT_RATE_LIMIT_WAIT_SECS)
    }
}

fn is_quota_html(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.contains("too many users have viewed or downloaded this file recently")
        || lower.contains("<title>google drive – quota")
        || lower.contains("<title>google drive - quota")
        || lower.contains("<title>google drive – cuota")
        || lower.contains("<title>google drive – kuota")
        || lower.contains("<title>google drive – la quota")
        || lower.contains("<title>google drive – quote")
        || (lower.contains("uc-error-caption") && lower.contains("quota"))
}

pub(crate) fn parse_confirm_url(html: &str, base: &Url) -> Option<Url> {
    static LINK_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let link_re = LINK_RE
        .get_or_init(|| Regex::new(r#""([^"]*/uc[^"]*export=download[^"]*confirm=[^"]+)""#).ok())
        .as_ref()?;
    if let Some(m) = link_re.captures(html).and_then(|c| c.get(1)) {
        let decoded = decode_html(m.as_str());
        if let Ok(url) = base.join(&decoded)
            && url.scheme() == "https"
            && url.host_str().is_some_and(is_google_host)
        {
            return Some(url);
        }
    }
    parse_confirm_form(html, base)
}

fn parse_confirm_form(html: &str, base: &Url) -> Option<Url> {
    static FORM_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static ACTION_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static INPUT_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let form_re = FORM_RE
        .get_or_init(|| {
            Regex::new(
                r#"(?is)<form\b[^>]*id=["'](?:download-form|downloadForm)["'][^>]*>(.*?)</form>"#,
            )
            .ok()
        })
        .as_ref()?;
    let action_re = ACTION_RE
        .get_or_init(|| Regex::new(r#"(?is)action=["']([^"']+)["']"#).ok())
        .as_ref()?;
    let input_re = INPUT_RE
        .get_or_init(|| Regex::new(r"(?is)<input\b[^>]*>").ok())
        .as_ref()?;
    let caps = form_re.captures(html)?;
    let full = caps.get(0)?.as_str();
    let inner = caps.get(1)?.as_str();
    let action = decode_html(action_re.captures(full)?.get(1)?.as_str());
    let mut url = base.join(&action).ok()?;
    if url.scheme() != "https" || !url.host_str().is_some_and(is_google_host) {
        return None;
    }
    let mut params = Vec::new();
    for m in input_re.find_iter(inner) {
        let tag = m.as_str();
        if let (Some(k), Some(v)) = (html_attr(tag, "name"), html_attr(tag, "value")) {
            params.push((k, v));
        }
    }
    if !params.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(&k, &v);
        }
    }
    Some(url)
}

fn html_attr(tag: &str, name: &str) -> Option<String> {
    let pattern = format!(r#"(?is)\b{name}\s*=\s*["']([^"']*)["']"#);
    let re = Regex::new(&pattern).ok()?;
    re.captures(tag)
        .and_then(|c| c.get(1))
        .map(|m| decode_html(m.as_str()))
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
    let target = match parse(url) {
        Some(Resource::Open { id, resource_key }) => {
            resolve_open(&mut session, &id, resource_key.as_deref())?
        }
        Some(other) => other,
        None => return Err(Error::Invalid),
    };
    match target {
        Resource::File {
            id,
            resource_key,
            is_doc,
        } => {
            let (info, _) = inspect_file(&mut session, &id, resource_key.as_deref(), is_doc)?;
            let name = info
                .name
                .and_then(|n| safe_name(&n))
                .unwrap_or_else(|| info.id.clone());
            Ok(CrawlResult {
                entries: vec![Entry {
                    stored: info.stored,
                    name,
                    folder: Vec::new(),
                    size: info.size,
                    md5: info.md5,
                    sha256: info.sha256,
                    mime: info.mime,
                    is_doc: info.is_doc,
                    can_download: info.status == FileStatus::Online,
                }],
                failures: Vec::new(),
            })
        }
        Resource::Folder { id, resource_key } => {
            crawl_folder_tree(&mut session, &id, resource_key.as_deref())
        }
        Resource::Open { .. } => Err(Error::Invalid),
    }
}

fn resolve_open<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    id: &str,
    rk: Option<&str>,
) -> Result<Resource, Error> {
    let mut current = open_url(id, rk)?;
    for _ in 0..4 {
        let (status, next) = session.probe_redirect(&current)?;
        if status == 404 {
            return Err(Error::Missing);
        }
        let Some(target) = next else {
            return Err(Error::Missing);
        };
        if target.host_str().is_some_and(is_account_host) {
            return Err(Error::Private);
        }
        if let Some(res) = parse(&target) {
            match res {
                Resource::File { .. } | Resource::Folder { .. } => return Ok(res),
                Resource::Open { .. } => current = target,
            }
        } else {
            current = target;
        }
    }
    Err(Error::Invalid)
}

struct FolderTask {
    id: String,
    rk: Option<String>,
    path: Vec<String>,
    depth: usize,
}

fn crawl_folder_tree<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    root_id: &str,
    root_rk: Option<&str>,
) -> Result<CrawlResult, Error> {
    let mut queue = VecDeque::new();
    queue.push_back(FolderTask {
        id: root_id.to_owned(),
        rk: root_rk.map(str::to_owned),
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
        let url = folder_url(&task.id, task.rk.as_deref())?;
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
    let page_url = folder_url(&task.id, task.rk.as_deref())?;
    let page = session.get(&page_url, &default_headers())?;
    if page.status == 404 {
        return Err(Error::Missing);
    }
    if page.status == 403 || page.status == 401 || page.url.host_str().is_some_and(is_account_host)
    {
        return Err(Error::Private);
    }
    if page.status == 429 {
        return Err(rate_limit_error(&page.body));
    }
    let folder_id = match parse(&page.url) {
        Some(Resource::Folder { id, .. }) => id,
        _ => task.id.clone(),
    };
    let folder_title = extract_folder_title(&page.body)
        .and_then(|t| safe_name(&t))
        .unwrap_or_else(|| folder_id.clone());
    let mut current_path = task.path.clone();
    if current_path.is_empty() {
        current_path.push(folder_title);
    }
    let key = extract_webapi_key(&page.body).ok_or(Error::Invalid)?;
    let team_drive = extract_team_drive_id(&page.body);
    let folder = FolderTask {
        id: folder_id,
        rk: task.rk.clone(),
        path: current_path,
        depth: task.depth,
    };
    paginate_folder(
        session,
        &folder,
        &key,
        team_drive.as_deref(),
        seen_files,
        entries,
        queue,
    )
}

fn paginate_folder<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    folder: &FolderTask,
    key: &str,
    team_drive: Option<&str>,
    seen_files: &mut HashSet<String>,
    entries: &mut Vec<Entry>,
    queue: &mut VecDeque<FolderTask>,
) -> Result<(), Error> {
    let (folder_id, folder_rk) = (&folder.id, folder.rk.as_deref());
    let mut page_token: Option<String> = None;
    let mut seen_tokens = HashSet::new();
    let mut total_found = 0usize;
    let mut headers = default_headers();
    headers.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://drive.google.com"),
    );
    if let Some(rk) = folder_rk
        && let Ok(val) = HeaderValue::from_str(&format!("{folder_id}/{rk}"))
    {
        headers.insert(
            header::HeaderName::from_static("x-goog-drive-resource-keys"),
            val,
        );
    }
    for page_index in 0..MAX_PAGES {
        session.check()?;
        let api_url =
            build_webapi_url(folder_id, folder_rk, key, team_drive, page_token.as_deref())?;
        let page =
            session.get_with_referer(&api_url, &headers, Some("https://drive.google.com/"))?;
        if page.status == 429 {
            return Err(rate_limit_error(&page.body));
        }
        if page.status == 403 || page.status == 401 {
            return Err(Error::Private);
        }
        if page.status == 404 {
            return Err(Error::Missing);
        }
        let json: Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
        let items = json
            .get("items")
            .or_else(|| json.get("files"))
            .and_then(Value::as_array)
            .ok_or(Error::Invalid)?;
        if items.is_empty() {
            if total_found == 0 {
                return Err(Error::Empty);
            }
            break;
        }
        let added = consume_folder_items(
            items,
            &folder.path,
            folder.depth,
            seen_files,
            entries,
            queue,
        )?;
        total_found += added;
        let next = json
            .get("nextPageToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        match next {
            Some(tok)
                if added > 0 && page_index + 1 < MAX_PAGES && seen_tokens.insert(tok.clone()) =>
            {
                page_token = Some(tok);
            }
            Some(_) => return Err(Error::Limit),
            _ => break,
        }
    }
    Ok(())
}

fn consume_folder_items(
    items: &[Value],
    current_path: &[String],
    depth: usize,
    seen_files: &mut HashSet<String>,
    entries: &mut Vec<Entry>,
    queue: &mut VecDeque<FolderTask>,
) -> Result<usize, Error> {
    let mut added = 0usize;
    for item in items {
        let Some(kind) = item.get("kind").and_then(Value::as_str) else {
            continue;
        };
        let Some(title) = item
            .get("title")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let mut mime = item
            .get("mimeType")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let rk = item
            .get("resourceKey")
            .and_then(Value::as_str)
            .filter(|s| valid_resource_key(s))
            .map(str::to_owned);
        let id = if let Some(sc) = item.get("shortcutDetails") {
            if let Some(tm) = sc.get("targetMimeType").and_then(Value::as_str) {
                mime = Some(tm.to_owned());
            }
            sc.get("targetId")
                .and_then(Value::as_str)
                .map(str::to_owned)
        } else {
            item.get("id").and_then(Value::as_str).map(str::to_owned)
        };
        let Some(id) = id.filter(|s| valid_id(s)) else {
            continue;
        };
        let is_folder_mime = mime
            .as_deref()
            .is_some_and(|m| m.eq_ignore_ascii_case("application/vnd.google-apps.folder"));
        if kind.eq_ignore_ascii_case("drive#file") && !is_folder_mime {
            if !seen_files.insert(id.clone()) {
                continue;
            }
            if entries.len() >= MAX_FILES {
                return Err(Error::Limit);
            }
            let is_doc = mime.as_deref().is_some_and(|m| {
                m.to_ascii_lowercase()
                    .starts_with("application/vnd.google-apps.")
            });
            let size = item
                .get("fileSize")
                .or_else(|| item.get("size"))
                .and_then(parse_u64);
            let md5 = item
                .get("md5Checksum")
                .and_then(Value::as_str)
                .filter(|h| is_hex(h, 32))
                .map(str::to_ascii_lowercase);
            let sha256 = item
                .get("sha256Checksum")
                .and_then(Value::as_str)
                .filter(|h| is_hex(h, 64))
                .map(str::to_ascii_lowercase);
            let can_download = item
                .get("capabilities")
                .and_then(|c| c.get("canDownload"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let clean_name =
                safe_name(&apply_doc_ext(title.to_owned(), is_doc)).unwrap_or_else(|| id.clone());
            entries.push(Entry {
                stored: file_url(&id, rk.as_deref(), is_doc)?,
                name: clean_name,
                folder: current_path.to_vec(),
                size: if is_doc { None } else { size },
                md5,
                sha256,
                mime,
                is_doc,
                can_download,
            });
        } else {
            if depth + 1 > MAX_DEPTH || queue.len() >= MAX_FOLDERS {
                return Err(Error::Limit);
            }
            let mut next_path = current_path.to_vec();
            next_path.push(safe_name(title).unwrap_or_else(|| id.clone()));
            queue.push_back(FolderTask {
                id,
                rk,
                path: next_path,
                depth: depth + 1,
            });
        }
        added += 1;
    }
    Ok(added)
}

fn build_webapi_url(
    folder_id: &str,
    folder_rk: Option<&str>,
    key: &str,
    team_drive: Option<&str>,
    page_token: Option<&str>,
) -> Result<Url, Error> {
    let mut url =
        Url::parse("https://clients6.google.com/drive/v2beta/files").map_err(|_| Error::Invalid)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("openDrive", "false");
        pairs.append_pair("reason", "102");
        pairs.append_pair("syncType", "0");
        pairs.append_pair("errorRecovery", "false");
        pairs.append_pair(
            "q",
            &format!("trashed = false and '{folder_id}' in parents"),
        );
        pairs.append_pair(
            "fields",
            "kind,nextPageToken,incompleteSearch,items(kind,mimeType,id,title,fileSize,md5Checksum,sha256Checksum,capabilities(canDownload),resourceKey,shortcutDetails(targetId,targetMimeType))",
        );
        pairs.append_pair("appDataFilter", "NO_APP_DATA");
        pairs.append_pair("spaces", "drive");
        pairs.append_pair("maxResults", "50");
        pairs.append_pair("orderBy", "folder,title_natural asc");
        pairs.append_pair("retryCount", "0");
        pairs.append_pair("key", key);
        if let Some(rk) = folder_rk {
            pairs.append_pair("resourcekey", rk);
        }
        pairs.append_pair("supportsTeamDrives", "true");
        if let Some(td) = team_drive {
            pairs.append_pair("includeTeamDriveItems", "true");
            pairs.append_pair("teamDriveId", td);
            pairs.append_pair("corpora", "teamDrive");
        }
        if let Some(tok) = page_token {
            pairs.append_pair("pageToken", tok);
        }
    }
    Ok(url)
}

fn extract_folder_title(html: &str) -> Option<String> {
    static HTML_TITLE: OnceLock<Option<Regex>> = OnceLock::new();
    static JSON_TITLE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = JSON_TITLE
        .get_or_init(|| Regex::new(r#""title"\s*:\s*"([^"]+)"\s*,\s*"urlPrefix""#).ok())
        .as_ref()?;
    if let Some(m) = re.captures(html).and_then(|c| c.get(1)) {
        let title = strip_drive_suffix(&decode_html(m.as_str()));
        if !title.is_empty() {
            return Some(title);
        }
    }
    let hre = HTML_TITLE
        .get_or_init(|| Regex::new(r"(?is)<title>([^<]+)</title>").ok())
        .as_ref()?;
    hre.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| strip_drive_suffix(&decode_html(m.as_str())))
        .filter(|s| !s.is_empty())
}

fn strip_drive_suffix(raw: &str) -> String {
    let trimmed = raw.trim();
    for suffix in [" - Google Drive", " – Google Drive", " – Google\u{a0}Drive"] {
        if let Some(stripped) = trimmed.strip_suffix(suffix) {
            return stripped.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

pub(crate) fn extract_webapi_key(html: &str) -> Option<String> {
    static BETA_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static INT_RE: OnceLock<Option<Regex>> = OnceLock::new();
    static PAIR_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let pair_re = PAIR_RE.get_or_init(|| {
        Regex::new(r#""([A-Za-z0-9\-_]{6})([A-Za-z0-9\-_]{10,})"\s*,\s*"([A-Za-z0-9\-_]{6})[A-Za-z0-9\-_]{10,}"\s*,\s*null"#)
            .ok()}).as_ref()?;
    for caps in pair_re.captures_iter(html) {
        if let (Some(p1), Some(rest), Some(p2)) = (caps.get(1), caps.get(2), caps.get(3))
            && p1.as_str() == p2.as_str()
        {
            return Some(format!("{}{}", p1.as_str(), rest.as_str()));
        }
    }
    let beta_re = BETA_RE
        .get_or_init(|| {
            Regex::new(r#""([A-Za-z0-9\-_]{16,})"\s*,\s*null\s*,\s*"/drive/v2beta""#).ok()
        })
        .as_ref()?;
    if let Some(m) = beta_re.captures(html).and_then(|c| c.get(1)) {
        return Some(m.as_str().to_owned());
    }
    let int_re = INT_RE
        .get_or_init(|| Regex::new(r#""/drive/v2internal"\s*,\s*"([A-Za-z0-9\-_]{16,})""#).ok())
        .as_ref()?;
    int_re
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
}

fn extract_team_drive_id(html: &str) -> Option<String> {
    static TD_RE: OnceLock<Option<Regex>> = OnceLock::new();
    let re = TD_RE
        .get_or_init(|| Regex::new(r#",null,\d{10,},\d+,"([A-Za-z0-9_\-]{10,30})",null,null"#).ok())
        .as_ref()?;
    re.captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
}

fn parse_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
}

fn is_hex(raw: &str, len: usize) -> bool {
    raw.len() == len && raw.bytes().all(|b| b.is_ascii_hexdigit())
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
        let (id, rk, is_doc) = match parse(url) {
            Some(Resource::File {
                id,
                resource_key,
                is_doc,
            }) => (id, resource_key, is_doc),
            Some(Resource::Folder { .. } | Resource::Open { .. }) => return Err(Error::Page),
            None => return Err(Error::Invalid),
        };
        let mut session = Session::new(api, cancel);
        let (info, cookies) = inspect_file(&mut session, &id, rk.as_deref(), is_doc)?;
        match info.status {
            FileStatus::Online => {}
            FileStatus::Quota(secs) => return Err(Error::Quota(secs)),
            FileStatus::Infected => return Err(Error::Infected),
            FileStatus::Restricted => return Err(Error::Restricted),
        }
        Ok(Self {
            page: info.stored,
            id: info.id,
            resource_key: info.resource_key,
            name: info.name,
            size: info.size,
            md5: info.md5,
            sha256: info.sha256,
            is_doc: info.is_doc,
            direct: Arc::new(Mutex::new(info.direct)),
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
    pub const fn is_resumable(&self) -> bool {
        !self.is_doc
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        if self.is_doc {
            1
        } else {
            requested.clamp(1, MAX_CHUNKS)
        }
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
        let had_cached = self.direct.lock().ok().and_then(|g| g.clone()).is_some();
        match self.open_once(api, headers) {
            Ok(resp) => Ok(resp),
            Err(err) if had_cached && is_renewable(&err) => {
                self.renew(api).map_err(io::Error::other)?;
                self.open_once(api, headers)
            }
            Err(err) => Err(err),
        }
    }

    fn renew<A: Api + ?Sized>(&self, api: &A) -> Result<(), Error> {
        let mut session = Session::new(api, None);
        let (info, cookies) = inspect_file(
            &mut session,
            &self.id,
            self.resource_key.as_deref(),
            self.is_doc,
        )?;
        match info.status {
            FileStatus::Online => {}
            FileStatus::Quota(secs) => return Err(Error::Quota(secs)),
            FileStatus::Infected => return Err(Error::Infected),
            FileStatus::Restricted => return Err(Error::Restricted),
        }
        if let Ok(mut slot) = self.direct.lock() {
            *slot = info.direct;
        }
        if let Ok(mut slot) = self.cookies.lock() {
            *slot = cookies;
        }
        Ok(())
    }

    fn open_once<A: Api + ?Sized>(&self, api: &A, headers: &HeaderMap) -> io::Result<Response> {
        let mut current = self
            .direct
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .map_or_else(
                || {
                    if self.is_doc {
                        doc_export_url(&self.id)
                    } else {
                        uc_url(&self.id, self.resource_key.as_deref(), false)
                    }
                },
                Ok,
            )
            .map_err(io::Error::other)?;
        let cookie = self.cookies.lock().ok().and_then(|g| g.clone());
        let mut confirmed = false;
        for _ in 0..=MAX_DOWNLOAD_HOPS {
            let host = current.host_str().unwrap_or_default();
            if is_account_host(host) {
                return Err(io::Error::other(Error::Private));
            }
            if current.scheme() != "https" || !is_google_host(host) {
                return Err(io::Error::other(Error::Invalid));
            }
            let response = api.get(
                &current,
                headers,
                cookie.clone().filter(|_| host == "drive.google.com"),
                None,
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
                if let Ok(mut slot) = self.direct.lock() {
                    *slot = Some(current);
                }
                return Ok(response);
            }
            let body = read_text(response).map_err(io::Error::other)?;
            if !confirmed
                && status == StatusCode::OK
                && let Some(confirm_url) = parse_confirm_url(&body, &current)
            {
                confirmed = true;
                current = confirm_url;
                continue;
            }
            if let Some(err) = classify_html_error(status.as_u16(), &current, &body) {
                return Err(io::Error::other(err));
            }
            return Err(io::Error::other(Error::Invalid));
        }
        Err(io::Error::other(Error::Invalid))
    }
}

fn is_renewable(err: &io::Error) -> bool {
    err.get_ref()
        .and_then(|e| e.downcast_ref::<Error>())
        .is_some_and(|e| matches!(e, Error::Private | Error::Missing | Error::Invalid))
}

fn decode_html(raw: &str) -> String {
    entities::try_decode(raw).unwrap_or_else(|_| raw.to_owned())
}

fn safe_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    validate_name(trimmed).ok().map(|()| trimmed.to_owned())
}
