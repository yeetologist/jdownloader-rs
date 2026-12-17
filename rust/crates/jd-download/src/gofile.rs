use crate::{probe::Response, publish::validate_name, transport::Client};
use http::{HeaderMap, HeaderValue, header};
use reqwest::Url;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read},
    time::SystemTime,
};

pub(crate) const UA: &str = "JDownloader<->Gofile";
const LIMIT: u64 = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Restricted,
    Empty,
    Missing,
    Request,
    Page,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Invalid => "Invalid or oversized GoFile response",
            Self::Restricted => "GoFile requires a password or account",
            Self::Empty => "No downloadable files in this GoFile folder",
            Self::Missing => "GoFile file or folder unavailable",
            Self::Request => "GoFile request failed",
            Self::Page => "Use grab https://gofile.io/d/CODE before queueing",
        })
    }
}
impl std::error::Error for Error {}

fn identifier(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn path(url: &Url) -> Option<&str> {
    (url.scheme() == "https"
        && url.host_str() == Some("gofile.io")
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

pub fn is_entry(url: &Url) -> Result<bool, Error> {
    if url.host_str() != Some("gofile.io") {
        return Ok(false);
    }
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
            Ok(true)
        }
        _ => Err(Error::Page),
    }
}

fn data(response: Response) -> Result<Value, Error> {
    if !response.status().is_success() {
        return Err(Error::Request);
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
    let mut result: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
    match result["status"].as_str() {
        Some("ok") => (),
        Some("error-notFound") => return Err(Error::Missing),
        Some(
            "error-notPremium"
            | "error-notPublic"
            | "error-passwordRequired"
            | "error-premiumRequired",
        ) => {
            return Err(Error::Restricted);
        }
        _ => return Err(Error::Request),
    }
    let data = result.get_mut("data").ok_or(Error::Invalid)?.take();
    if matches!(
        data["passwordStatus"].as_str(),
        Some("passwordRequired" | "passwordWrong")
    ) || data["canAccess"] == false
    {
        return Err(Error::Restricted);
    }
    Ok(data)
}

fn contents(code: &str) -> Result<(Value, HeaderValue), Error> {
    if !identifier(code) {
        return Err(Error::Page);
    }
    let client = Client::new().map_err(|_| Error::Request)?;
    let guest = data(client.gofile_account().map_err(|_| Error::Request)?)?;
    let token = guest["token"]
        .as_str()
        .filter(|t| identifier(t))
        .ok_or(Error::Invalid)?;
    let block = SystemTime::UNIX_EPOCH
        .elapsed()
        .map_err(|_| Error::Request)?
        .as_secs()
        / 14400;
    let payload = format!("{UA}::::{token}::{block}::9844d94d963d30");
    let website =
        crate::integrity::Digest::from(<[u8; 32]>::from(Sha256::digest(payload.as_bytes())))
            .to_string();
    let result = data(
        client
            .gofile_contents(code, token, &website)
            .map_err(|_| Error::Request)?,
    )?;
    let mut cookie =
        HeaderValue::from_str(&format!("accountToken={token}")).map_err(|_| Error::Invalid)?;
    cookie.set_sensitive(true);
    Ok((result, cookie))
}

fn entries(code: &str, data: &Value) -> Result<Vec<(Url, Url)>, Error> {
    let mut files = Vec::new();
    let mut add = |id: &str, item: &Value| -> Result<(), Error> {
        if item["type"] != "file" {
            return Ok(());
        }
        let name = item["name"].as_str().ok_or(Error::Invalid)?;
        if !identifier(id)
            || name.starts_with(['.', '-'])
            || name.contains(['%', '\u{2028}', '\u{2029}'])
            || validate_name(name).is_err()
        {
            return Err(Error::Invalid);
        }
        let link =
            Url::parse(item["link"].as_str().ok_or(Error::Invalid)?).map_err(|_| Error::Invalid)?;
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
        let mut stored = Url::parse("https://gofile.io/d/").map_err(|_| Error::Invalid)?;
        stored
            .path_segments_mut()
            .map_err(|()| Error::Invalid)?
            .pop_if_empty()
            .extend([code, "file", id, name]);
        files.push((stored, link));
        Ok(())
    };
    match data["type"].as_str() {
        Some("file") => add(data["id"].as_str().unwrap_or(code), data)?,
        Some("folder") => {
            for (id, item) in data["children"].as_object().ok_or(Error::Invalid)? {
                add(id, item)?;
            }
        }
        _ => return Err(Error::Invalid),
    }
    if files.is_empty() {
        return Err(Error::Empty);
    }
    Ok(files)
}

pub fn collect(url: &Url) -> Result<Vec<Url>, Error> {
    if !is_share(url) {
        return Err(Error::Page);
    }
    let code = path(url).ok_or(Error::Page)?.trim_end_matches('/');
    let (data, _) = contents(code)?;
    Ok(entries(code, &data)?
        .into_iter()
        .map(|(stored, _)| stored)
        .collect())
}

#[derive(Clone)]
pub struct File {
    link: Url,
    cookie: HeaderValue,
}

impl File {
    pub fn resolve(url: &Url) -> Result<Self, Error> {
        if !is_entry(url)? {
            return Err(Error::Page);
        }
        let (code, _) = path(url)
            .and_then(|p| p.split_once('/'))
            .ok_or(Error::Page)?;
        let (data, cookie) = contents(code)?;
        let (_, link) = entries(code, &data)?
            .into_iter()
            .find(|(stored, _)| stored == url)
            .ok_or(Error::Missing)?;
        Ok(Self { link, cookie })
    }

    pub fn get(&self, client: &Client, headers: &HeaderMap) -> io::Result<Response> {
        let response = client.get_scoped(self.link.as_str(), headers, Some(self.cookie.clone()))?;
        if response.status().is_redirection()
            || (response.status().is_success()
                && !response.headers().contains_key(header::CONTENT_DISPOSITION)
                && response
                    .headers()
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| {
                        v.starts_with("text/html") || v.starts_with("application/json")
                    }))
        {
            return Err(io::Error::other(Error::Request));
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::Plugin;
    use serde_json::json;

    fn reply(body: &Value) -> Response {
        Response::new(Box::new(io::Cursor::new(body.to_string())))
    }

    #[test]
    fn import_keeps_identity_not_credentials() -> Result<(), Box<dyn std::error::Error>> {
        let folder = data(reply(
            &json!({"status":"ok","data":{"type":"folder","canAccess":true,"children":{
                "id-1":{"type":"file","name":"a b.txt","link":"https://store1.gofile.io/download/web/id-1/a%20b.txt?token=secret"},
                "id-2":{"type":"folder","code":"nested"}
            }}}),
        ))?;
        let files = entries("Demo", &folder)?;
        assert_eq!(files.len(), 1);
        let stored = &files[0].0;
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
    fn single_file_requires_safe_name_and_download_host() {
        let mut item = json!({"type":"file","name":"safe.txt","link":"https://store1.gofile.io/download/web/1/safe.txt"});
        assert!(entries("Demo", &item).is_ok());
        item["name"] = json!("../bad");
        assert_eq!(entries("Demo", &item), Err(Error::Invalid));
        item["name"] = json!("safe.txt");
        for link in [
            "https://gofile.io.example.org/download/web/1",
            "http://store.gofile.io/download/1",
            "https://a@store.gofile.io/download/1",
            "https://store.gofile.io/other",
        ] {
            item["link"] = json!(link);
            assert_eq!(entries("Demo", &item), Err(Error::Invalid));
        }
    }

    #[test]
    fn restricted_or_missing_shares_do_not_produce_files() {
        for flags in [
            json!({"passwordStatus":"passwordRequired"}),
            json!({"canAccess":false}),
        ] {
            assert_eq!(
                data(reply(&json!({"status":"ok","data":flags}))),
                Err(Error::Restricted)
            );
        }
        assert_eq!(
            data(reply(&json!({"status":"error-notFound"}))),
            Err(Error::Missing)
        );
        assert_eq!(
            entries("Demo", &json!({"type":"folder","children":{}})),
            Err(Error::Empty)
        );
    }
}
