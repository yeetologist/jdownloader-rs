use crate::{probe::Response, publish::validate_name, transport::Client};
use http::{HeaderMap, StatusCode, header};
use reqwest::Url;
use serde_json::Value;
use std::{
    collections::{HashSet, VecDeque},
    io::{self, Read},
    sync::Mutex,
};

pub(crate) const UA: &str = "JDownloader";
pub const DOMAINS: [&str; 7] = [
    "pixeldrain.com",
    "pixeldrain.net",
    "pixeldra.in",
    "pixeldrain.nl",
    "pixeldrain.biz",
    "pixeldrain.tech",
    "pixeldrain.dev",
];
pub const ALT_DOMAIN: &str = "pixeldrain.eu.cc";
pub const HOSTS: [&str; 8] = [
    DOMAINS[0], DOMAINS[1], DOMAINS[2], DOMAINS[3], DOMAINS[4], DOMAINS[5], DOMAINS[6], ALT_DOMAIN,
];
const LIMIT: u64 = 8 << 20;
const MAX_DEPTH: usize = 8;
const MAX_FOLDERS: usize = 64;
const MAX_FILES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Empty,
    Request,
    RateLimited,
    CaptchaRequired,
    Limit,
    Page,
    InvalidIndex,
    Blocked,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Invalid or oversized Pixeldrain response",
            Self::Missing => "Pixeldrain file or list unavailable or removed",
            Self::Empty => "Pixeldrain list or folder is empty",
            Self::Request => "Pixeldrain request failed",
            Self::RateLimited => "Pixeldrain rate or transfer limit reached; retry later",
            Self::CaptchaRequired => "Pixeldrain requires CAPTCHA verification in a browser",
            Self::Limit => "Pixeldrain folder tree exceeds depth, folder or file bounds",
            Self::Page => "Use grab on Pixeldrain /l/, /d/ or album links before queueing",
            Self::InvalidIndex => "Requested Pixeldrain album item index is out of range",
            Self::Blocked => "Pixeldrain API is unreachable or blocked on supported domains",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    All,
    Selected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    File(String),
    List { id: String, item: Option<usize> },
    AltAlbum { id: String, item: Option<usize> },
    Dir(String),
    FilesystemFile(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub name: String,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub sha256: Option<String>,
    pub description: Option<String>,
    pub captcha_required: bool,
    pub speed_limited: bool,
    pub abused: bool,
}

pub(crate) trait Api {
    fn get_json(&self, url: &str) -> io::Result<Response>;
    fn download(&self, url: &Url, headers: &HeaderMap) -> io::Result<Response>;
}

impl Api for Client {
    fn get_json(&self, url: &str) -> io::Result<Response> {
        self.get_as(url, &HeaderMap::new(), None, None, Some(UA))
    }

    fn download(&self, url: &Url, headers: &HeaderMap) -> io::Result<Response> {
        self.get_as(url.as_str(), headers, None, None, Some(UA))
    }
}

static API_BASE: Mutex<Option<String>> = Mutex::new(None);

fn api_base_url(api: &impl Api) -> Result<String, Error> {
    if let Ok(slot) = API_BASE.lock()
        && let Some(base) = slot.as_ref()
    {
        return Ok(base.clone());
    }
    for host in DOMAINS {
        let base = format!("https://{host}/api");
        let ping = format!("{base}/misc/ping");
        if let Ok(resp) = api.get_json(&ping)
            && let Ok(text) = read_text(resp)
            && text.trim().eq_ignore_ascii_case("pong")
        {
            if let Ok(mut slot) = API_BASE.lock() {
                *slot = Some(base.clone());
            }
            return Ok(base);
        }
    }
    Err(Error::Blocked)
}

fn official_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    let stripped = lower.strip_prefix("www.").unwrap_or(&lower);
    DOMAINS.contains(&stripped)
}

fn alt_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    let stripped = lower.strip_prefix("www.").unwrap_or(&lower);
    stripped == ALT_DOMAIN
}

