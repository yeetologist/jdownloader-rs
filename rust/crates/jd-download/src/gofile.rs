use crate::{probe::Response, publish::validate_name, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use reqwest::Url;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashSet, VecDeque},
    io::{self, Read},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

pub(crate) const UA: &str = "JDownloader<->Gofile";
pub const PASSWORD_VAR: &str = "JD_GOFILE_PASSWORD";
const LIMIT: u64 = 8 << 20;
const API_ATTEMPTS: u32 = 6;
const API_WAIT: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_secs(60);
const MAX_DEPTH: usize = 8;
const MAX_FOLDERS: usize = 64;
const MAX_FILES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Restricted,
    Password,
    Empty,
    Missing,
    Request,
    RateLimited,
    Throttled(Duration),
    Limit,
    Page,
    Flagged,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let Self::Throttled(wait) = self {
            return write!(
                f,
                "GoFile rate limit reached; the server asks to wait {}s",
                wait.as_secs()
            );
        }
        f.write_str(match self {
            Self::Invalid => "Invalid or oversized GoFile response",
            Self::Restricted => "GoFile requires an account or premium access",
            Self::Password => "GoFile password missing or wrong; set JD_GOFILE_PASSWORD",
            Self::Empty => "No downloadable files in this GoFile folder",
            Self::Missing => "GoFile file or folder unavailable",
            Self::Request => "GoFile request failed",
            Self::RateLimited | Self::Throttled(_) => "GoFile rate limit reached; retry later",
            Self::Limit => "GoFile folder tree exceeds depth, folder or file bounds",
            Self::Page => "Use grab https://gofile.io/d/CODE before queueing",
            Self::Flagged => "GoFile flagged this file as malicious; download refused",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Debug, PartialEq, Eq)]
enum Fault {
    Fatal(Error),
    Expired,
    Busy(Option<Duration>),
}

