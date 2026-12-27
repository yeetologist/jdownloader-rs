use super::{
    Error, HeaderMap, HeaderValue, Url, Value, Visit, first, header, header_value, is_file, number,
    parse_json, rx, string,
};

fn find<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) if m.contains_key(key) => Some(v),
        Value::Object(m) => m.values().find_map(|x| find(x, key)),
        Value::Array(a) => a.iter().find_map(|x| find(x, key)),
        _ => None,
    }
}
impl Visit<'_> {
    pub(super) fn dzen(&mut self, mut p: String) -> Result<Option<Url>, Error> {
        if let Some(json) = first(rx!(r"var it\s*=\s*(\{.*?\});"), &p) {
            p = self.read(string(&parse_json(json)?["retpath"])?)?;
        }
        let items: Vec<_> = rx!(r"_params=\((\{.*?\})\);")
            .captures_iter(&p)
            .filter_map(|c| parse_json(c.get(1)?.as_str()).ok())
            .collect();
        let root = Value::Array(items);
        let map = find(&root, "isShortVideo").ok_or(Error::Protocol)?;
        let schema = rx!(r#"<script[^>]*application/ld\+json[^>]*>(.*?)</script>"#)
            .captures_iter(&p)
            .filter_map(|c| parse_json(c.get(1)?.as_str()).ok())
            .find(|v| v["@type"] == "VideoObject");
        let title = map
            .pointer("/rawStreams/SingleStream/0/Title")
            .and_then(Value::as_str)
            .or_else(|| find(&root, "channelOwnerUid")?["title"].as_str())
            .or_else(|| schema.as_ref()?["name"].as_str());
        self.video_name(title);
        if let Some(date) = schema
            .as_ref()
            .and_then(|s| s["uploadDate"].as_str())
            .filter(|_| title.is_some())
        {
            self.info.name = format!("{date}_{}", self.info.name);
        }
        self.info.size = number(&map["bestQualityInfo"]["sizeInBytes"])
            .or_else(|| Some(number(&map["duration"])?.checked_mul(1_405_854)? / 8));
        if let Some(src) = map["streams"].as_array().and_then(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .find(|s| rx!(r"\.mp4(?:\?|$)").is_match(s))
        }) {
            return self.target(src);
        }
        self.blocked(Error::Unsupported)
    }
    pub(super) fn player(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let fid = &self.link.fid;
        let porn = site == "pornlib.com";
        let mut h = HeaderMap::new();
        let (path, body) = if porn {
            h.insert(header::REFERER, header_value(self.link.url.as_str())?);
            h.insert(
                header::ACCEPT,
                HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
            );
            (
                format!(
                    "https://www.{site}/player_config_json/?vid={fid}&aid=0&domain_id=0&embed=0&ref=null&check_speed=0"
                ),
                None,
            )
        } else {
            h.insert(
                header::REFERER,
                header_value(&format!("https://www.{site}/"))?,
            );
            h.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
            (
                format!("https://{site}/player/index.php?data={fid}&do=getVideo"),
                Some(format!("hash={fid}")),
            )
        };
        let (_, text) = self.request(Url::parse(&path).map_err(|_| Error::InvalidUrl)?, body, h)?;
        if !text.trim_start().starts_with('{') {
            return Err(Error::NotFound);
        }
        let data = parse_json(&text)?;
        self.video_name(data["title"].as_str());
        if porn {
            let files = &data["files"];
            return self.target(string(&files["hq"]).or_else(|_| string(&files["lq"]))?);
        }
        if let Some(src) = data["downloadLinks"].as_array().and_then(|a| {
            a.iter()
                .find_map(|v| v.as_str().or_else(|| v["url"].as_str()))
        }) {
            return self.target(src);
        }
        self.target(string(&data["videoSource"])?)
    }
    pub(super) fn film(&mut self) -> Result<Option<Url>, Error> {
        let mut u = Url::parse(&format!(
            "https://www.{}/remote/services/oembed/",
            self.link.site
        ))
        .map_err(|_| Error::InvalidUrl)?;
        u.query_pairs_mut()
            .append_pair("url", self.link.url.as_str())
            .append_pair("format", "json");
        let (base, p) = self.page(u)?;
        self.video_name(parse_json(&p)?["title"].as_str());
        if !self.download {
            return Ok(None);
        }
        let path = format!(
            "/film/{}/embed/player/?player_mode=&embed_mode=0&context_type=film",
            self.link.fid
        );
        let (_, player) = self.page(base.join(&path).map_err(|_| Error::InvalidUrl)?)?;
        if player.contains("MESSAGE_GEOBLOCKED") {
            return Err(Error::Restricted);
        }
        self.target(
            first(rx!(r#"source["']?\s*:\s*["']([^"']+)"#), &player).ok_or(Error::Protocol)?,
        )
    }
    pub(super) fn mais(&mut self) -> Result<Option<Url>, Error> {
        let mut id = self.link.fid.clone();
        let api = "https://api.mais.uol.com.br/apiuol";
        if let Some((_, slug)) = id.split_once('/') {
            let (url, p) = self.page(self.link.url.clone())?;
            if !is_file(url.as_str())
                || rx!(r#"M&iacute;dia n&atilde;o encontrada|class="msg alert""#).is_match(&p)
            {
                return Err(Error::NotFound);
            }
            id = if let Some(n) = first(rx!(r#"mediaId(?:="*|" value=")([0-9]+)"#), &p)
                .or_else(|| first(rx!(r"/([0-9]+)$"), url.path()))
            {
                n.to_owned()
            } else {
                number(&parse_json(&self.read(&format!("{api}/v3/media/detail/{slug}"))?)?["item"]["mediaId"]).ok_or(Error::Protocol)?.to_string()
            };
        }
        self.info.id = format!("mais.uol.com.br://{id}");
        let data = parse_json(&self.read(&format!("{api}/v4/player/data/{id}"))?)?;
        let item = &data["item"];
        let formats = &item["formats"];
        let src = item["audioUrl"]
            .as_str()
            .filter(|s| s.starts_with("//"))
            .or_else(|| {
                formats
                    .as_array()?
                    .iter()
                    .find(|v| matches!(number(&v["id"]), Some(9 | 2)))?["url"]
                    .as_str()
            });
        let ext = if src.is_some_and(|s| s.contains(".mp3")) {
            "mp3"
        } else {
            "mp4"
        };
        self.info.name = format!("{}.{ext}", string(&item["title"])?.trim());
        match src {
            Some(s) => self.target(s),
            None if formats.is_object() => self.blocked(Error::Unsupported),
            None => self.blocked(Error::Protocol),
        }
    }
}