fn valid_id(s: &str, min_len: usize) -> bool {
    (min_len..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn safe_name(name: &str) -> bool {
    !name.starts_with(['.', '-'])
        && !name.contains(['%', '\u{2028}', '\u{2029}'])
        && validate_name(name).is_ok()
}

fn safe_fs_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 2048 || path.contains('\\') || path.contains("..") {
        return false;
    }
    path.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn parse_item_fragment(frag: &str) -> Option<usize> {
    let rest = frag.strip_prefix("item=")?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse::<usize>().ok()
}

fn parse_alt_fragment(frag: &str) -> Option<(String, Option<usize>)> {
    let mut album: Option<String> = None;
    let mut item: Option<usize> = None;
    for part in frag.split('&') {
        let (k, v) = part.split_once('=')?;
        match k {
            "album" if album.is_none() && valid_id(v, 2) => album = Some(v.to_owned()),
            "item" if item.is_none() && !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
                item = Some(v.parse::<usize>().ok()?);
            }
            _ => return None,
        }
    }
    Some((album?, item))
}

#[must_use]
pub fn parse_target(url: &Url) -> Option<Target> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if alt_host(host) {
        if let Some(rest) = url.path().strip_prefix("/api/file/") {
            let id = rest.strip_suffix('/').unwrap_or(rest);
            if url.query().is_none() && url.fragment().is_none() && valid_id(id, 2) {
                return Some(Target::File(id.to_owned()));
            }
            return None;
        }
        if !matches!(url.path(), "" | "/") || url.query().is_some() {
            return None;
        }
        let (id, item) = parse_alt_fragment(url.fragment()?)?;
        return Some(Target::AltAlbum { id, item });
    }
    if !official_host(host) {
        return None;
    }
    let path = url.path();
    if let Some(rest) = path.strip_prefix("/u/") {
        let id = rest.strip_suffix('/').unwrap_or(rest);
        if url.query().is_none() && url.fragment().is_none() && valid_id(id, 2) {
            return Some(Target::File(id.to_owned()));
        }
        return None;
    }
    if let Some(rest) = path.strip_prefix("/api/file/") {
        let id = rest.strip_suffix('/').unwrap_or(rest);
        if url.query().is_none() && url.fragment().is_none() && valid_id(id, 2) {
            return Some(Target::File(id.to_owned()));
        }
        return None;
    }
    if let Some(rest) = path.strip_prefix("/l/") {
        let id = rest.strip_suffix('/').unwrap_or(rest);
        if !valid_id(id, 2) {
            return None;
        }
        if let Some(q) = url.query()
            && q != "embed"
        {
            return None;
        }
        let item = match url.fragment() {
            None => None,
            Some(f) => Some(parse_item_fragment(f)?),
        };
        return Some(Target::List {
            id: id.to_owned(),
            item,
        });
    }
    if let Some(rest) = path.strip_prefix("/d/") {
        let trimmed = rest.strip_suffix('/').unwrap_or(rest);
        let folder_id = trimmed.split('/').next().unwrap_or_default();
        if url.fragment().is_none()
            && folder_id.len() == 8
            && valid_id(folder_id, 8)
            && safe_fs_path(trimmed)
        {
            return Some(Target::Dir(trimmed.to_owned()));
        }
        return None;
    }
    if let Some(rest) = path.strip_prefix("/api/filesystem/") {
        let mut parts = rest.splitn(2, '/');
        let folder_id = parts.next().unwrap_or_default();
        let file_part = parts.next().unwrap_or_default();
        if url.fragment().is_none()
            && valid_id(folder_id, 2)
            && !file_part.is_empty()
            && safe_fs_path(rest)
        {
            return Some(Target::FilesystemFile(rest.to_owned()));
        }
    }
    None
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    matches!(parse_target(url), Some(Target::File(_)))
}

#[must_use]
pub fn is_list(url: &Url) -> bool {
    matches!(parse_target(url), Some(Target::List { .. }))
}

#[must_use]
pub fn is_alt_album(url: &Url) -> bool {
    matches!(parse_target(url), Some(Target::AltAlbum { .. }))
}

#[must_use]
pub fn is_dir(url: &Url) -> bool {
    matches!(parse_target(url), Some(Target::Dir(_)))
}

#[must_use]
pub fn is_filesystem_file(url: &Url) -> bool {
    matches!(parse_target(url), Some(Target::FilesystemFile(_)))
}

#[must_use]
pub fn is_entry(url: &Url) -> bool {
    matches!(
        parse_target(url),
        Some(Target::File(_) | Target::FilesystemFile(_))
    )
}

#[must_use]
pub fn is_expandable(url: &Url) -> bool {
    matches!(
        parse_target(url),
        Some(Target::List { .. } | Target::AltAlbum { .. } | Target::Dir(_))
    )
}