impl From<Error> for Fault {
    fn from(error: Error) -> Self {
        Self::Fatal(error)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    #[must_use]
    pub fn new(plain: &str) -> Option<Self> {
        (!plain.is_empty()).then(|| {
            Self(
                crate::integrity::Digest::from(<[u8; 32]>::from(Sha256::digest(plain.as_bytes())))
                    .to_string(),
            )
        })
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

pub(crate) trait Api {
    fn account(&self) -> io::Result<Response>;
    fn contents(
        &self,
        code: &str,
        token: &str,
        website: &str,
        password: Option<&str>,
    ) -> io::Result<Response>;
    fn download(
        &self,
        link: &Url,
        headers: &HeaderMap,
        cookie: HeaderValue,
    ) -> io::Result<Response>;
    fn pause(&self, wait: Duration) {
        std::thread::sleep(wait);
    }
}

impl Api for Client {
    fn account(&self) -> io::Result<Response> {
        self.gofile_account()
    }

    fn contents(
        &self,
        code: &str,
        token: &str,
        website: &str,
        password: Option<&str>,
    ) -> io::Result<Response> {
        self.gofile_contents(code, token, website, password)
    }

    fn download(
        &self,
        link: &Url,
        headers: &HeaderMap,
        cookie: HeaderValue,
    ) -> io::Result<Response> {
        self.get_as(
            link.as_str(),
            headers,
            Some(cookie),
            Some("https://gofile.io/"),
            Some(UA),
        )
    }
}

pub(crate) struct Guest(Mutex<Option<String>>);

static GUEST: Guest = Guest::new();

impl Guest {
    const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn token(&self, api: &impl Api) -> Result<String, Fault> {
        let mut slot = self.0.lock().map_err(|_| Error::Request)?;
        if let Some(token) = slot.as_ref() {
            return Ok(token.clone());
        }
        let response = api.account().map_err(|_| Error::Request)?;
        let token = data(response).map_err(|f| match f {
            Fault::Expired => Fault::Fatal(Error::Request),
            other => other,
        })?["token"]
            .as_str()
            .filter(|t| identifier(t))
            .ok_or(Error::Invalid)?
            .to_owned();
        *slot = Some(token.clone());
        Ok(token)
    }

    fn forget(&self, stale: &str) {
        if let Ok(mut slot) = self.0.lock()
            && slot.as_deref() == Some(stale)
        {
            *slot = None;
        }
    }
}

pub const DOMAINS: [&str; 1] = ["gofile.io"];

fn identifier(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn path(url: &Url) -> Option<&str> {
    (url.scheme() == "https"
        && url.host_str() == Some(DOMAINS[0])
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url.path())?
    .strip_prefix("/d/")
}

#[must_use]
pub fn is_share(url: &Url) -> bool {
    path(url).is_some_and(|s| identifier(s.strip_suffix('/').unwrap_or(s)))
}

fn split_entry(url: &Url) -> Result<(&str, &str), Error> {
    let mut parts = path(url).ok_or(Error::Page)?.split('/');
    match (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) {
        (Some(code), Some("file"), Some(id), Some(name), None)
            if identifier(code) && identifier(id) && !name.is_empty() =>
        {
            Ok((code, id))
        }
        _ => Err(Error::Page),
    }
}

#[must_use]
pub fn entry_id(url: &Url) -> Option<String> {
    let (code, id) = split_entry(url).ok()?;
    Some(format!("gofile:{code}/{id}"))
}

pub fn is_entry(url: &Url) -> Result<bool, Error> {
    if url.host_str() != Some(DOMAINS[0]) {
        return Ok(false);
    }
    split_entry(url).map(|_| true)
}

fn retry_after(response: &Response) -> Option<Duration> {
    response
        .headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()
        .map(Duration::from_secs)
}

fn data(response: Response) -> Result<Value, Fault> {
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Fault::Busy(retry_after(&response)));
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Request)?;
    if bytes.len() as u64 > LIMIT {
        return Err(Error::Invalid.into());
    }
    decode(status, &bytes)
}

fn decode(status: StatusCode, bytes: &[u8]) -> Result<Value, Fault> {
    let Ok(mut result) = serde_json::from_slice::<Value>(bytes) else {
        return Err(match status {
            StatusCode::UNAUTHORIZED => Fault::Expired,
            StatusCode::NOT_FOUND => Error::Missing.into(),
            s if s.is_success() => Error::Invalid.into(),
            _ => Error::Request.into(),
        });
    };
    match result["status"].as_str() {
        Some("ok") => (),
        Some("error-notFound") => return Err(Error::Missing.into()),
        Some("error-passwordRequired" | "error-passwordWrong") => {
            return Err(Error::Password.into());
        }
        Some("error-notPremium" | "error-notPublic" | "error-premiumRequired") => {
            return Err(Error::Restricted.into());
        }
        Some("error-rateLimit") => return Err(Fault::Busy(None)),
        Some("error-token" | "error-auth" | "error-wrongToken") => return Err(Fault::Expired),
        _ if status == StatusCode::UNAUTHORIZED => return Err(Fault::Expired),
        _ => return Err(Error::Request.into()),
    }
    let data = result.get_mut("data").ok_or(Error::Invalid)?.take();
    if matches!(
        data["passwordStatus"].as_str(),
        Some("passwordRequired" | "passwordWrong")
    ) {
        return Err(Error::Password.into());
    }
    if data["canAccess"] == false {
        return Err(Error::Restricted.into());
    }
    Ok(data)
}

fn website(token: &str) -> Result<String, Error> {
    let block = SystemTime::UNIX_EPOCH
        .elapsed()
        .map_err(|_| Error::Request)?
        .as_secs()
        / 14400;
    let payload = format!("{UA}::::{token}::{block}::9844d94d963d30");
    Ok(
        crate::integrity::Digest::from(<[u8; 32]>::from(Sha256::digest(payload.as_bytes())))
            .to_string(),
    )
}

fn cookie(token: &str) -> Result<HeaderValue, Error> {
    let mut value =
        HeaderValue::from_str(&format!("accountToken={token}")).map_err(|_| Error::Invalid)?;
    value.set_sensitive(true);
    Ok(value)
}

fn backoff(attempt: u32, hint: Option<Duration>) -> Duration {
    hint.unwrap_or_else(|| Duration::from_secs(2u64 << attempt))
        .min(MAX_WAIT)
}

struct Context<'a, A: Api> {
    api: &'a A,
    guest: &'a Guest,
    password: Option<&'a Password>,
}

impl<A: Api> Context<'_, A> {
    fn contents(&self, code: &str) -> Result<(Value, HeaderValue), Error> {
        if !identifier(code) {
            return Err(Error::Page);
        }
        let mut renewed = false;
        let mut attempt = 0;
        loop {
            let result = self.guest.token(self.api).and_then(|token| {
                let reply = self
                    .api
                    .contents(
                        code,
                        &token,
                        &website(&token)?,
                        self.password.map(|p| p.0.as_str()),
                    )
                    .map_err(|_| Error::Request)?;
                if matches!(reply.status().as_u16(), 502..=504) {
                    return Err(Error::Request.into());
                }
                match data(reply) {
                    Err(Fault::Expired) => {
                        self.guest.forget(&token);
                        Err(Fault::Expired)
                    }
                    value => Ok((value?, cookie(&token)?)),
                }
            });
            match result {
                Ok(value) => return Ok(value),
                Err(Fault::Expired) if !renewed => renewed = true,
                Err(Fault::Expired) => return Err(Error::Request),
                Err(Fault::Fatal(Error::Request)) if attempt == 0 => {
                    attempt += 1;
                    self.api.pause(backoff(0, None));
                }
                Err(Fault::Fatal(e)) => return Err(e),
                Err(Fault::Busy(hint)) => {
                    attempt += 1;
                    if let Some(wait) = hint.filter(|w| attempt >= API_ATTEMPTS || *w > MAX_WAIT) {
                        return Err(Error::Throttled(wait));
                    }
                    if attempt >= API_ATTEMPTS {
                        return Err(Error::RateLimited);
                    }
                    self.api.pause(hint.unwrap_or(API_WAIT).min(MAX_WAIT));
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub stored: Url,
    pub id: String,
    pub name: String,
    pub folder: Vec<String>,
    pub size: Option<u64>,
    pub md5: Option<String>,
    pub flagged: bool,
    link: Url,
}

fn safe_name(name: &str) -> bool {
    !name.starts_with(['.', '-'])
        && !name.contains(['%', '\u{2028}', '\u{2029}'])
        && validate_name(name).is_ok()
}

fn download_link(item: &Value) -> Result<Url, Error> {
    let raw = item["link"]
        .as_str()
        .filter(|l| !l.is_empty())
        .or_else(|| item["directLink"].as_str())
        .ok_or(Error::Invalid)?;
    allowed_media(Url::parse(raw).map_err(|_| Error::Invalid)?)
}

fn redirected(from: &Url, response: &Response) -> Option<Url> {
    if !response.status().is_redirection() {
        return None;
    }
    let location = response.headers().get(header::LOCATION)?.to_str().ok()?;
    allowed_media(from.join(location).ok()?).ok()
}

fn allowed_media(link: Url) -> Result<Url, Error> {
    if link.scheme() != "https"
        || !link.host_str().is_some_and(|h| h.ends_with(".gofile.io"))
        || link.port().is_some()
        || !link.username().is_empty()
        || link.password().is_some()
        || link.fragment().is_some()
        || !link.path().starts_with("/download/")
    {
        return Err(Error::Invalid);
    }
    Ok(link)
}

fn flagged(item: &Value) -> Result<bool, Error> {
    match &item["viruses"] {
        Value::Null => Ok(false),
        Value::Array(list) => Ok(!list.is_empty()),
        _ => Err(Error::Invalid),
    }
}

fn entry(code: &str, id: &str, item: &Value, folder: &[String]) -> Result<Entry, Error> {
    let name = item["name"].as_str().ok_or(Error::Invalid)?;
    if !identifier(id) || !safe_name(name) {
        return Err(Error::Invalid);
    }
    let link = download_link(item)?;
    let mut stored = Url::parse("https://gofile.io/d/").map_err(|_| Error::Invalid)?;
    stored
        .path_segments_mut()
        .map_err(|()| Error::Invalid)?
        .pop_if_empty()
        .extend([code, "file", id, name]);
    let md5 = item["md5"]
        .as_str()
        .filter(|m| m.len() == 32 && m.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase);
    Ok(Entry {
        stored,
        id: id.to_owned(),
        name: name.to_owned(),
        folder: folder.to_vec(),
        size: item["size"].as_u64(),
        md5,
        flagged: flagged(item)?,
        link,
    })
}

type Subfolder = (String, Vec<String>);

fn level(
    code: &str,
    data: &Value,
    folder: &[String],
) -> Result<(Vec<Entry>, Vec<Subfolder>), Error> {
    let mut files = Vec::new();
    let mut nested = Vec::new();
    match data["type"].as_str() {
        Some("file") => files.push(entry(
            code,
            data["id"].as_str().unwrap_or(code),
            data,
            folder,
        )?),
        Some("folder") => {
            for (id, item) in data["children"].as_object().ok_or(Error::Invalid)? {
                match item["type"].as_str() {
                    Some("file") => files.push(entry(code, id, item, folder)?),
                    Some("folder") => {
                        let child = item["code"]
                            .as_str()
                            .filter(|c| identifier(c))
                            .ok_or(Error::Invalid)?;
                        let name = item["name"]
                            .as_str()
                            .filter(|n| safe_name(n))
                            .unwrap_or(child);
                        let mut sub = folder.to_vec();
                        sub.push(name.to_owned());
                        nested.push((child.to_owned(), sub));
                    }
                    _ => (),
                }
            }
        }
        _ => return Err(Error::Invalid),
    }
    Ok((files, nested))
}

fn folder_name(data: &Value, code: &str) -> String {
    data["name"]
        .as_str()
        .filter(|n| safe_name(n))
        .unwrap_or(code)
        .to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crawl {
    pub entries: Vec<Entry>,
    pub failures: Vec<(Vec<String>, Error)>,
}

fn walk<A: Api>(ctx: &Context<'_, A>, root: &str) -> Result<Vec<Entry>, Error> {
    let crawl = walk_partial(ctx, root)?;
    match crawl.failures.into_iter().next() {
        Some((_, error)) => Err(error),
        None => Ok(crawl.entries),
    }
}

fn walk_partial<A: Api>(ctx: &Context<'_, A>, root: &str) -> Result<Crawl, Error> {
    let mut files = Vec::new();
    let mut failures = Vec::new();
    let mut seen = HashSet::from([root.to_owned()]);
    let mut queue = VecDeque::from([(root.to_owned(), None::<Vec<String>>)]);
    while let Some((code, folder)) = queue.pop_front() {
        let data = match (ctx.contents(&code), &folder) {
            (Ok((data, _)), _) => data,
            (Err(error), Some(path)) if !matches!(error, Error::Limit) => {
                failures.push((path.clone(), error));
                continue;
            }
            (Err(error), _) => return Err(error),
        };
        let folder = match folder {
            Some(folder) => folder,
            None if data["type"] == "folder" => vec![folder_name(&data, &code)],
            None => Vec::new(),
        };
        let (mut found, nested) = level(&code, &data, &folder)?;
        if code == root && nested.is_empty() && found.len() == 1 {
            found[0].folder.clear();
        }
        files.extend(found);
        if files.len() > MAX_FILES {
            return Err(Error::Limit);
        }
        for (child, sub) in nested {
            if !seen.insert(child.clone()) {
                continue;
            }
            if sub.len() > MAX_DEPTH || seen.len() > MAX_FOLDERS {
                return Err(Error::Limit);
            }
            queue.push_back((child, Some(sub)));
        }
    }
    if files.is_empty() {
        return Err(failures.into_iter().next().map_or(Error::Empty, |(_, e)| e));
    }
    Ok(Crawl {
        entries: files,
        failures,
    })
}

pub fn collect_partial(url: &Url) -> Result<Crawl, Error> {
    if !is_share(url) {
        return Err(Error::Page);
    }
    let client = Client::new().map_err(|_| Error::Request)?;
    let password = Password::from_env();
    let ctx = Context {
        api: &client,
        guest: &GUEST,
        password: password.as_ref(),
    };
    walk_partial(&ctx, path(url).ok_or(Error::Page)?.trim_end_matches('/'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub entries: Vec<Entry>,
    pub subfolders: Vec<(Url, Vec<String>)>,
}

pub fn parse_listing(share: &Url, body: &str) -> Result<Saved, Error> {
    if !is_share(share) {
        return Err(Error::Page);
    }
    if body.len() as u64 > LIMIT {
        return Err(Error::Invalid);
    }
    let code = path(share).ok_or(Error::Page)?.trim_end_matches('/');
    let data = decode(StatusCode::OK, body.as_bytes()).map_err(|fault| match fault {
        Fault::Fatal(error) => error,
        Fault::Busy(_) => Error::RateLimited,
        Fault::Expired => Error::Request,
    })?;
    if data["code"].as_str().is_some_and(|c| c != code) {
        return Err(Error::Invalid);
    }
    let folder = if data["type"] == "folder" {
        vec![folder_name(&data, code)]
    } else {
        Vec::new()
    };
    let (mut entries, nested) = level(code, &data, &folder)?;
    if nested.is_empty() && entries.len() == 1 {
        entries[0].folder.clear();
    }
    if entries.len() > MAX_FILES || nested.len() > MAX_FOLDERS {
        return Err(Error::Limit);
    }
    let mut subfolders = Vec::new();
    for (child, sub) in nested {
        let mut url = Url::parse("https://gofile.io/d/").map_err(|_| Error::Invalid)?;
        url.path_segments_mut()
            .map_err(|()| Error::Invalid)?
            .pop_if_empty()
            .push(&child);
        subfolders.push((url, sub));
    }
    if entries.is_empty() && subfolders.is_empty() {
        return Err(Error::Empty);
    }
    Ok(Saved {
        entries,
        subfolders,
    })
}

pub fn collect_entries(url: &Url, password: Option<&Password>) -> Result<Vec<Entry>, Error> {
    if !is_share(url) {
        return Err(Error::Page);
    }
    let client = Client::new().map_err(|_| Error::Request)?;
    let ctx = Context {
        api: &client,
        guest: &GUEST,
        password,
    };
    walk(&ctx, path(url).ok_or(Error::Page)?.trim_end_matches('/'))
}

pub fn collect(url: &Url) -> Result<Vec<Entry>, Error> {
    collect_entries(url, Password::from_env().as_ref())
}

fn find<A: Api>(ctx: &Context<'_, A>, url: &Url) -> Result<(Entry, HeaderValue), Error> {
    let (code, _) = split_entry(url)?;
    let (data, cookie) = ctx.contents(code)?;
    let (files, _) = level(code, &data, &[])?;
    let found = files
        .into_iter()
        .find(|e| &e.stored == url)
        .ok_or(Error::Missing)?;
    Ok((found, cookie))
}

fn stale(response: &Response) -> bool {
    let status = response.status();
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
                .is_some_and(|v| v.starts_with("text/html") || v.starts_with("application/json")))
}

#[derive(Clone)]
pub struct File {
    md5: Option<String>,
    size: Option<u64>,
    page: Url,
    password: Option<Password>,
    current: Arc<Mutex<(Url, HeaderValue)>>,
}

impl File {
    pub fn resolve(url: &Url) -> Result<Self, Error> {
        Self::resolve_with(url, Password::from_env())
    }

    pub fn resolve_with(url: &Url, password: Option<Password>) -> Result<Self, Error> {
        let client = Client::new().map_err(|_| Error::Request)?;
        Self::open(&client, &GUEST, url, password)
    }

    fn open(
        api: &impl Api,
        guest: &Guest,
        url: &Url,
        password: Option<Password>,
    ) -> Result<Self, Error> {
        if !is_entry(url)? {
            return Err(Error::Page);
        }
        let ctx = Context {
            api,
            guest,
            password: password.as_ref(),
        };
        let (entry, cookie) = find(&ctx, url)?;
        if entry.flagged {
            return Err(Error::Flagged);
        }
        Ok(Self {
            page: url.clone(),
            password,
            md5: entry.md5,
            size: entry.size.filter(|s| *s > 0),
            current: Arc::new(Mutex::new((entry.link, cookie))),
        })
    }

    #[must_use]
    pub fn md5(&self) -> Option<&str> {
        self.md5.as_deref()
    }

    #[must_use]
    pub const fn size(&self) -> Option<u64> {
        self.size
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        self.fetch(client, &GUEST, headers)
    }

    fn fetch(&self, api: &impl Api, guest: &Guest, headers: &HeaderMap) -> io::Result<Response> {
        let failed = |e: Error| io::Error::other(e);
        let mut renewed = false;
        loop {
            let (link, cookie) = self
                .current
                .lock()
                .map_err(|_| failed(Error::Request))?
                .clone();
            let mut response = api.download(&link, headers, cookie.clone())?;
            if let Some(next) = redirected(&link, &response) {
                drop(response);
                response = api.download(&next, headers, cookie.clone())?;
            }
            if response.status() == StatusCode::TOO_MANY_REQUESTS || !stale(&response) {
                return Ok(response);
            }
            if renewed {
                return Err(failed(Error::Request));
            }
            renewed = true;
            if let Some(token) = cookie
                .to_str()
                .ok()
                .and_then(|c| c.strip_prefix("accountToken="))
            {
                guest.forget(token);
            }
            let ctx = Context {
                api,
                guest,
                password: self.password.as_ref(),
            };
            let (entry, cookie) = find(&ctx, &self.page).map_err(failed)?;
            if entry.flagged {
                return Err(failed(Error::Flagged));
            }
            if self.md5.is_some() && entry.md5 != self.md5 {
                return Err(failed(Error::Invalid));
            }
            let fresh = (entry.link, cookie);
            *self.current.lock().map_err(|_| failed(Error::Request))? = fresh;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::Plugin;
    use serde_json::json;
    use std::cell::RefCell;

    fn reply(body: &Value) -> Response {
        Response::new(Box::new(io::Cursor::new(body.to_string())))
    }

    fn raw(status: u16, kind: &str, body: &str) -> Response {
        let mut response =
            Response::new(Box::new(io::Cursor::new(body.to_owned())) as crate::probe::Body);
        *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
        if let Ok(v) = HeaderValue::from_str(kind) {
            response.headers_mut().insert(header::CONTENT_TYPE, v);
        }
        response
    }

    fn file(id: &str, name: &str) -> Value {
        json!({"type":"file","id":id,"name":name,"size":3,"md5":"0123456789ABCDEF0123456789abcdef",
            "link":format!("https://store1.gofile.io/download/web/{id}/{name}")})
    }

    fn folder(children: &Value) -> Value {
        json!({"status":"ok","data":{"type":"folder","canAccess":true,"children":children}})
    }

    #[derive(Default)]
    struct Fake {
        accounts: RefCell<u32>,
        account_replies: RefCell<VecDeque<Response>>,
        contents: RefCell<VecDeque<Response>>,
        downloads: RefCell<VecDeque<Response>>,
        calls: RefCell<Vec<(String, String, Option<String>)>>,
        waits: RefCell<Vec<Duration>>,
    }

    impl Api for Fake {
        fn account(&self) -> io::Result<Response> {
            *self.accounts.borrow_mut() += 1;
            if let Some(reply) = self.account_replies.borrow_mut().pop_front() {
                return Ok(reply);
            }
            let n = *self.accounts.borrow();
            Ok(reply(
                &json!({"status":"ok","data":{"token":format!("guest{n}")}}),
            ))
        }
        fn contents(
            &self,
            code: &str,
            token: &str,
            _: &str,
            password: Option<&str>,
        ) -> io::Result<Response> {
            self.calls
                .borrow_mut()
                .push((code.into(), token.into(), password.map(Into::into)));
            self.contents
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| io::Error::other("empty"))
        }
        fn download(&self, _: &Url, _: &HeaderMap, _: HeaderValue) -> io::Result<Response> {
            self.downloads
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| io::Error::other("empty"))
        }
        fn pause(&self, wait: Duration) {
            self.waits.borrow_mut().push(wait);
        }
    }

    fn fake(contents: Vec<Response>) -> Fake {
        let api = Fake::default();
        api.contents.borrow_mut().extend(contents);
        api
    }

    #[test]
    fn import_keeps_identity_not_credentials() -> Result<(), Box<dyn std::error::Error>> {
        let api = fake(vec![reply(&folder(&json!({
            "id-1":{"type":"file","name":"a b.txt","link":"https://store1.gofile.io/download/web/id-1/a%20b.txt?token=secret"}
        })))]);
        let guest = Guest::new();
        let files = walk(
            &Context {
                api: &api,
                guest: &guest,
                password: None,
            },
            "Demo",
        )?;
        assert_eq!(files.len(), 1);
        let stored = &files[0].stored;
        assert_eq!(
            stored.as_str(),
            "https://gofile.io/d/Demo/file/id-1/a%20b.txt"
        );
        assert!(is_entry(stored)?);
        assert!(!is_share(stored));
        let plan =
            crate::direct::Direct.resolve(stored, &jd_form::cancel::CancelToken::default())?;
        assert_eq!(plan.filename.as_deref(), Some("a b.txt"));
        Ok(())
    }

    #[test]
    fn recursion_follows_subfolders_with_metadata_and_reuses_guest() -> Result<(), Error> {
        let api = fake(vec![
            reply(&folder(
                &json!({"a":file("a","top.bin"),"sub":{"type":"folder","code":"Sub","name":"Inner"},
                "loop":{"type":"folder","code":"Root"}}),
            )),
            reply(&folder(
                &json!({"b":file("b","deep.bin"),"back":{"type":"folder","code":"Root"}}),
            )),
        ]);
        let guest = Guest::new();
        let mut files = walk(
            &Context {
                api: &api,
                guest: &guest,
                password: None,
            },
            "Root",
        )?;
        files.sort_by(|a, b| a.stored.as_str().cmp(b.stored.as_str()));
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].folder, vec!["Root".to_owned()]);
        assert_eq!(
            files[1].stored.as_str(),
            "https://gofile.io/d/Sub/file/b/deep.bin"
        );
        assert_eq!(files[1].folder, vec!["Root".to_owned(), "Inner".to_owned()]);
        assert_eq!(files[1].size, Some(3));
        assert_eq!(
            files[1].md5.as_deref(),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert_eq!(*api.accounts.borrow(), 1);
        assert!(api.calls.borrow().iter().all(|c| c.1 == "guest1"));
        Ok(())
    }

    #[test]
    fn recursion_is_bounded() {
        let chain: Vec<Response> = (0..=MAX_DEPTH)
            .map(|i| {
                reply(&folder(
                    &json!({"n":{"type":"folder","code":format!("F{}", i + 1)}}),
                ))
            })
            .collect();
        let api = fake(chain);
        let guest = Guest::new();
        assert_eq!(
            walk(
                &Context {
                    api: &api,
                    guest: &guest,
                    password: None
                },
                "F0"
            ),
            Err(Error::Limit)
        );
    }

    #[test]
    fn expired_token_is_renewed_once() {
        let api = fake(vec![
            reply(&json!({"status":"error-token"})),
            reply(&folder(&json!({"a":file("a","x.bin")}))),
        ]);
        let guest = Guest::new();
        let ctx = Context {
            api: &api,
            guest: &guest,
            password: None,
        };
        assert!(ctx.contents("Demo").is_ok());
        assert_eq!(*api.accounts.borrow(), 2);
        let api = fake(vec![
            raw(401, "text/plain", "no"),
            raw(401, "text/plain", "no"),
        ]);
        let ctx = Context {
            api: &api,
            guest: &guest,
            password: None,
        };
        assert_eq!(ctx.contents("Demo").err(), Some(Error::Request));
    }

    #[test]
    fn transient_share_and_guest_failures_recover_without_retrying_restrictions() {
        for guest_busy in [true, false] {
            let api = fake(vec![
                reply(&folder(&json!({}))),
                reply(&json!({"status":"error-notPublic"})),
            ]);
            if guest_busy {
                api.account_replies
                    .borrow_mut()
                    .push_back(raw(429, "text/plain", ""));
            } else {
                api.contents
                    .borrow_mut()
                    .push_front(raw(503, "text/plain", ""));
            }
            let guest = Guest::new();
            let ctx = Context {
                api: &api,
                guest: &guest,
                password: None,
            };
            assert!(ctx.contents("Demo").is_ok());
            assert_eq!(ctx.contents("Demo").err(), Some(Error::Restricted));
            assert_eq!(api.waits.borrow().len(), 1);
        }
    }

    #[test]
    fn rate_limits_back_off_with_bounds() {
        let mut limited = raw(429, "text/plain", "");
        limited
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("7"));
        let api = fake(vec![
            limited,
            reply(&folder(&json!({"a":file("a","x.bin")}))),
        ]);
        let guest = Guest::new();
        assert!(
            Context {
                api: &api,
                guest: &guest,
                password: None
            }
            .contents("Demo")
            .is_ok()
        );
        assert_eq!(*api.waits.borrow(), vec![Duration::from_secs(7)]);
        let api = fake(
            (0..API_ATTEMPTS)
                .map(|_| reply(&json!({"status":"error-rateLimit"})))
                .collect(),
        );
        let result = Context {
            api: &api,
            guest: &guest,
            password: None,
        }
        .contents("Demo");
        assert_eq!(result.err(), Some(Error::RateLimited));
        assert_eq!(*api.waits.borrow(), vec![API_WAIT; 5]);
        assert!(api.contents.borrow().is_empty());
    }

    #[test]
    fn server_deadlines_beyond_the_in_request_cap_are_returned_not_shortened() {
        let limited = |secs: &'static str| {
            let mut response = raw(429, "text/plain", "");
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static(secs));
            response
        };
        let guest = Guest::new();
        let api = fake(vec![limited("600")]);
        let result = Context {
            api: &api,
            guest: &guest,
            password: None,
        }
        .contents("Demo");
        assert_eq!(
            result.err(),
            Some(Error::Throttled(Duration::from_mins(10)))
        );
        assert!(api.waits.borrow().is_empty());
        let api = fake((0..API_ATTEMPTS).map(|_| limited("3")).collect());
        let result = Context {
            api: &api,
            guest: &guest,
            password: None,
        }
        .contents("Demo");
        assert_eq!(result.err(), Some(Error::Throttled(Duration::from_secs(3))));
        assert_eq!(
            api.waits.borrow().len(),
            usize::try_from(API_ATTEMPTS - 1).unwrap_or(0)
        );
    }

    #[test]
    fn password_is_hashed_and_never_printed() {
        let password = Password::new("hunter2");
        assert_eq!(Password::new(""), None);
        assert_eq!(format!("{password:?}"), "Some(Password(..))");
        let api = fake(vec![
            reply(&json!({"status":"ok","data":{"passwordStatus":"passwordWrong"}})),
            reply(&folder(&json!({"a":file("a","x.bin")}))),
        ]);
        let guest = Guest::new();
        let ctx = Context {
            api: &api,
            guest: &guest,
            password: password.as_ref(),
        };
        assert_eq!(ctx.contents("Demo").err(), Some(Error::Password));
        assert!(ctx.contents("Demo").is_ok());
        let sent = api.calls.borrow()[0].2.clone().unwrap_or_default();
        assert_eq!(sent.len(), 64);
        assert!(!sent.contains("hunter2"));
    }

    #[test]
    fn stale_cdn_response_renews_link() -> Result<(), Box<dyn std::error::Error>> {
        let page = Url::parse("https://gofile.io/d/Demo/file/a/x.bin")?;
        let api = fake(vec![
            reply(&folder(&json!({"a":file("a","x.bin")}))),
            reply(&folder(&json!({"a":file("a","x.bin")}))),
        ]);
        let guest = Guest::new();
        let opened = File::open(&api, &guest, &page, None)?;
        api.downloads.borrow_mut().extend([
            raw(200, "text/html", "<html>"),
            raw(200, "application/octet-stream", "abc"),
        ]);
        let mut body = String::new();
        opened
            .fetch(&api, &guest, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut body)?;
        assert_eq!(body, "abc");
        assert_eq!(*api.accounts.borrow(), 2);
        api.downloads
            .borrow_mut()
            .extend([raw(403, "text/plain", ""), raw(403, "text/plain", "")]);
        api.contents
            .borrow_mut()
            .push_back(reply(&folder(&json!({"a":file("a","x.bin")}))));
        assert!(opened.fetch(&api, &guest, &HeaderMap::new()).is_err());
        Ok(())
    }

    #[test]
    fn single_file_requires_safe_name_and_download_host() {
        let mut item = json!({"type":"file","name":"safe.txt","link":"https://store1.gofile.io/download/web/1/safe.txt"});
        assert!(level("Demo", &item, &[]).is_ok());
        item["name"] = json!("../bad");
        assert_eq!(level("Demo", &item, &[]), Err(Error::Invalid));
        item["name"] = json!("safe.txt");
        for link in [
            "https://gofile.io.example.org/download/web/1",
            "http://store.gofile.io/download/1",
            "https://a@store.gofile.io/download/1",
            "https://store.gofile.io/other",
        ] {
            item["link"] = json!(link);
            assert_eq!(level("Demo", &item, &[]), Err(Error::Invalid));
        }
    }

    #[test]
    fn restricted_or_missing_shares_do_not_produce_files() {
        assert_eq!(
            data(reply(
                &json!({"status":"ok","data":{"passwordStatus":"passwordRequired"}})
            )),
            Err(Fault::Fatal(Error::Password))
        );
        assert_eq!(
            data(reply(&json!({"status":"ok","data":{"canAccess":false}}))),
            Err(Fault::Fatal(Error::Restricted))
        );
        assert_eq!(
            data(reply(&json!({"status":"error-notFound"}))),
            Err(Fault::Fatal(Error::Missing))
        );
        let api = fake(vec![reply(&folder(&json!({})))]);
        let guest = Guest::new();
        assert_eq!(
            walk(
                &Context {
                    api: &api,
                    guest: &guest,
                    password: None
                },
                "Demo"
            ),
            Err(Error::Empty)
        );
    }

    fn flagged_file(id: &str, name: &str, viruses: &Value) -> Value {
        let mut item = file(id, name);
        item["viruses"] = viruses.clone();
        item
    }

    #[test]
    fn flag_follows_java_viruses_list() {
        let missing = file("a", "x.bin");
        assert_eq!(flagged(&missing), Ok(false));
        assert_eq!(flagged(&flagged_file("a", "x.bin", &json!([]))), Ok(false));
        assert_eq!(
            flagged(&flagged_file("a", "x.bin", &json!([{"name": "synthetic"}]))),
            Ok(true)
        );
        assert_eq!(
            flagged(&flagged_file("a", "x.bin", &json!("yes"))),
            Err(Error::Invalid)
        );
    }

    #[test]
    fn partial_crawl_keeps_siblings_and_reports_failed_subfolder()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut root = folder(&json!({
            "a": file("a", "a.bin"),
            "s1": {"type":"folder","code":"SubOk","name":"Good"},
            "s2": {"type":"folder","code":"SubGone","name":"Gone"}
        }));
        root["data"]["name"] = json!("Pack");
        let ok = folder(&json!({"b": file("b", "b.bin")}));
        let gone = json!({"status":"error-notFound","data":{}});
        let api = fake(vec![reply(&root), reply(&ok), reply(&gone)]);
        let guest = Guest::new();
        let ctx = Context {
            api: &api,
            guest: &guest,
            password: None,
        };
        let crawl = walk_partial(&ctx, "Root")?;
        assert_eq!(crawl.entries.len(), 2);
        assert_eq!(crawl.entries[1].folder, ["Pack", "Good"]);
        assert_eq!(crawl.entries[0].name, "a.bin");
        assert_eq!(crawl.entries[0].size, Some(3));
        assert_eq!(
            crawl.failures,
            vec![(vec!["Pack".to_owned(), "Gone".to_owned()], Error::Missing)]
        );
        let api = fake(vec![reply(&root), reply(&ok), reply(&gone)]);
        let ctx = Context {
            api: &api,
            guest: &guest,
            password: None,
        };
        assert_eq!(walk(&ctx, "Root").err(), Some(Error::Missing));
        Ok(())
    }

    #[test]
    fn saved_listing_parses_offline_and_rejects_foreign_codes()
    -> Result<(), Box<dyn std::error::Error>> {
        let share = Url::parse("https://gofile.io/d/Root")?;
        let mut body = folder(&json!({
            "a": file("a", "a.bin"),
            "s": {"type":"folder","code":"Sub","name":"Inner"}
        }));
        body["data"]["code"] = json!("Root");
        body["data"]["name"] = json!("Pack");
        let saved = parse_listing(&share, &body.to_string())?;
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(
            saved.entries[0].md5.as_deref(),
            Some("0123456789abcdef0123456789abcdef")
        );
        assert_eq!(saved.subfolders[0].0.as_str(), "https://gofile.io/d/Sub");
        assert_eq!(saved.subfolders[0].1, ["Pack", "Inner"]);
        body["data"]["code"] = json!("Other");
        assert_eq!(
            parse_listing(&share, &body.to_string()).err(),
            Some(Error::Invalid)
        );
        let missing = json!({"status":"error-notFound","data":{}}).to_string();
        assert_eq!(parse_listing(&share, &missing).err(), Some(Error::Missing));
        assert_eq!(parse_listing(&share, "<html>").err(), Some(Error::Invalid));
        Ok(())
    }

    #[test]
    fn flagged_listing_is_collected_but_refused_before_media()
    -> Result<(), Box<dyn std::error::Error>> {
        let listing =
            folder(&json!({"a": flagged_file("a", "x.bin", &json!([{"name": "synthetic"}]))}));
        let api = fake(vec![reply(&listing), reply(&listing)]);
        let guest = Guest::new();
        let ctx = Context {
            api: &api,
            guest: &guest,
            password: None,
        };
        let files = walk(&ctx, "Demo")?;
        assert!(files[0].flagged);
        let page = Url::parse("https://gofile.io/d/Demo/file/a/x.bin")?;
        assert_eq!(
            File::open(&api, &guest, &page, None).err(),
            Some(Error::Flagged)
        );
        assert!(api.downloads.borrow().is_empty());
        Ok(())
    }

    #[test]
    fn clean_entry_flagged_on_renewal_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let page = Url::parse("https://gofile.io/d/Demo/file/a/x.bin")?;
        let api = fake(vec![
            reply(&folder(&json!({"a": file("a", "x.bin")}))),
            reply(&folder(
                &json!({"a": flagged_file("a", "x.bin", &json!([{"name": "synthetic"}]))}),
            )),
        ]);
        let guest = Guest::new();
        let opened = File::open(&api, &guest, &page, None)?;
        api.downloads.borrow_mut().extend([
            raw(403, "text/plain", ""),
            raw(200, "application/octet-stream", "abc"),
        ]);
        let error = opened
            .fetch(&api, &guest, &HeaderMap::new())
            .err()
            .and_then(io::Error::into_inner)
            .and_then(|e| e.downcast::<Error>().ok());
        assert_eq!(error.as_deref(), Some(&Error::Flagged));
        assert_eq!(api.downloads.borrow().len(), 1);
        Ok(())
    }

