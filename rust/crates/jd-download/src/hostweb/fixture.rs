use super::Api;
use crate::probe::Response;
use http::{HeaderMap, HeaderValue, header};
use reqwest::Url;
use std::{
    collections::HashMap,
    io::{self, Cursor},
    path::PathBuf,
    sync::Mutex,
};

pub(crate) fn media_bytes(len: usize) -> Vec<u8> {
    (0..len)
        .map(|k| u8::try_from((k * 31 + 7) % 251).unwrap_or(0))
        .collect()
}

pub(crate) struct Fixture {
    routes: Vec<Vec<String>>,
    dir: PathBuf,
    pub(crate) log: Mutex<Vec<String>>,
}

impl Fixture {
    pub(crate) fn new(dir: PathBuf) -> Self {
        let text = std::fs::read_to_string(dir.join("routes.txt")).unwrap();
        let routes = text
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .map(|l| l.split_whitespace().map(str::to_owned).collect())
            .collect();
        Self {
            routes,
            dir,
            log: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn serve(
        &self,
        method: &str,
        url: &Url,
        body: Option<&str>,
        headers: &HeaderMap,
        cookie: Option<&HeaderValue>,
    ) -> Response {
        let mut params: HashMap<String, String> = url.query_pairs().into_owned().collect();
        if let Some(body) = body {
            params.extend(url::form_urlencoded::parse(body.as_bytes()).into_owned());
        }
        let cookies: HashMap<String, String> = cookie
            .and_then(|c| c.to_str().ok())
            .map(|c| {
                c.split(';')
                    .filter_map(|p| p.trim().split_once('='))
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        self.log.lock().unwrap().push(format!(
            "{method} {}{}",
            url.host_str().unwrap_or(""),
            url.path()
        ));
        'routes: for r in &self.routes {
            if r[0] != method || r[1] != url.path() {
                continue;
            }
            let arrow = r.iter().position(|t| t == "->").unwrap();
            for cond in &r[2..arrow] {
                let (kind, kv) = cond.split_once(':').unwrap();
                let (k, v) = kv.split_once('=').unwrap();
                let src = if kind == "q" { &params } else { &cookies };
                if src.get(k).map(String::as_str) != Some(v) {
                    continue 'routes;
                }
            }
            let status: u16 = r[arrow + 1].parse().unwrap();
            let mut builder = http::Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, r[arrow + 2].as_str());
            for extra in &r[arrow + 4..] {
                if let Some(c) = extra.strip_prefix("set-cookie:") {
                    builder = builder.header(header::SET_COOKIE, format!("{c}; path=/"));
                }
            }
            let target = &r[arrow + 3];
            let bytes = if let Some(loc) = target.strip_prefix("redirect:") {
                builder = builder.header(header::LOCATION, loc);
                Vec::new()
            } else if let Some(len) = target.strip_prefix("media:") {
                let all = media_bytes(len.parse().unwrap());
                match headers
                    .get(header::RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("bytes="))
                {
                    Some(range) => {
                        let (s, e) = range.split_once('-').unwrap();
                        let start: usize = s.parse().unwrap();
                        let end = e
                            .parse::<usize>()
                            .unwrap_or(all.len() - 1)
                            .min(all.len() - 1);
                        builder = builder.status(206).header(
                            header::CONTENT_RANGE,
                            format!("bytes {start}-{end}/{}", all.len()),
                        );
                        all[start..=end].to_vec()
                    }
                    None => all,
                }
            } else {
                std::fs::read(self.dir.join(target)).unwrap()
            };
            let body: Box<dyn io::Read + Send> = Box::new(Cursor::new(bytes));
            return builder.body(body).unwrap();
        }
        http::Response::builder()
            .status(404)
            .body(Box::new(Cursor::new(Vec::new())) as Box<dyn io::Read + Send>)
            .unwrap()
    }
}

impl Api for Fixture {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        Ok(self.serve("GET", url, None, headers, cookie.as_ref()))
    }

    fn post(
        &self,
        url: &Url,
        headers: &HeaderMap,
        body: String,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        Ok(self.serve("POST", url, Some(&body), headers, cookie.as_ref()))
    }
}
