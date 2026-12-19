use super::{Config, Error};
use crate::{probe::Response, transport::Client};
use http::{HeaderMap, HeaderValue, StatusCode};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::{sync::OnceLock, time::Duration};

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
        let scheme_ok = url.scheme() == "https";
        let host_ok = if allow_media {
            self.config.media_host(host)
        } else {
            self.config.api_host(host)
        };
        if !scheme_ok
            || !host_ok
            || url.port().is_some()
            || url.password().is_some()
            || !url.username().is_empty()
        {
            return Err(std::io::Error::other("Turbobit URL rejected"));
        }
        Ok(match self.loopback {
            Some(port) => {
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
    crate::providers::api_response::read_text(
        response,
        Error::Invalid,
        Error::Request,
        Error::RateLimited,
    )
}