#[must_use]
pub fn has_selected_item(url: &Url) -> bool {
    matches!(
        parse_target(url),
        Some(Target::AltAlbum { item: Some(_), .. } | Target::List { item: Some(_), .. })
    )
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    match parse_target(url)? {
        Target::File(id) => Url::parse(&format!("https://pixeldrain.com/u/{id}")).ok(),
        Target::List { id, item: Some(i) } => {
            Url::parse(&format!("https://pixeldrain.com/l/{id}#item={i}")).ok()
        }
        Target::List { id, item: None } => {
            Url::parse(&format!("https://pixeldrain.com/l/{id}")).ok()
        }
        Target::AltAlbum { id, item: Some(i) } => {
            Url::parse(&format!("https://{ALT_DOMAIN}/#album={id}&item={i}")).ok()
        }
        Target::AltAlbum { id, item: None } => {
            Url::parse(&format!("https://{ALT_DOMAIN}/#album={id}")).ok()
        }
        Target::Dir(path) => Url::parse(&format!("https://pixeldrain.com/d/{path}")).ok(),
        Target::FilesystemFile(path) => {
            Url::parse(&format!("https://pixeldrain.com/api/filesystem/{path}")).ok()
        }
    }
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    match parse_target(url)? {
        Target::File(id) => Some(format!("pixeldrain.com://{id}")),
        Target::FilesystemFile(path) => Some(format!("pixeldrain.com://{path}")),
        Target::List { id, .. } | Target::AltAlbum { id, .. } => {
            Some(format!("pixeldrain.com://list/{id}"))
        }
        Target::Dir(path) => Some(format!("pixeldrain.com://dir/{path}")),
    }
}

#[must_use]
pub fn is_supported_host(url: &Url) -> bool {
    url.host_str()
        .is_some_and(|h| official_host(h) || alt_host(h))
}

fn is_captcha_status(status: Option<&str>) -> bool {
    status.is_some_and(|s| s.to_ascii_lowercase().ends_with("_captcha_required"))
}

fn read_text(response: Response) -> Result<String, Error> {
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Invalid);
    }
    String::from_utf8(bytes).map_err(|_| Error::Invalid)
}

fn read_json(response: Response) -> Result<(StatusCode, Value), Error> {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Error::RateLimited);
    }
    let text = read_text(response)?;
    let value: Value = serde_json::from_str(&text).map_err(|_| {
        if status == StatusCode::NOT_FOUND {
            Error::Missing
        } else {
            Error::Invalid
        }
    })?;
    check_api_error(status, &value)?;
    Ok((status, value))
}

fn check_api_error(status: StatusCode, value: &Value) -> Result<(), Error> {
    if value.get("success") == Some(&Value::Bool(false)) {
        let code = value.get("value").and_then(Value::as_str).unwrap_or("");
        if is_captcha_status(Some(code)) {
            return Err(Error::CaptchaRequired);
        }
        if code.eq_ignore_ascii_case("not_found") {
            return Err(Error::Missing);
        }
        if code.eq_ignore_ascii_case("out_of_transfer") {
            return Err(Error::RateLimited);
        }
        return Err(Error::Request);
    }
    if status == StatusCode::NOT_FOUND {
        return Err(Error::Missing);
    }
    if !status.is_success() {
        return Err(Error::Request);
    }
    Ok(())
}

