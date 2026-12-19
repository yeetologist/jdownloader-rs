use super::{Config, Error};
use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{io::Read, sync::OnceLock, time::Duration};

const LIMIT: u64 = 4 << 20;
const V2_COOKIE: &str = "JD=1; set_user_lang_change=en; user_lang=en; site_version=2";

pub(crate) trait Api: Send + Sync {
    fn get_xhr(&self, url: &Url) -> std::io::Result<Response>;
    fn post_json(
        &self,
        url: &Url,
        body: String,
        referer: Option<&str>,
    ) -> std::io::Result<Response>;
    fn download(&self, url: &Url, headers: &HeaderMap) -> std::io::Result<Response>;
    fn pause(&self, wait: Duration, cancel: &CancelToken) -> bool {
        let mut left = wait;
        while !left.is_zero() {
            if cancel.is_cancelled() {
                return false;
            }
            let step = left.min(Duration::from_millis(100));
            std::thread::sleep(step);
            left = left.saturating_sub(step);
        }
        !cancel.is_cancelled()
    }
}

#[derive(Clone)]
pub(crate) struct Net {
    client: Client,
    config: &'static Config,
    loopback: Option<u16>,
}

fn loopback(var: &'static str) -> Option<u16> {
    if var == super::LOOPBACK_VAR {
        static PORT: OnceLock<Option<u16>> = OnceLock::new();
        return *PORT.get_or_init(|| parse_port(var));
    }
    parse_port(var)
}

fn parse_port(var: &str) -> Option<u16> {
    std::env::var(var)
        .ok()
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|p| *p != 0)
}

impl Net {
    pub(crate) fn new(config: &'static Config) -> Result<Self, Error> {
        Ok(Self::with_client(
            Client::new().map_err(|_| Error::Request)?,
            config,
        ))
    }

    pub(crate) fn with_client(client: Client, config: &'static Config) -> Self {
        Self {
            client,
            config,
            loopback: loopback(config.loopback_var),
        }
    }

    fn target(&self, url: &Url, allow_media: bool) -> std::io::Result<String> {
        let host = url.host_str().unwrap_or_default();
        let scheme_ok = url.scheme() == "https"
            || (self.loopback.is_some() && url.scheme() == "http" && host == "127.0.0.1");
        let host_ok = if allow_media {
            self.config.media_host(host) || (self.loopback.is_some() && host == "127.0.0.1")
        } else {
            self.config.api_host(host)
        };
        if !scheme_ok
            || !host_ok
            || (self.loopback.is_none() && url.port().is_some())
            || !url.username().is_empty()
        {
            return Err(std::io::Error::other("Turbobit URL rejected"));
        }
        Ok(match self.loopback {
            Some(port) if host != "127.0.0.1" => {
                let mut local = format!("http://127.0.0.1:{port}{}", url.path());
                if let Some(q) = url.query() {
                    local.push('?');
                    local.push_str(q);
                }
                local
            }
            _ => url.as_str().to_owned(),
        })
    }
}

impl Api for Net {
    fn get_xhr(&self, url: &Url) -> std::io::Result<Response> {
        let target = self.target(url, false)?;
        let cookie = HeaderValue::from_static(V2_COOKIE);
        self.client.get_xhr(
            &target,
            Some(cookie),
            Some("application/json, text/plain, */*"),
        )
    }

    fn post_json(
        &self,
        url: &Url,
        body: String,
        referer: Option<&str>,
    ) -> std::io::Result<Response> {
        let target = self.target(url, false)?;
        let cookie = HeaderValue::from_static(V2_COOKIE);
        self.client.post_json_as(
            &target,
            body,
            Some(cookie),
            referer,
            Some("application/json, text/plain, */*"),
        )
    }

    fn download(&self, url: &Url, headers: &HeaderMap) -> std::io::Result<Response> {
        let target = self.target(url, true)?;
        self.client.get_as(&target, headers, None, None, None)
    }
}

pub(crate) fn read_text(response: Response) -> Result<(StatusCode, HeaderMap, String), Error> {
    let (parts, body) = response.into_parts();
    let mut raw = Vec::new();
    body.take(LIMIT + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Error::Request)?;
    if raw.len() as u64 > LIMIT {
        return Err(Error::Invalid);
    }
    let text = String::from_utf8(raw).map_err(|_| Error::Invalid)?;
    Ok((parts.status, parts.headers, text))
}

pub(crate) fn retry_after(headers: &HeaderMap, default_secs: u64) -> u64 {
    headers
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|s| *s > 0)
        .unwrap_or(default_secs)
}

pub(crate) fn looks_like_html_or_text(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_ascii_lowercase)
        .is_some_and(|ct| {
            ct.contains("text/html") || ct.contains("text/plain") || ct.contains("application/json")
        })
}