    fn named(name: &str, children: &Value) -> Value {
        json!({"status":"ok","data":{"type":"folder","canAccess":true,"name":name,"children":children}})
    }

    fn paths(api: &Fake, root: &str) -> Result<Vec<(String, String)>, Error> {
        let guest = Guest::new();
        let ctx = Context {
            api,
            guest: &guest,
            password: None,
        };
        let mut found: Vec<_> = walk(&ctx, root)?
            .into_iter()
            .map(|e| (e.stored.path().to_owned(), e.folder.join("/")))
            .collect();
        found.sort();
        Ok(found)
    }

    #[test]
    fn hierarchy_matches_java_crawler_paths() -> Result<(), Error> {
        let loose = fake(vec![reply(&named(
            "Loose",
            &json!({"l1": file("l1", "solo.bin")}),
        ))]);
        assert_eq!(
            paths(&loose, "Loose")?,
            [("/d/Loose/file/l1/solo.bin".to_owned(), String::new())]
        );
        let tree = fake(vec![
            reply(&named(
                "Album",
                &json!({"r1": file("r1", "a.bin"),
                "SubA": {"type":"folder","code":"SubA","name":"Disc 1"},
                "SubB": {"type":"folder","code":"SubB","name":"Disc 2"}}),
            )),
            reply(&named("Disc 1", &json!({"a1": file("a1", "track.bin")}))),
            reply(&named(
                "Disc 2",
                &json!({"b1": file("b1", "track.bin"),
                "Root": {"type":"folder","code":"Root","name":"Album"}}),
            )),
        ]);
        assert_eq!(
            paths(&tree, "Root")?,
            [
                ("/d/Root/file/r1/a.bin".to_owned(), "Album".to_owned()),
                (
                    "/d/SubA/file/a1/track.bin".to_owned(),
                    "Album/Disc 1".to_owned()
                ),
                (
                    "/d/SubB/file/b1/track.bin".to_owned(),
                    "Album/Disc 2".to_owned()
                ),
            ]
        );
        let nested = fake(vec![
            reply(&named(
                "Single",
                &json!({"Inner": {"type":"folder","code":"Inner","name":"Inner"}}),
            )),
            reply(&named("Inner", &json!({"i1": file("i1", "x.bin")}))),
        ]);
        assert_eq!(
            paths(&nested, "Single")?,
            [(
                "/d/Inner/file/i1/x.bin".to_owned(),
                "Single/Inner".to_owned()
            )]
        );
        let unsafe_name = fake(vec![reply(&named(
            "../up",
            &json!({
            "a": file("a", "one.bin"), "b": file("b", "two.bin")}),
        ))]);
        assert!(
            paths(&unsafe_name, "Code")?
                .iter()
                .all(|(_, f)| f == "Code")
        );
        Ok(())
    }

