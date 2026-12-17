use crate::{
    grab::{self, Error},
    probe::Response,
    publish::validate_name,
    transport::Client,
};
use http::{HeaderMap, StatusCode, header};
use percent_encoding::percent_decode_str;
use reqwest::Url;
use serde_json::Value;
use std::{fmt, io::Read};

const MAINTENANCE: [&str; 4] = [
    "maintenance-vid.mp4",
    "maintenance-kek-bunkr.webm",
    "maintenance.mp4",
    "maint.mp4",
];
const MARGIN: u64 = 300;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Html,
    Json,
    Text,
    Maintenance,
    Disabled,
    Expired,
    Mismatch,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Html => "Bunkr CDN returned an HTML page instead of media",
            Self::Json => "Bunkr CDN returned a JSON error instead of media",
            Self::Text => "Bunkr CDN returned text instead of media",
            Self::Maintenance => "Bunkr media temporarily unavailable due to server maintenance",
            Self::Disabled => "Bunkr download temporarily disabled by the server",
            Self::Expired => "Bunkr signed link expired",
            Self::Mismatch => "Bunkr link renewal resolved a different file",
        })
    }
}

impl std::error::Error for Failure {}

fn media_type(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::CONTENT_TYPE)
        .map(|v| String::from_utf8_lossy(v.as_bytes()).to_ascii_lowercase())
}

fn page_failure(text: &str, fallback: Failure) -> Failure {
    let text = text.to_ascii_lowercase();
    if text.contains("down_disabled") {
        Failure::Disabled
    } else if text.contains("under maintenance") || text.contains("ongoing server maintenance") {
        Failure::Maintenance
    } else {
        fallback
    }
}

fn json_failure(bytes: &[u8]) -> Failure {
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    if text.contains("maintenance") {
        Failure::Maintenance
    } else {
        Failure::Json
    }
}

#[must_use]
pub fn wait(status: http::StatusCode) -> Option<u64> {
    match status.as_u16() {
        403 => Some(600),
        416 => Some(30),
        429 | 502 => Some(60),
        503 => Some(120),
        _ => None,
    }
}

pub fn check(mut response: Response) -> Result<Response, Failure> {
    if !response.status().is_success() {
        if let Some(secs) = wait(response.status())
            && !response.headers().contains_key(header::RETRY_AFTER)
        {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, http::HeaderValue::from(secs));
        }
        return Ok(response);
    }
    let kind = media_type(response.headers()).unwrap_or_default();
    let failure = if kind.contains("html") {
        Failure::Html
    } else if kind.contains("json") {
        Failure::Json
    } else if kind.starts_with("text/") || kind.contains("xml") {
        Failure::Text
    } else {
        return Ok(response);
    };
    let mut bytes = Vec::new();
    let _ = response.into_body().take(65536).read_to_end(&mut bytes);
    match failure {
        Failure::Html | Failure::Text => {
            Err(page_failure(&String::from_utf8_lossy(&bytes), failure))
        }
        _ => Err(json_failure(&bytes)),
    }
}

#[must_use]
pub fn name(url: &Url) -> Option<String> {
    let safe = |s: &str| !s.starts_with(['.', '-']) && !s.contains('%') && validate_name(s).is_ok();
    let mut values = url.query_pairs().filter(|(k, _)| k == "n");
    let signed = values
        .next()
        .filter(|_| values.next().is_none())
        .map(|(_, v)| v.into_owned())
        .filter(|s| safe(s));
    signed.or_else(|| {
        let leaf = url.path_segments()?.next_back()?;
        let leaf = percent_decode_str(leaf).decode_utf8().ok()?;
        (grab::media_path(url) && safe(&leaf)).then(|| leaf.into_owned())
    })
}

#[must_use]
pub fn same_file(old: &Url, new: &Url) -> bool {
    old.path() == new.path() || name(old).is_some_and(|n| name(new).as_deref() == Some(&n))
}

#[must_use]
pub fn expiry(url: &Url) -> Option<u64> {
    let mut values = url.query_pairs().filter(|(k, _)| k == "ex");
    let value = values.next()?.1.parse().ok();
    values.next().is_none().then_some(value).flatten()
}

#[must_use]
pub fn stale(url: &Url, now: u64) -> bool {
    expiry(url).is_some_and(|ex| ex <= now.saturating_add(MARGIN))
}

#[must_use]
pub fn maintenance(url: &Url) -> bool {
    url.path_segments()
        .and_then(Iterator::last)
        .is_some_and(|leaf| MAINTENANCE.iter().any(|m| leaf.eq_ignore_ascii_case(m)))
}

pub struct File {
    media: Url,
    name: String,
    path: String,
}

