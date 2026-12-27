use super::{
    Error, HeaderMap, Url, Value, Visit, first, header, header_value, hostweb, rx, status,
    validate, wait,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

fn parse(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn pcloud_result(s: &str) -> Result<Value, Error> {
    let data = parse(s)?;
    match data["result"].as_u64() {
        Some(0) => Ok(data),
        Some(2009 | 7002) => Err(Error::NotFound),
        Some(1029 | 2003 | 7005) => Err(Error::AccountRequired),
        Some(1125 | 2258) => Err(Error::Restricted),
        Some(5002) => Err(wait(300)),
        Some(7014) => Err(Error::RateLimited(None)),
        _ => Err(Error::Protocol),
    }
}
fn address(raw: &str) -> Result<Url, Error> {
    Url::parse(raw).map_err(|_| Error::Protocol)
}
fn string(v: &Value) -> Result<&str, Error> {
    v.as_str().filter(|s| !s.is_empty()).ok_or(Error::Protocol)
}
impl Visit<'_> {
    fn post_json(&mut self, url: &Url, body: &Value) -> Result<Value, Error> {
        if self.cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        validate(self.link.site, url)?;
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_TYPE, header_value("application/json")?);
        if self.link.site == "photobucket.com" {
            h.insert(
                header::ORIGIN,
                header_value("https://next.photobucket.com")?,
            );
            h.insert(
                header::REFERER,
                header_value("https://next.photobucket.com/")?,
            );
        }
        let r = self
            .api
            .post(url, &h, body.to_string(), self.cookies.header_for(url))
            .map_err(|_| Error::Network)?;
        self.cookies.absorb(url, r.headers());
        status(&r, self.link.site)?;
        let data = parse(&hostweb::read_text(r)?)?;
        if data.get("errors").is_some() {
            return Err(Error::NotFound);
        }
        Ok(data)
    }
    pub(super) fn photo(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let api = address("https://app.photobucket.com/api/graphql/v2")?;
        let request = json!({
            "operationName": "GetPublicImage",
            "variables": {"imageId":id,"password":""},
            "query": "query GetPublicImage($imageId: String!, $password: String) { getPublicImage(imageId: $imageId, password: $password) { originalFilename isVideoType originalImage { url } } }"
        });
        let data = self.post_json(&api, &request)?;
        let image = &data["data"]["getPublicImage"];
        string(&image["originalFilename"])?.clone_into(&mut self.info.name);
        if !self.download {
            return Ok(None);
        }
        if image["isVideoType"] == true {
            let request = json!({
                "operationName": "GetDirectVideoLinks",
                "variables": {"ids":[id]},
                "query": "query GetDirectVideoLinks($ids: [String]!, $password: String) { getDirectVideoLinks(ids: $ids, password: $password) }"
            });
            let data = self.post_json(&api, &request)?;
            return self.target(string(&data["data"]["getDirectVideoLinks"][0])?);
        }
        self.target(string(&image["originalImage"]["url"])?)
    }
    pub(super) fn pcloud(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let host = self.link.url.host_str().ok_or(Error::InvalidUrl)?;
        let api = if rx!(r"e\d*\.pcloud\.(com|link)$").is_match(host) {
            "eapi.pcloud.com"
        } else {
            "api.pcloud.com"
        };
        let data =
            pcloud_result(&self.page(address(&format!("https://{api}/showpublink?code={id}"))?)?)?;
        let meta = &data["metadata"];
        if meta["isfolder"] == true {
            return Err(Error::Unsupported);
        }
        let fid = meta["fileid"].as_u64().ok_or(Error::Protocol)?;
        string(&meta["name"])?.clone_into(&mut self.info.name);
        self.info.size = meta["size"].as_u64();
        if !self.download {
            return Ok(None);
        }
        let result = pcloud_result(&self.page(address(&format!(
            "https://{api}/getpublinkdownload?code={id}&forcedownload=1&fileid={fid}"
        ))?)?)?;
        let server = string(&result["hosts"][0])?;
        let path = string(&result["path"])?;
        if !path.starts_with('/') || !rx!(r"^[a-z0-9.-]+$").is_match(server) {
            return Err(Error::Protocol);
        }
        self.target(&format!("https://{server}{path}"))
    }
    pub(super) fn pan(&mut self, h: &str, key: &str) -> Result<Option<Url>, Error> {
        let root = parse(
            first(rx!(r"window\.g_initialProps\s*=\s*(\{.*?\})\s*;"), h).ok_or(Error::Protocol)?,
        )?;
        if root["res"]["data"]["HasPwd"] == true {
            return Err(Error::Restricted);
        }
        let items = root["reslist"]["data"]["InfoList"]
            .as_array()
            .ok_or(Error::Protocol)?;
        let requested = self.info.canonical.split_once("#fileID=").map(|(_, s)| s);
        let item = match requested {
            Some(id) => items
                .iter()
                .find(|i| {
                    i["FileId"].as_u64().is_some_and(|n| n.to_string() == id) || i["FileId"] == id
                })
                .ok_or(Error::NotFound)?,
            None => match items.as_slice() {
                [item] => item,
                [] => return Err(Error::NotFound),
                _ => return Err(Error::Unsupported),
            },
        };
        if item["Type"] != 0 {
            return Err(Error::Unsupported);
        }
        self.info.size = Some(item["Size"].as_u64().ok_or(Error::Protocol)?);
        string(&item["FileName"])?.clone_into(&mut self.info.name);
        let src = if let Ok(url) = string(&item["DownloadUrl"]) {
            url.to_owned()
        } else {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| Error::Protocol)?
                .as_millis();
            let endpoint = address(&format!(
                "https://www.123pan.com/a/api/share/download/info?{now}={now}"
            ))?;
            let payload = json!({
                "ShareKey": key,
                "FileID": item["FileId"],
                "Size": item["Size"],
                "Etag": string(&item["Etag"])?,
                "S3keyFlag": string(&item["S3KeyFlag"])?
            });
            let data = self.post_json(&endpoint, &payload)?;
            match data["code"].as_u64() {
                Some(429) => return Err(wait(180)),
                Some(5112) => return Err(Error::AccountRequired),
                Some(5103) => return Err(Error::Restricted),
                Some(400) => return Err(Error::NotFound),
                _ => string(&data["data"]["DownloadURL"])?.to_owned(),
            }
        };
        let mut url = address(&src)?;
        let param = url
            .query_pairs()
            .find(|(k, _)| k == "params")
            .map(|(_, v)| v.into_owned());
        if let Some(encoded) = param {
            let bytes = STANDARD
                .decode(encoded.replace(' ', "+"))
                .map_err(|_| Error::Protocol)?;
            url = address(std::str::from_utf8(&bytes).map_err(|_| Error::Protocol)?)?;
        }
        if let Some((_, name)) = url.query_pairs().find(|(k, _)| k == "filename") {
            self.info.name = name.into_owned();
        }
        self.target(url.as_str())
    }
}