fn parse_sha256(val: Option<&str>) -> Option<String> {
    val.filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

fn entry_from_file_json(data: &Value, folder: Vec<String>) -> Result<Entry, Error> {
    let id = data["id"]
        .as_str()
        .filter(|id| valid_id(id, 2))
        .ok_or(Error::Invalid)?;
    let raw_name = data["name"].as_str().unwrap_or(id);
    let name = if safe_name(raw_name) {
        raw_name.to_owned()
    } else {
        id.to_owned()
    };
    let stored =
        Url::parse(&format!("https://pixeldrain.com/u/{id}")).map_err(|_| Error::Invalid)?;
    let size = data["size"].as_u64();
    let sha256 = parse_sha256(data["hash_sha256"].as_str());
    let description = data["description"]
        .as_str()
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    let captcha_required = is_captcha_status(data["availability"].as_str());
    let speed_limited = data["download_speed_limit"].as_u64().unwrap_or(0) > 0;
    let abused = data["abuse_type"].as_str().is_some_and(|s| !s.is_empty());
    Ok(Entry {
        stored,
        name,
        folder,
        size,
        sha256,
        description,
        captcha_required,
        speed_limited,
        abused,
    })
}

fn collect_list(
    api: &impl Api,
    base: &str,
    id: &str,
    selected_index: Option<usize>,
) -> Result<Vec<Entry>, Error> {
    let url = format!("{base}/list/{id}");
    let (_, data) = read_json(api.get_json(&url).map_err(|_| Error::Request)?)?;
    let files = data["files"].as_array().ok_or(Error::Invalid)?;
    if files.is_empty() {
        return Err(Error::Empty);
    }
    let title = data["title"]
        .as_str()
        .filter(|t| !t.is_empty() && safe_name(t))
        .unwrap_or(id);
    let folder = vec![title.to_owned()];
    if let Some(idx) = selected_index {
        let item = files.get(idx).ok_or(Error::InvalidIndex)?;
        return Ok(vec![entry_from_file_json(item, folder)?]);
    }
    if files.len() > MAX_FILES {
        return Err(Error::Limit);
    }
    let mut entries = Vec::with_capacity(files.len());
    for item in files {
        entries.push(entry_from_file_json(item, folder.clone())?);
    }
    Ok(entries)
}

fn folder_segments(raw_path: &str, folder_id: &str, root_name: Option<&str>) -> Vec<String> {
    let dir_only = raw_path
        .rsplit_once('/')
        .map_or("", |(prefix, _)| prefix)
        .trim_start_matches('/');
    let mut segs: Vec<String> = dir_only
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(first) = segs.first_mut()
        && first == folder_id
        && let Some(root) = root_name.filter(|r| safe_name(r))
    {
        root.clone_into(first);
    }
    segs.into_iter().filter(|s| safe_name(s)).collect()
}

fn collect_filesystem(api: &impl Api, base: &str, start_path: &str) -> Result<Vec<Entry>, Error> {
    let mut files = Vec::new();
    let mut seen = HashSet::from([start_path.to_owned()]);
    let mut queue = VecDeque::from([(start_path.to_owned(), 0usize)]);
    while let Some((current_path, depth)) = queue.pop_front() {
        let url = format!("{base}/filesystem/{current_path}?stat");
        let (_, data) = read_json(api.get_json(&url).map_err(|_| Error::Request)?)?;
        let children = data["children"].as_array().ok_or(Error::Invalid)?;
        let pathlist = data["path"].as_array().ok_or(Error::Invalid)?;
        let folder_id = current_path.split('/').next().unwrap_or_default();
        let root_name = pathlist.iter().find_map(|p| {
            let is_dir = p["type"]
                .as_str()
                .is_some_and(|t| t.eq_ignore_ascii_case("dir"));
            let p_str = p["path"].as_str().unwrap_or_default();
            (is_dir && p_str == format!("/{folder_id}"))
                .then(|| p["name"].as_str())
                .flatten()
        });
        let single_file = children.is_empty() && !pathlist.is_empty();
        let items = if single_file { pathlist } else { children };
        let wanted_suffix = current_path.strip_prefix(folder_id).unwrap_or("");
        for item in items {
            let Some(item_type) = item["type"].as_str() else {
                continue;
            };
            let Some(item_path) = item["path"].as_str() else {
                continue;
            };
            let trimmed = item_path.trim_start_matches('/');
            if !safe_fs_path(trimmed) {
                continue;
            }
            if item_type.eq_ignore_ascii_case("file") {
                if single_file && !wanted_suffix.is_empty() && !item_path.ends_with(wanted_suffix) {
                    continue;
                }
                let raw_name = item["name"].as_str().ok_or(Error::Invalid)?;
                if !safe_name(raw_name) {
                    continue;
                }
                let stored =
                    Url::parse(&format!("https://pixeldrain.com/api/filesystem/{trimmed}"))
                        .map_err(|_| Error::Invalid)?;
                let folder = folder_segments(item_path, folder_id, root_name);
                files.push(Entry {
                    stored,
                    name: raw_name.to_owned(),
                    folder,
                    size: item["file_size"].as_u64(),
                    sha256: parse_sha256(item["sha256_sum"].as_str()),
                    description: None,
                    captcha_required: false,
                    speed_limited: false,
                    abused: false,
                });
                if files.len() > MAX_FILES {
                    return Err(Error::Limit);
                }
            } else if !single_file
                && item_type.eq_ignore_ascii_case("dir")
                && seen.insert(trimmed.to_owned())
            {
                if depth + 1 > MAX_DEPTH || seen.len() > MAX_FOLDERS {
                    return Err(Error::Limit);
                }
                queue.push_back((trimmed.to_owned(), depth + 1));
            }
        }
    }
    if files.is_empty() {
        return Err(Error::Empty);
    }
    Ok(files)
}

fn collect_with(
    api: &impl Api,
    base: &str,
    url: &Url,
    selection: Selection,
) -> Result<Vec<Entry>, Error> {
    match parse_target(url).ok_or(Error::Page)? {
        Target::List { id, item } => collect_list(api, base, &id, item),
        Target::AltAlbum { id, item } => {
            let idx = match selection {
                Selection::Selected => item,
                Selection::All => None,
            };
            collect_list(api, base, &id, idx)
        }
        Target::Dir(path) => collect_filesystem(api, base, &path),
        Target::File(_) | Target::FilesystemFile(_) => Err(Error::Page),
    }
}

pub fn collect(url: &Url, selection: Selection) -> Result<Vec<Entry>, Error> {
    let client = Client::new().map_err(|_| Error::Request)?;
    let base = api_base_url(&client)?;
    collect_with(&client, &base, url, selection)
}

fn allowed_media_redirect(from: &Url, response: &Response) -> Option<Url> {
    if !response.status().is_redirection() {
        return None;
    }
    let location = response.headers().get(header::LOCATION)?.to_str().ok()?;
    let next = from.join(location).ok()?;
    let host = next.host_str()?.to_ascii_lowercase();
    let valid_host = DOMAINS
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")));
    (next.scheme() == "https"
        && valid_host
        && next.port().is_none()
        && next.username().is_empty()
        && next.password().is_none()
        && next.fragment().is_none())
    .then_some(next)
}

fn is_error_body(response: &Response) -> bool {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return false;
    }
    if !status.is_success() {
        return true;
    }
    !response.headers().contains_key(header::CONTENT_DISPOSITION)
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| {
                let mime = ct.split(';').next().unwrap_or("").trim();
                mime.eq_ignore_ascii_case("text/html")
                    || mime.eq_ignore_ascii_case("application/xhtml+xml")
                    || mime.eq_ignore_ascii_case("application/json")
            })
}