fn cdn(origin: &str) -> bool {
    origin
        .strip_prefix("https://")
        .and_then(|s| s.strip_suffix(".cdn.cr"))
        .is_some_and(|label| {
            label.starts_with('c')
                && label.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub(crate) fn referer<'a>(page: &'a Url, media: &Url) -> Option<&'a str> {
    (grab::is_file_page(page)
        && (grab::media_url(media)
            || (cdn(&media.origin().ascii_serialization())
                && media.path().starts_with("/storage/")
                && grab::media_path(media))))
    .then_some(page.as_str())
}

fn button(input: &str, base: &Url) -> Result<u64, Error> {
    if !grab::is_intermediate(base) {
        return Err(Error::InvalidIntermediate);
    }
    let html = grab::bunkr_html(input, base)?;
    let mut buttons = html
        .tree
        .nodes()
        .filter_map(scraper::ElementRef::wrap)
        .filter(|node| node.attr("id") == Some("download-btn"));
    let id = buttons
        .next()
        .and_then(|node| node.attr("data-id"))
        .ok_or(Error::DynamicOnly)?;
    if buttons.next().is_some() || base.path().strip_prefix("/file/") != Some(id) {
        return Err(Error::InvalidIntermediate);
    }
    id.parse().map_err(|_| Error::InvalidIntermediate)
}

fn json(response: std::io::Result<Response>) -> Result<Value, Error> {
    let response = response.map_err(|_| Error::Service)?;
    if response.status() != StatusCode::OK
        || media_type(response.headers()).is_some_and(|kind| !kind.contains("json"))
    {
        return Err(Error::Service);
    }
    let mut bytes = Vec::new();
    response
        .into_body()
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Service)?;
    if bytes.len() > 65536 {
        return Err(Error::Service);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Service)?;
    if !value.is_object()
        || value.get("error").is_some_and(|e| !e.is_null())
        || value.get("success") == Some(&Value::Bool(false))
        || value.get("status") == Some(&Value::Bool(false))
    {
        return Err(Error::Service);
    }
    Ok(value)
}

impl File {
    pub fn resolve(input: &str, base: &Url) -> Result<Self, Error> {
        let client = Client::new().map_err(|_| Error::Service)?;
        Self::resolve_with(input, base, |id| client.bunkr_metadata(id))
    }

    pub fn resolve_with(
        input: &str,
        base: &Url,
        metadata: impl FnOnce(u64) -> std::io::Result<Response>,
    ) -> Result<Self, Error> {
        let id = button(input, base)?;
        Self::parse(&json(metadata(id))?)
    }