    fn moved(location: &str) -> Response {
        let mut response = raw(302, "text/plain", "");
        if let Ok(v) = HeaderValue::from_str(location) {
            response.headers_mut().insert(header::LOCATION, v);
        }
        response
    }

    #[test]
    fn media_redirects_stay_on_gofile_download_hosts() -> Result<(), Box<dyn std::error::Error>> {
        let page = Url::parse("https://gofile.io/d/Demo/file/a/x.bin")?;
        let api = fake(vec![reply(&folder(&json!({"a":file("a","x.bin")})))]);
        let guest = Guest::new();
        let opened = File::open(&api, &guest, &page, None)?;
        api.downloads.borrow_mut().extend([
            moved("https://store9.gofile.io/download/web/a/x.bin"),
            raw(200, "application/octet-stream", "abc"),
        ]);
        let mut body = String::new();
        opened
            .fetch(&api, &guest, &HeaderMap::new())?
            .into_body()
            .read_to_string(&mut body)?;
        assert_eq!(body, "abc");
        let from = Url::parse("https://store1.gofile.io/download/web/a/x.bin")?;
        for location in [
            "https://evil.test/download/web/a/x.bin",
            "http://store9.gofile.io/download/web/a/x.bin",
            "https://store9.gofile.io/d/Demo",
            "https://gofile.io.evil.test/download/x",
        ] {
            assert_eq!(redirected(&from, &moved(location)), None, "{location}");
        }
        Ok(())
    }

