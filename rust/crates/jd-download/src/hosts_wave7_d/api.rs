use super::{
    Error, HeaderMap, HeaderValue, Url, Value, Visit, decode, files, first, header, json, rx,
};
use percent_encoding::percent_decode_str;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

fn photo_interval() -> Result<(), Error> {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().map_err(|_| Error::Protocol)?;
    if let Some(t) = *last {
        std::thread::sleep(Duration::from_millis(250).saturating_sub(t.elapsed()));
    }
    *last = Some(Instant::now());
    Ok(())
}

fn scalar(v: &Value) -> Result<String, Error> {
    let id = v
        .as_str()
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .ok_or(Error::Protocol)?;
    if !rx!(r"^[a-z0-9_-]+$").is_match(&id) {
        return Err(Error::Protocol);
    }
    Ok(id)
}
fn detail(v: &Value) -> Option<&Value> {
    match v {
        Value::Object(m) if m.contains_key("statusCode") && m.contains_key("detail") => {
            m.get("detail")
        }
        Value::Object(m) => m.values().find_map(detail),
        Value::Array(a) => a.iter().find_map(detail),
        _ => None,
    }
}
impl Visit<'_> {
    pub(super) fn workspace(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let start = s.find(r#"{"file_info""#).ok_or(Error::NotFound)?;
        let root = serde_json::Deserializer::from_str(&s[start..])
            .into_iter::<Value>()
            .next()
            .ok_or(Error::Protocol)?
            .map_err(|_| Error::Protocol)?;
        let f = &root["file_info"]["file"];
        if let Some(name) = f["name"].as_str().filter(|n| !n.is_empty()) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = f["size"].as_u64().filter(|n| *n > 0);
        if !self.download {
            return Ok(None);
        }
        let url = self.endpoint(&format!(
            "https://eu-drive.wps.com/api/v3/groups/{}/files/{}/download?isblocks=false",
            scalar(&f["group_id"])?,
            scalar(&f["id"])?
        ))?;
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        let response = json(&self.request(url, None, headers)?.1)?;
        match response["result"].as_str() {
            Some("userNotLogin") => Err(Error::AccountRequired),
            Some("lightLinkNotExist") => Err(Error::NotFound),
            _ => self.target(response["fileinfo"]["url"].as_str().ok_or_else(|| {
                if response["msg"].is_string() {
                    Error::Restricted
                } else {
                    Error::Protocol
                }
            })?),
        }
    }
    pub(super) fn odrive(&mut self) -> Result<Option<Url>, Error> {
        if self.link.url.host_str() == Some("odrivedecrypted") {
            return Err(Error::NotFound);
        }
        let mut url = self.endpoint("https://www.odrive.com/rest/weblink/list_folder")?;
        let fid = percent_decode_str(&self.link.fid)
            .decode_utf8()
            .map_err(|_| Error::InvalidUrl)?
            .into_owned();
        let (folder, name) = fid
            .rsplit_once('/')
            .map_or((fid.as_str(), None), |(folder, name)| (folder, Some(name)));
        url.query_pairs_mut()
            .append_pair("weblinkUri", &format!("/{folder}"))
            .append_pair("password", "");
        let data = json(&self.request(url, None, files::ajax())?.1)?;
        match scalar(&data["errorCode"]).as_deref() {
            Ok("202") => return Err(Error::NotFound),
            Ok("404") => return Err(Error::Restricted),
            _ => {}
        }
        let items = data["data"]["items"].as_array().ok_or(Error::Protocol)?;
        let mut candidates = items.iter().filter(|v| name.is_none_or(|n| v["name"] == n));
        let item = candidates.next().ok_or(Error::NotFound)?;
        if candidates.next().is_some()
            || item["fileType"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case("folder"))
        {
            return Err(Error::Unsupported);
        }
        item["name"]
            .as_str()
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = item["size"]
            .as_u64()
            .or_else(|| item["size"].as_str()?.parse().ok())
            .filter(|v| *v > 0);
        if !self.download {
            return Ok(None);
        }
        self.target(item["downloadUrl"].as_str().ok_or(Error::Protocol)?)
    }
    pub(super) fn photo(&mut self) -> Result<Option<Url>, Error> {
        let id = &self.link.fid;
        let mut url = self.endpoint("https://api.500px.com/v1/photos")?;
        url.query_pairs_mut().append_pair("ids", id);
        for n in [1, 2, 32, 31, 33, 34, 35, 36, 2048, 4, 14] {
            url.query_pairs_mut()
                .append_pair("image_size[]", &n.to_string());
        }
        let url=self.endpoint(&format!("{url}&include_states=1&expanded_user_info=true&include_tags=true&include_geo=true&is_following=true&include_equipment_info=true&include_licensing=true&include_releases=true&liked_by=1&include_vendor_photos=true"))?;
        photo_interval()?;
        let photos = json(&self.page(url)?.1)?;
        let photo = &photos["photos"][&self.link.fid];
        if photo.is_null() {
            return Err(Error::NotFound);
        }
        let mut name = photo["user"]["username"]
            .as_str()
            .ok_or(Error::Protocol)?
            .to_owned();
        if let Some(title) = photo["name"].as_str().filter(|t| !t.is_empty()) {
            name.push_str(" - ");
            name.push_str(title);
        }
        self.info.name = format!("{name} - {}.jpg", self.link.fid);
        let images = &photo["images"];
        let src = images
            .as_array()
            .and_then(|a| {
                a.iter()
                    .filter_map(|v| Some((v["size"].as_u64()?, v)))
                    .max_by_key(|(size, _)| *size)
            })
            .and_then(|(_, v)| v["https_url"].as_str().or_else(|| v["url"].as_str()))
            .or_else(|| images[4]["https_url"].as_str())
            .or_else(|| images[3]["https_url"].as_str());
        match src {
            Some(s) => self.target(s),
            None => self.blocked(Error::Protocol),
        }
    }
    pub(super) fn broadcast(&mut self) -> Result<Option<Url>, Error> {
        let mut url = self
            .endpoint("https://proxsee.pscp.tv/api/v2/accessVideoPublic?replay_redirect=false")?;
        url.query_pairs_mut()
            .append_pair("broadcast_id", &self.link.fid);
        let v = json(&self.page(url)?.1)?;
        let b = v.get("broadcast").ok_or(Error::Protocol)?;
        let title = b["status"]
            .as_str()
            .or_else(|| v["status"].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.link.fid);
        self.info.name = match b["user_display_name"].as_str().filter(|s| !s.is_empty()) {
            Some(user) => format!("{user} - {title}.mp4"),
            None => format!("{title}.mp4"),
        };
        self.blocked(
            if v["replay_url"]
                .as_str()
                .or_else(|| b["replay_url"].as_str())
                .is_some_and(|s| !s.is_empty())
            {
                Error::Unsupported
            } else {
                Error::Protocol
            },
        )
    }
    pub(super) fn douyin(&mut self) -> Result<Option<Url>, Error> {
        let path = format!("/video/{}", self.link.fid);
        let (url, s) = self.page(self.endpoint(&format!("https://www.douyin.com{path}"))?)?;
        if rx!(r"window\.TTGCaptcha\.init|error magic number").is_match(&s) {
            return Err(Error::CaptchaRequired);
        }
        if !s.contains(&path) || super::link_id(url.as_str()).as_ref() != Ok(&self.info.id) {
            return Err(Error::NotFound);
        }
        self.link.url = url;
        let raw = decode(
            first(
                rx!(r#"<script[^>]*id=["']RENDER_DATA["'][^>]*>([^<]+)"#),
                &s,
            )
            .ok_or(Error::Protocol)?,
        );
        let v = json(&raw).or_else(|_| json(&percent_decode_str(&raw).decode_utf8_lossy()))?;
        let d = detail(&v).ok_or(Error::Protocol)?;
        let date = d["createTime"]
            .as_i64()
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .ok_or(Error::Protocol)?
            .with_timezone(&chrono::Local);
        let user = d["authorInfo"]["nickname"]
            .as_str()
            .ok_or(Error::Protocol)?;
        self.info.name = format!("{}_{user}_{}.mp4", date.format("%Y-%m-%d"), self.link.fid);
        self.target(d["video"]["playApi"].as_str().ok_or(Error::Protocol)?)
    }
}