    fn parse(data: &Value) -> Result<Self, Error> {
        let origin = data["mediafiles"].as_str().ok_or(Error::Service)?;
        if !cdn(origin) {
            return Err(Error::NoMedia);
        }
        let raw = data["path"].as_str().ok_or(Error::Service)?;
        let path = percent_decode_str(raw)
            .decode_utf8()
            .map_err(|_| Error::NoMedia)?
            .into_owned();
        if raw.len() > 4096
            || !path.starts_with("/storage/")
            || path.contains(['?', '#', '\\', '%'])
            || path.chars().any(char::is_control)
            || path
                .split('/')
                .skip(1)
                .any(|s| matches!(s, "" | "." | ".."))
        {
            return Err(Error::NoMedia);
        }
        let mut media = Url::parse(origin).map_err(|_| Error::NoMedia)?;
        media.set_path(&path);
        if !grab::media_path(&media) || maintenance(&media) {
            return Err(Error::NoMedia);
        }
        let leaf = path.rsplit('/').next().ok_or(Error::NoMedia)?;
        let safe =
            |s: &&str| !s.starts_with(['.', '-']) && !s.contains('%') && validate_name(s).is_ok();
        let name = data["original"]
            .as_str()
            .filter(safe)
            .filter(|name| {
                name.rsplit('.').next().is_some_and(|ext| {
                    name.contains('.')
                        && leaf
                            .rsplit('.')
                            .next()
                            .is_some_and(|x| x.eq_ignore_ascii_case(ext))
                })
            })
            .or_else(|| Some(leaf).filter(safe))
            .ok_or(Error::NoMedia)?
            .to_owned();
        Ok(Self { media, name, path })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn sign(&self) -> Result<Url, Error> {
        let mut endpoint =
            Url::parse("https://glb-apisign.cdn.cr/sign").map_err(|_| Error::Service)?;
        endpoint.query_pairs_mut().append_pair("path", &self.path);
        let client = Client::new().map_err(|_| Error::Service)?;
        self.sign_with(|| client.get(endpoint.as_str(), &HeaderMap::new()))
    }

    pub fn sign_with(
        &self,
        send: impl FnOnce() -> std::io::Result<Response>,
    ) -> Result<Url, Error> {
        self.signed(&json(send())?)
    }

    #[must_use]
    pub fn media(&self) -> &Url {
        &self.media
    }

    fn signed(&self, reply: &Value) -> Result<Url, Error> {
        let token = reply["token"]
            .as_str()
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 1024
                    && !s.chars().any(|c| c.is_control() || c.is_whitespace())
            })
            .ok_or(Error::Service)?;
        let expiry = match &reply["ex"] {
            Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
                s.parse().ok()
            }
            other => other.as_u64(),
        }
        .filter(|n| *n > 0)
        .ok_or(Error::Service)?;
        let mut url = self.media.clone();
        url.query_pairs_mut()
            .append_pair("n", &self.name)
            .append_pair("token", token)
            .append_pair("ex", &expiry.to_string());
        if url.as_str().len() > 8192 {
            return Err(Error::Service);
        }
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scoped_media_referer() {
        let page = Url::parse("https://bunkr.cr/f/demo").unwrap();
        let media = Url::parse("https://c7.cdn.cr/storage/x/clip.mp4?token=demo").unwrap();
        assert_eq!(referer(&page, &media), Some(page.as_str()));
        assert_eq!(referer(&media, &page), None);
        for other in [
            "https://c7.cdn.cr.example/storage/x/clip.mp4",
            "https://c7.cdn.cr/api",
            "http://c7.cdn.cr/storage/x/clip.mp4",
        ] {
            assert_eq!(referer(&page, &Url::parse(other).unwrap()), None);
        }
    }

    fn metadata() -> Value {
        json!({"mediafiles":"https://c1na-b.cdn.cr", "path":"/storage/demo/a%20b.mp4", "original":"A & B.mp4"})
    }

    #[test]
    fn button_matches_only_its_intermediate_page() {
        let base = Url::parse("https://dl.bunkr.cr/file/45").unwrap();
        let html = "<a id=download-btn data-id=45>Download</a>";
        assert_eq!(button(html, &base), Ok(45));
        assert_eq!(
            button(&html.repeat(2), &base),
            Err(Error::InvalidIntermediate)
        );
        assert_eq!(
            button(&html.replace("45", "46"), &base),
            Err(Error::InvalidIntermediate)
        );
        assert_eq!(button("<script></script>", &base), Err(Error::DynamicOnly));
    }

    #[test]
    fn signs_without_mutating_metadata() {
        let file = File::parse(&metadata()).unwrap();
        assert_eq!(file.name(), "A & B.mp4");
        assert_eq!(file.path, "/storage/demo/a b.mp4");
        let url = file.signed(&json!({"token":"demo+=&", "ex":123})).unwrap();
        assert_eq!(
            url.as_str(),
            "https://c1na-b.cdn.cr/storage/demo/a%20b.mp4?n=A+%26+B.mp4&token=demo%2B%3D%26&ex=123"
        );
        assert!(file.media.query().is_none());
        assert!(file.signed(&json!({"token":"", "ex":123})).is_err());
        assert!(file.signed(&json!({"token":"demo"})).is_err());
    }

    #[test]
    fn rejects_untrusted_origins_paths_and_unsafe_names() {
        for origin in [
            "https://c1.cdn.cr.example",
            "https://c1@localhost.cdn.cr",
            "https://localhost",
            "http://c1.cdn.cr",
            "https://c1.cdn.cr:8443",
        ] {
            let mut data = metadata();
            data["mediafiles"] = json!(origin);
            assert!(File::parse(&data).is_err());
        }
        for path in [
            "/storage/%2e%2e/a.mp4",
            "//other/a.mp4",
            "/storage/a.html",
            "/storage/a.mp4?x",
            "/storage/%252e/a.mp4",
        ] {
            let mut data = metadata();
            data["path"] = json!(path);
            assert!(File::parse(&data).is_err());
        }
        for name in ["../x.mp4", "a.exe", ".hidden.mp4"] {
            let mut data = metadata();
            data["original"] = json!(name);
            assert_eq!(File::parse(&data).unwrap().name(), "a b.mp4");
        }
    }

    #[test]
    fn status_waits_follow_java_handle_responsecode_errors() {
        for (status, secs) in [
            (403, Some(600)),
            (416, Some(30)),
            (429, Some(60)),
            (502, Some(60)),
            (503, Some(120)),
            (404, None),
            (500, None),
        ] {
            assert_eq!(
                wait(StatusCode::from_u16(status).unwrap_or(StatusCode::OK)),
                secs,
                "{status}"
            );
        }
        let mut busy =
            crate::probe::Response::new(Box::new(std::io::empty()) as crate::probe::Body);
        *busy.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        let checked = check(busy)
            .map_err(|_| ())
            .map(|r| r.headers().get(header::RETRY_AFTER).cloned());
        assert_eq!(checked, Ok(Some(http::HeaderValue::from(120u64))));
        let mut hinted =
            crate::probe::Response::new(Box::new(std::io::empty()) as crate::probe::Body);
        *hinted.status_mut() = StatusCode::TOO_MANY_REQUESTS;
        hinted
            .headers_mut()
            .insert(header::RETRY_AFTER, http::HeaderValue::from(5u64));
        let checked = check(hinted)
            .map_err(|_| ())
            .map(|r| r.headers().get(header::RETRY_AFTER).cloned());
        assert_eq!(checked, Ok(Some(http::HeaderValue::from(5u64))));
    }
}