fn map_error_response(response: Response) -> Error {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Error::RateLimited;
    }
    if let Ok(text) = read_text(response)
        && let Ok(val) = serde_json::from_str::<Value>(&text)
        && let Err(e) = check_api_error(status, &val)
    {
        return e;
    }
    if status == StatusCode::NOT_FOUND {
        Error::Missing
    } else {
        Error::Request
    }
}

#[derive(Clone)]
pub struct File {
    name: Option<String>,
    size: Option<u64>,
    sha256: Option<String>,
    filesystem: bool,
    speed_limited: bool,
    download_url: Url,
}

impl File {
    pub fn resolve(url: &Url) -> Result<Self, Error> {
        let client = Client::new().map_err(|_| Error::Request)?;
        let base = api_base_url(&client)?;
        Self::open(&client, &base, url)
    }

    fn open(api: &impl Api, base: &str, url: &Url) -> Result<Self, Error> {
        match parse_target(url).ok_or(Error::Page)? {
            Target::File(id) => {
                let info_url = format!("{base}/file/{id}/info");
                let (_, data) = read_json(api.get_json(&info_url).map_err(|_| Error::Request)?)?;
                let entry = entry_from_file_json(&data, Vec::new())?;
                if entry.abused {
                    return Err(Error::Missing);
                }
                if entry.captcha_required {
                    return Err(Error::CaptchaRequired);
                }
                let download_url = Url::parse(&format!("{base}/file/{id}?download"))
                    .map_err(|_| Error::Invalid)?;
                Ok(Self {
                    name: Some(entry.name),
                    size: entry.size.filter(|s| *s > 0),
                    sha256: entry.sha256,
                    filesystem: false,
                    speed_limited: entry.speed_limited,
                    download_url,
                })
            }
            Target::FilesystemFile(path) => {
                let name = path
                    .rsplit('/')
                    .next()
                    .filter(|n| safe_name(n))
                    .map(str::to_owned);
                let download_url =
                    Url::parse(&format!("{base}/filesystem/{path}")).map_err(|_| Error::Invalid)?;
                Ok(Self {
                    name,
                    size: None,
                    sha256: None,
                    filesystem: true,
                    speed_limited: false,
                    download_url,
                })
            }
            Target::List { .. } | Target::AltAlbum { .. } | Target::Dir(_) => Err(Error::Page),
        }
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
    pub const fn is_filesystem(&self) -> bool {
        self.filesystem
    }

    #[must_use]
    pub const fn speed_limited(&self) -> bool {
        self.speed_limited
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        if self.filesystem { requested.max(1) } else { 1 }
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(client, headers)
    }

    fn fetch(&self, api: &impl Api, headers: &HeaderMap) -> io::Result<Response> {
        let mut response = api.download(&self.download_url, headers)?;
        if let Some(next) = allowed_media_redirect(&self.download_url, &response) {
            drop(response);
            response = api.download(&next, headers)?;
        }
        if is_error_body(&response) {
            return Err(io::Error::other(map_error_response(response)));
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;
    use serde_json::json;
    use std::{cell::RefCell, collections::HashMap};

    struct Fake {
        json: HashMap<String, (u16, String)>,
        downloads: RefCell<VecDeque<Response>>,
    }

    impl Fake {
        fn new(json: HashMap<String, (u16, String)>) -> Self {
            Self {
                json,
                downloads: RefCell::new(VecDeque::new()),
            }
        }
    }

    impl Api for Fake {
        fn get_json(&self, url: &str) -> io::Result<Response> {
            let (code, body) =
                self.json.get(url).cloned().unwrap_or_else(|| {
                    (404, r#"{"success":false,"value":"not_found"}"#.to_owned())
                });
            Ok(raw(code, "application/json", &body))
        }

        fn download(&self, _url: &Url, _headers: &HeaderMap) -> io::Result<Response> {
            self.downloads
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| io::Error::other("no download mock"))
        }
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
    fn parses_all_official_and_alt_targets() {
        for host in DOMAINS {
            let u = Url::parse(&format!("https://{host}/u/Abc12345")).unwrap();
            assert_eq!(parse_target(&u), Some(Target::File("Abc12345".to_owned())));
            assert_eq!(
                canonical(&u).unwrap().as_str(),
                "https://pixeldrain.com/u/Abc12345"
            );
            assert_eq!(link_id(&u).as_deref(), Some("pixeldrain.com://Abc12345"));
        }
        let l = Url::parse("https://pixeldrain.com/l/PfYpEZVA#item=0").unwrap();
        assert_eq!(
            parse_target(&l),
            Some(Target::List {
                id: "PfYpEZVA".to_owned(),
                item: Some(0)
            })
        );
        let alt0 = Url::parse("https://pixeldrain.eu.cc/#album=PfYpEZVA&item=0").unwrap();
        assert_eq!(
            parse_target(&alt0),
            Some(Target::AltAlbum {
                id: "PfYpEZVA".to_owned(),
                item: Some(0)
            })
        );
        let alt_all = Url::parse("https://pixeldrain.eu.cc/#album=PfYpEZVA").unwrap();
        assert_eq!(
            parse_target(&alt_all),
            Some(Target::AltAlbum {
                id: "PfYpEZVA".to_owned(),
                item: None
            })
        );
        for bad in [
            "https://pixeldrain.eu.cc/#album=PfYpEZVA&item=-1",
            "https://pixeldrain.eu.cc/#album=PfYpEZVA&item=abc",
            "https://pixeldrain.eu.cc/#album=PfYpEZVA&extra=1",
            "https://pixeldrain.eu.cc/#album=../bad&item=0",
            "https://pixeldrain.eu.cc/u/Abc12345",
            "https://pixeldrain.eu.cc/api/file/a",
            "https://pixeldrain.eu.cc/api/file/../bad",
            "https://pixeldrain.eu.cc/api/file/Abc12345/extra",
            "https://pixeldrain.eu.cc/api/file/Abc12345?download=1",
            "https://pixeldrain.eu.cc/api/file/Abc12345#frag",
            "http://pixeldrain.eu.cc/api/file/Abc12345",
            "https://sub.pixeldrain.eu.cc/api/file/Abc12345",
            "http://pixeldrain.com/u/Abc12345",
            "https://pixeldrain.com.evil.test/u/Abc12345",
            "https://user:pass@pixeldrain.com/u/Abc12345",
        ] {
            let u = Url::parse(bad).unwrap();
            assert_eq!(parse_target(&u), None, "{bad}");
        }
        let alt_file = Url::parse("https://pixeldrain.eu.cc/api/file/Abc12345").unwrap();
        assert_eq!(
            parse_target(&alt_file),
            Some(Target::File("Abc12345".to_owned()))
        );
        assert_eq!(
            canonical(&alt_file).as_ref().map(Url::as_str),
            Some("https://pixeldrain.com/u/Abc12345")
        );
        assert_eq!(
            link_id(&alt_file).as_deref(),
            Some("pixeldrain.com://Abc12345")
        );
    }

    #[test]
    fn alt_api_file_resolves_only_against_official_pixeldrain_api() -> Result<(), Error> {
        let info = json!({
            "id": "Good1234",
            "name": "clip.bin",
            "size": 42,
            "hash_sha256": "c".repeat(64)
        })
        .to_string();
        let api = Fake::new(HashMap::from([(
            "https://pixeldrain.com/api/file/Good1234/info".to_owned(),
            (200, info),
        )]));
        let url = Url::parse("https://pixeldrain.eu.cc/api/file/Good1234").unwrap();
        let base = "https://pixeldrain.com/api";
        assert_eq!(
            canonical(&url).as_ref().map(Url::as_str),
            Some("https://pixeldrain.com/u/Good1234")
        );
        let opened = File::open(&api, base, &url)?;
        assert_eq!(opened.name(), Some("clip.bin"));
        assert_eq!(opened.size(), Some(42));
        Ok(())
    }

    #[test]
    fn list_and_alt_album_selection_and_dedup() -> Result<(), Error> {
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let list_json = json!({
            "id": "List1",
            "title": "Sample Album",
            "files": [
                {"id": "File0001", "name": "alpha.bin", "size": 1024, "hash_sha256": sha_a},
                {"id": "File0002", "name": "beta.bin", "size": 2048, "hash_sha256": sha_b}
            ]
        })
        .to_string();
        let api = Fake::new(HashMap::from([(
            "https://pixeldrain.com/api/list/List1".to_owned(),
            (200, list_json),
        )]));
        let base = "https://pixeldrain.com/api";

        let alt_item0 = Url::parse("https://pixeldrain.eu.cc/#album=List1&item=0").unwrap();
        let selected = collect_with(&api, base, &alt_item0, Selection::Selected)?;
        assert_eq!(selected.len(), 1);
        assert_eq!(
            selected[0].stored.as_str(),
            "https://pixeldrain.com/u/File0001"
        );
        assert_eq!(selected[0].name, "alpha.bin");
        assert_eq!(selected[0].folder, vec!["Sample Album"]);

        let all = collect_with(&api, base, &alt_item0, Selection::All)?;
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].stored, selected[0].stored);
        assert_eq!(all[1].stored.as_str(), "https://pixeldrain.com/u/File0002");

        let canonical_item1 = Url::parse("https://pixeldrain.com/l/List1#item=1").unwrap();
        let java_item1 = collect_with(&api, base, &canonical_item1, Selection::All)?;
        assert_eq!(java_item1.len(), 1);
        assert_eq!(
            java_item1[0].stored.as_str(),
            "https://pixeldrain.com/u/File0002"
        );

        let alt_oob = Url::parse("https://pixeldrain.eu.cc/#album=List1&item=9").unwrap();
        assert_eq!(
            collect_with(&api, base, &alt_oob, Selection::Selected),
            Err(Error::InvalidIndex)
        );
        Ok(())
    }

    #[test]
    fn filesystem_folder_and_single_file_match_java() -> Result<(), Error> {
        let sha_a = "a".repeat(64);
        let sha_b = "b".repeat(64);
        let dir_json = json!({
            "path": [{"type": "dir", "path": "/Dir12345", "name": "RootName"}],
            "children": [
                {"type": "file", "path": "/Dir12345/one.bin", "name": "one.bin", "file_size": 300, "sha256_sum": sha_a},
                {"type": "dir", "path": "/Dir12345/sub", "name": "sub"}
            ]
        })
        .to_string();
        let sub_json = json!({
            "path": [
                {"type": "dir", "path": "/Dir12345", "name": "RootName"},
                {"type": "dir", "path": "/Dir12345/sub", "name": "sub"}
            ],
            "children": [
                {"type": "file", "path": "/Dir12345/sub/two.bin", "name": "two.bin", "file_size": 500, "sha256_sum": sha_b}
            ]
        })
        .to_string();
        let solo_json = json!({
            "path": [
                {"type": "dir", "path": "/Dir12345", "name": "RootName"},
                {"type": "file", "path": "/Dir12345/solo.bin", "name": "solo.bin", "file_size": 400, "sha256_sum": sha_b}
            ],
            "children": []
        })
        .to_string();
        let api = Fake::new(HashMap::from([
            (
                "https://pixeldrain.com/api/filesystem/Dir12345?stat".to_owned(),
                (200, dir_json),
            ),
            (
                "https://pixeldrain.com/api/filesystem/Dir12345/sub?stat".to_owned(),
                (200, sub_json),
            ),
            (
                "https://pixeldrain.com/api/filesystem/Dir12345/solo.bin?stat".to_owned(),
                (200, solo_json),
            ),
        ]));
        let base = "https://pixeldrain.com/api";
        let entries = collect_with(
            &api,
            base,
            &Url::parse("https://pixeldrain.com/d/Dir12345").unwrap(),
            Selection::All,
        )?;
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].stored.as_str(),
            "https://pixeldrain.com/api/filesystem/Dir12345/one.bin"
        );
        assert_eq!(entries[0].folder, vec!["RootName"]);
        assert_eq!(
            entries[1].stored.as_str(),
            "https://pixeldrain.com/api/filesystem/Dir12345/sub/two.bin"
        );
        assert_eq!(entries[1].folder, vec!["RootName", "sub"]);

        let solo = collect_with(
            &api,
            base,
            &Url::parse("https://pixeldrain.com/d/Dir12345/solo.bin").unwrap(),
            Selection::All,
        )?;
        assert_eq!(solo.len(), 1);
        assert_eq!(solo[0].name, "solo.bin");
        assert_eq!(solo[0].folder, vec!["RootName"]);
        Ok(())
    }

