use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, decode, first, header, header_value, json, network,
    parse_json, rx, size, string,
};
use std::time::{SystemTime, UNIX_EPOCH};

impl Visit<'_> {
    pub(super) fn picdrop(&mut self) -> Result<Option<Url>, Error> {
        let user = self
            .link
            .url
            .path()
            .split('/')
            .nth(1)
            .ok_or(Error::InvalidUrl)?
            .to_owned();
        let (album, key) = self.link.fid.split_once('_').ok_or(Error::InvalidUrl)?;
        let url = self.join(&format!(
            "https://www.picdrop.com/api/download/{user}:{album}"
        ))?;
        let mut h = HeaderMap::new();
        h.insert(header::REFERER, header_value(self.link.url.as_str())?);
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        let body = json!({"file":{"key":key,"type":"attachment"}}).to_string();
        let v = parse_json(&self.request(url, Some(body), h)?.1)?;
        if !string(&v["status"])?.eq_ignore_ascii_case("ready") {
            return Err(Error::Protocol);
        }
        let media = self
            .target(string(&v["downloadUrl"])?)?
            .ok_or(Error::Protocol)?;
        self.info.name = media
            .query_pairs()
            .find(|(k, _)| k == "response-content-disposition")
            .and_then(|(_, s)| network::filename(&decode(&s)))
            .unwrap_or_else(|| format!("{user}_{}.jpg", self.link.fid));
        Ok(Some(media))
    }
    pub(super) fn webshare(&mut self) -> Result<Option<Url>, Error> {
        let body = format!("ident={}&wst=", self.link.fid);
        let (_, s) = self.request(
            self.join("/api/file_info/")?,
            Some(body.clone()),
            self.xhr()?,
        )?;
        if let Some(n) = first(rx!(r"<name>([^<]+)</name>"), &s) {
            n.trim().clone_into(&mut self.info.name);
        } else if let Some(n) = first(rx!(r"/file/[^/]+/([^/?#]+)"), self.link.original.as_str()) {
            self.info.name = rx!(r"-([a-z0-9]+)$").replace_all(n, ".$1").into_owned();
        } else if !s.contains("<status>OK</status>") {
            return Err(Error::Protocol);
        }
        self.info.size = first(rx!(r"<size>([^<]+)</size>"), &s).and_then(|s| size(s, None));
        if !self.download {
            return Ok(None);
        }
        let (_, s) = self.request(self.join("/api/file_link/")?, Some(body), self.xhr()?)?;
        self.target(first(rx!(r"<link>([^<]+)</link>"), &s).ok_or(Error::Protocol)?)
    }
    pub(super) fn sugar(&mut self) -> Result<Option<Url>, Error> {
        let (url, page) = self.page(self.link.url.clone())?;
        if self.direct {
            return Ok(Some(url));
        }
        let offline = page.contains("pf-error-information-message");
        let missing = if offline {
            Error::NotFound
        } else {
            Error::Protocol
        };
        let cookies = self.cookies.header_for(&url).ok_or(missing)?;
        let session = first(
            rx!(r"(?:^|;\s*)JSESSIONID=([^;]+)"),
            cookies.to_str().map_err(|_| missing)?,
        )
        .ok_or(missing)?;
        let value = first(rx!(r#"id="someValuesId"\s+value="([^"]+)""#), &page).unwrap_or("null");
        let fid = self.link.fid.clone();
        let body = format!(
            "callCount=1&page=/pf/{fid}&httpSessionId={}&scriptSessionId=&c0-scriptName=publicLinkPage&c0-methodName=landingPagePublicLink&c0-id=0&c0-param0=boolean:false&c0-param1=boolean:false&c0-param2=string:https%3A%2F%2Fwww.sugarsync.com%2Fpf%2F{fid}&c0-param3=string:{}&batchId=0",
            encode(session),
            encode(value)
        );
        let api = self.join(
            "https://www.sugarsync.com/dwr/call/plaincall/publicLinkPage.landingPagePublicLink.dwr",
        )?;
        let (_, s) = self.request(api, Some(body), HeaderMap::new())?;
        let name = first(rx!(r#"jsonPublicFileName"?\s*[:=]\s*"([^"]+)""#), &s);
        self.info.size = first(rx!(r#"publicFileSize"?\s*[:=]\s*"?([\d., ]+[a-z]*)"#), &s)
            .and_then(|s| size(s, None));
        if let Some(n) = name {
            self.info.name = unescape(n);
        } else if self.info.size.is_none() && offline {
            return Err(missing);
        }
        if !self.download {
            return Ok(None);
        }
        let token = first(rx!(r#"\btoken"?\s*[:=]\s*"([^"]+)""#), &s).ok_or(Error::Protocol)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_millis();
        let token = encode(token);
        self.target(&format!(
            "https://www.sugarsync.com/pf/{fid}?_=0.{now}&token={token}&customData={token}"
        ))
    }
    pub(super) fn best(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let token =
            first(rx!(r#"name="csrf-token"\s+content="([^"]+)""#), s).ok_or(Error::Protocol)?;
        let mut h = self.xhr()?;
        h.insert(
            header::ORIGIN,
            header_value(&self.link.url.origin().ascii_serialization())?,
        );
        h.insert("x-csrf-token", header_value(token)?);
        let url = self.join(&format!("/{}/download/create", self.link.fid))?;
        let (_, data) = self.request(url, Some(String::new()), h)?;
        self.target(string(&parse_json(&data)?["download_link"])?)
    }
    pub(super) fn tf1(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let id = first(rx!(r#"data-watid="([0-9]+)"#), s)
            .or_else(|| {
                first(
                    rx!(r#"property="og:video(?::secure_url)?" content="[^"]*?([0-9]{6,8})""#),
                    s,
                )
            })
            .or_else(|| first(rx!(r#"(?:video-|replay_)([0-9]{6,8})"#), s));
        let data;
        let id = if let Some(id) = id {
            id
        } else {
            let program =
                first(rx!(r"/([^/]+)/videos/"), self.link.url.path()).ok_or(Error::InvalidUrl)?;
            let variables = json!({"slug":self.link.fid,"programSlug":program});
            let url=self.join(&format!("https://www.tf1.fr/graphql/web?id=cb31e88def68451cba035272e5d7f987cbff7d273fb6132d6d662cf684f8de53&variables={}",encode(&variables.to_string())))?;
            data = self.page(url)?.1;
            first(rx!(r#""streamId"\s*:\s*"([0-9]{6,8})"#), &data).ok_or(Error::Protocol)?
        };
        let (_, s) = self.page(self.join(&format!("https://www.tf1.fr/get/webhtml/{id}"))?)?;
        self.target(parse_json(&s)?["hls"].as_str().ok_or(Error::Unsupported)?)
    }
    pub(super) fn recu(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if let Some(dl) = first(rx!(r"(/video/[0-9]+/download/?)"), s) {
            return self.target(dl);
        }
        let token = first(rx!(r#"data-token\s*=\s*"([^"]+)"\s*data-video-id"#), s)
            .or_else(|| {
                first(
                    rx!(r#"data-video-id="[0-9]+"\s*data-token\s*=\s*"([^"]+)""#),
                    s,
                )
            })
            .ok_or(Error::Protocol)?;
        let url = self.join(&format!(
            "/api/video/{}?token={}",
            self.link.fid,
            encode(token)
        ))?;
        let (_, s) = self.request(url, None, self.xhr()?)?;
        if let Some(dl) = first(
            rx!(r#"<source\s+src\s*=\s*"([^"]+)"[^>]*type="video/mp4""#),
            &s,
        ) {
            return self.target(dl);
        }
        if rx!(r"mpegurl|\.m3u8|\.mpd").is_match(&s) {
            return Err(Error::Unsupported);
        }
        Err(Error::Protocol)
    }
}

pub(super) fn unescape(s: &str) -> String {
    serde_json::from_str(&format!(r#""{s}""#)).unwrap_or_else(|_| s.to_owned())
}
pub(super) fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