    #[test]
    fn media_rate_limit_is_returned_once_to_the_queue_policy()
    -> Result<(), Box<dyn std::error::Error>> {
        let page = Url::parse("https://gofile.io/d/Demo/file/a/x.bin")?;
        let api = fake(vec![reply(&folder(&json!({"a":file("a","x.bin")})))]);
        let guest = Guest::new();
        let opened = File::open(&api, &guest, &page, None)?;
        api.downloads.borrow_mut().extend([
            raw(429, "text/plain", ""),
            raw(200, "application/octet-stream", "abc"),
        ]);
        let first = opened.fetch(&api, &guest, &HeaderMap::new())?;
        assert_eq!(first.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(api.waits.borrow().is_empty());
        assert_eq!(api.downloads.borrow().len(), 1);
        Ok(())
    }

    #[test]
    fn direct_link_is_a_fallback_under_the_same_restrictions() {
        let mut item = file("a", "x.bin");
        item["link"] = json!("");
        item["directLink"] = json!("https://store3.gofile.io/download/direct/a/x.bin");
        assert_eq!(
            download_link(&item).map(|u| u.host_str().map(str::to_owned)),
            Ok(Some("store3.gofile.io".to_owned()))
        );
        item["directLink"] = json!("https://evil.test/download/direct/a/x.bin");
        assert_eq!(download_link(&item), Err(Error::Invalid));
        let primary = file("a", "x.bin");
        assert!(download_link(&primary).is_ok());
    }
}