    #[test]
    fn file_info_handles_captcha_abuse_and_html_rejection() -> Result<(), Box<dyn std::error::Error>>
    {
        let sha = "c".repeat(64);
        let api = Fake::new(HashMap::from([
            (
                "https://pixeldrain.com/api/file/Good1234/info".to_owned(),
                (200, json!({"id":"Good1234","name":"ok.bin","size":10,"hash_sha256":sha}).to_string()),
            ),
            (
                "https://pixeldrain.com/api/file/Cap12345/info".to_owned(),
                (200, json!({"id":"Cap12345","name":"cap.bin","size":10,"hash_sha256":sha,"availability":"file_rate_limited_captcha_required"}).to_string()),
            ),
            (
                "https://pixeldrain.com/api/file/Abuse123/info".to_owned(),
                (200, json!({"id":"Abuse123","name":"bad.bin","size":10,"hash_sha256":sha,"abuse_type":"dmca"}).to_string()),
            ),
        ]));
        let base = "https://pixeldrain.com/api";
        assert_eq!(
            File::open(
                &api,
                base,
                &Url::parse("https://pixeldrain.com/u/Cap12345")?
            )
            .err(),
            Some(Error::CaptchaRequired)
        );
        assert_eq!(
            File::open(
                &api,
                base,
                &Url::parse("https://pixeldrain.com/u/Abuse123")?
            )
            .err(),
            Some(Error::Missing)
        );
        let good = File::open(
            &api,
            base,
            &Url::parse("https://pixeldrain.com/u/Good1234")?,
        )?;
        assert_eq!(good.max_chunks(4), 1);
        assert_eq!(good.sha256(), Some(sha.as_str()));
        api.downloads
            .borrow_mut()
            .push_back(raw(200, "text/html", "<html>error</html>"));
        assert!(good.fetch(&api, &HeaderMap::new()).is_err());
        api.downloads
            .borrow_mut()
            .push_back(raw(200, "application/octet-stream", "0123456789"));
        let mut out = String::new();
        good.fetch(&api, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut out)?;
        assert_eq!(out, "0123456789");
        Ok(())
    }
}
