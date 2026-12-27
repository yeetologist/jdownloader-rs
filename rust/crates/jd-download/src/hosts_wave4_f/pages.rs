use super::{
    Error, HeaderMap, HeaderValue, Url, Value, Visit, first, header, header_value, join,
    parse_json, rx, size, string, xhr,
};

fn extension(src: &str, default: &str) -> String {
    first(rx!(r"\.([a-z0-9]{2,5})(?:[?#].*)?$"), src)
        .unwrap_or(default)
        .to_owned()
}
fn named(title: &str, ext: &str) -> String {
    let title = title.trim();
    if title
        .to_ascii_lowercase()
        .ends_with(&format!(".{ext}").to_ascii_lowercase())
    {
        title.to_owned()
    } else {
        format!("{title}.{ext}")
    }
}

impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let mut headers = HeaderMap::new();
        let mut url = self.link.url.clone();
        if self.link.site == "shutterstock.com" {
            url.set_path(&url.path().replacen("/pic-", "/en/pic-", 1));
            headers.insert(
                header::ACCEPT_LANGUAGE,
                HeaderValue::from_static("en-US,en;q=0.5"),
            );
        }
        let (url, b) = self.request(url, None, headers)?;
        self.link.url = url;
        match self.link.site {
            "dj1234.com" => self.song(&b),
            "shutterstock.com" => self.stock(&b),
            "focus.de" => self.focus(&b),
            "huaban.com" => self.pin(&b),
            "doublej.net.au" => self.radio(&b),
            "player.bfi.org.uk" => self.film(&b),
            "filehorse.com" => self.horse(&b),
            "77file.com" => self.disk(b),
            "xup.in" => self.xup(&b),
            "uupload.ir" => self.upload(&b),
            _ => Err(Error::InvalidUrl),
        }
    }

    fn song(&mut self, b: &str) -> Result<Option<Url>, Error> {
        let id = &self.link.fid;
        if !rx!(r#"data-id=["']([0-9]+)["']"#)
            .captures_iter(b)
            .any(|c| &c[1] == id)
        {
            return Err(Error::NotFound);
        }
        let title = rx!(r#"/info-([0-9]+)["']>([^<]+)</a>"#)
            .captures_iter(b)
            .find(|c| &c[1] == id)
            .and_then(|c| c.get(2))
            .map_or(id.as_str(), |m| m.as_str());
        let src = first(rx!(r#""url"\s*:\s*"([^"]+)""#), b)
            .or_else(|| first(rx!(r#"<audio[^>]*src=["']([^"']+)"#), b));
        self.info.size = first(rx!(r#"iconfont icon-file [^"']+["']></i>([^<]+)"#), b)
            .and_then(|s| size(s, None));
        self.info.name = named(title, &extension(src.unwrap_or(""), "mp3"));
        match src {
            Some(s) => self.target(s),
            None => self.blocked(Error::Protocol),
        }
    }

    pub(super) fn rtve(&mut self) -> Result<Option<Url>, Error> {
        let (kind, ext) = if self.link.url.path().contains("/audios/") {
            ("audios", "mp3")
        } else {
            ("videos", "mp4")
        };
        let id = self.link.fid.clone();
        let url = join(
            &self.link.url,
            &format!("https://www.rtve.es/api/{kind}/{id}.json"),
        )?;
        let data = parse_json(&self.page(url)?.1)?;
        let item = &data["page"]["items"][0];
        if string(&item["pubState"]["code"])?.eq_ignore_ascii_case("DESPU") {
            return Err(Error::NotFound);
        }
        let title = item["longTitle"].as_str().ok_or(Error::Protocol)?.trim();
        let title = if title.is_empty() { &id } else { title };
        let stamp = &item["publicationDateTimestamp"];
        let prefix = stamp
            .as_i64()
            .or_else(|| stamp.as_str()?.parse().ok())
            .filter(|t| *t > 0)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d_")
                    .to_string()
            })
            .unwrap_or_default();
        self.info.name = format!("{prefix}{title}.{ext}");
        self.blocked(Error::Unsupported)
    }

    fn stock(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if b.contains("photo-error") {
            return Err(Error::NotFound);
        }
        let title = first(rx!(r#""title"\s*:\s*"\\"([^"]*?)\\"""#), b)
            .or_else(|| {
                first(
                    rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
                    b,
                )
            })
            .ok_or(Error::Protocol)?;
        self.info.name = format!("{}.jpg", title.trim());
        if !self.download {
            return Ok(None);
        }
        let src = first(rx!(r#"class=["']thumb_image["']\s+src=["']([^"']+)"#), b)
            .or_else(|| {
                first(
                    rx!(r#""(https?://image\.shutterstock\.com/display_pic_with_logo/[^"]+)"#),
                    b,
                )
            })
            .ok_or(Error::Protocol)?;
        self.target(src)
    }

    fn pin(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if first(rx!(r#"data-content-id=["']([0-9]+)"#), b) != Some(&self.link.fid) {
            return Err(Error::NotFound);
        }
        let data = parse_json(
            first(rx!(r#"id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#), b)
                .ok_or(Error::Protocol)?,
        )?;
        let key = string(&data["props"]["pageProps"]["pin"]["file"]["key"])?;
        self.info.name = format!("{}.{}", self.link.fid, extension(key, "jpg"));
        self.target(&format!("https://hbimg.huaban.com/{key}"))
    }

    fn film(&mut self, b: &str) -> Result<Option<Url>, Error> {
        let title = first(
            rx!(r#"property=["']og:title["']\s+content=["']Watch ([^"]+)"#),
            b,
        )
        .unwrap_or(&self.link.fid);
        self.info.name = format!("bfiorguk_{}.mp4", title.trim());
        self.blocked(if rx!(r#"data-video=["'][^"']+"#).is_match(b) {
            Error::Unsupported
        } else {
            Error::AccountRequired
        })
    }

    fn radio(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if let Some(src) = first(rx!(r#""url"\s*:\s*"(https?://[^"]+\.aac[^"]*)""#), b) {
            self.info.name = format!("{}.aac", self.link.url.path());
            return self.target(src);
        }
        let id = first(rx!(r"-\s*On-demand\s*\(([a-z0-9]+)\)"), b)
            .or_else(|| first(rx!(r#""arid"\s*:\s*"papi:([a-z0-9]+)""#), b))
            .ok_or(Error::NotFound)?;
        self.info.id = format!("doublej.net.au://{id}");
        let url = join(
            &self.link.url,
            &format!("https://program.abcradio.net.au/api/v1/programitems/{id}.json"),
        )?;
        let mut h = HeaderMap::new();
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://doublej.net.au"),
        );
        h.insert(
            header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("en-AU,en;q=0.9"),
        );
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
        );
        let data = parse_json(&self.request(url, None, h)?.1)?;
        self.info.name = format!("{}.m4a", string(&data["title"])?);
        if let Some(src) = first(rx!(r#"Try to\s*<a href="(https?://[^"]+\.mp3[^"]*)""#), b) {
            self.target(src)
        } else {
            self.blocked(Error::Unsupported)
        }
    }

    fn focus(&mut self, b: &str) -> Result<Option<Url>, Error> {
        if let Some(id) = first(rx!(r#"asset_id\s*:\s*['"]([0-9]+)"#), b) {
            self.info.id = format!("focus.de://{id}");
        }
        let key = first(
            rx!(r"videoplayer\.focus\.de/p/(?:abtest|player)/latest/tfa\.js\?key=([a-f0-9]+)"),
            b,
        );
        let id = first(rx!(r#""vms_id"\s*:\s*"([^"]+)"#), b)
            .or_else(|| first(rx!(r"contentId\s*:\s*'([^']+)"), b));
        if let (Some(key), Some(id)) = (key, id) {
            let data = self.delight(key, id)?;
            let result = &data["result"];
            if result["isLiveVideo"] == true {
                return Err(Error::NotFound);
            }
            self.info.name = format!("{}.mp4", string(&result["title"])?.trim());
            if let Some(best) = result["videoRenditions"]
                .as_array()
                .ok_or(Error::Protocol)?
                .iter()
                .rev()
                .filter(|v| {
                    v["src"]
                        .as_str()
                        .is_some_and(|s| !rx!(r"\.(?:m3u8|mpd)\b").is_match(s))
                })
                .max_by_key(|v| quality(v))
            {
                self.info.size = best["size"].as_u64().filter(|n| *n > 0);
                return self.target(string(&best["src"])?);
            }
            if result["videoRenditions"]
                .as_array()
                .is_some_and(|a| !a.is_empty())
            {
                return Err(Error::Unsupported);
            }
        } else if let Some(title) = first(rx!(r"customizeHeadlinesType\('(.*?)',"), b)
            .or_else(|| first(rx!(r"<title>([^<]+)</title>"), b))
        {
            self.info.name = format!("{}.mp4", title.trim());
        }
        for c in rx!(r"<script[^>]*>(.*?)</script>").captures_iter(b) {
            if let Ok(data) = parse_json(&c[1])
                && let Some(src) = data["video"]["contentUrl"].as_str()
            {
                return self.target(src);
            }
        }
        let src = first(rx!(r#"hdurl\s*=\s*["']([^"']+)"#), b)
            .or_else(|| first(rx!(r#"sdurl\s*=\s*["']([^"']+)"#), b))
            .or_else(|| first(rx!(r#"videourl["']\s*:\s*["']([^"']+)"#), b))
            .ok_or(Error::NotFound)?;
        self.target(src)
    }

    fn delight(&mut self, key: &str, id: &str) -> Result<Value, Error> {
        let mut h = HeaderMap::new();
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.focus.de"),
        );
        h.insert(
            header::REFERER,
            HeaderValue::from_static("https://www.focus.de/"),
        );
        h.insert("x-dl8-licensekey", header_value(key)?);
        let mut url = join(
            &self.link.url,
            "https://media-api-prod.delight-vr.com/api/v1/content",
        )?;
        url.path_segments_mut()
            .map_err(|()| Error::Protocol)?
            .push(id);
        parse_json(&self.request(url, None, h)?.1)
    }

    pub(super) fn mail(&mut self) -> Result<Option<Url>, Error> {
        if self.link.url.path().starts_with("/jdeatme") {
            return Err(Error::Unsupported);
        }
        self.cookies.set_domain("my.mail.ru", "ero_accept", "1");
        let (mut page, b) = self.page(self.link.url.clone())?;
        let original = if page.path().starts_with("/video/embed/") {
            Some(
                first(rx!(r#""movieSrc"\s*:\s*"([^"]+)""#), &b)
                    .ok_or(Error::NotFound)?
                    .replace("\\/", "/"),
            )
        } else {
            page.fragment()
                .and_then(|f| f.strip_prefix("video="))
                .map(str::to_owned)
        };
        if let Some(src) = original {
            let c = rx!(r"([^/]+/[^/]+)/([^/]+/[0-9]+)$")
                .captures(&src)
                .ok_or(Error::Protocol)?;
            page = self
                .page(join(
                    &page,
                    &format!("https://my.mail.ru/{}/video/{}.html", &c[1], &c[2]),
                )?)?
                .0;
        }
        let user = first(rx!(r"^/(.+?)/video/"), page.path()).ok_or(Error::NotFound)?;
        let id = first(rx!(r"/([0-9]+)\.html$"), page.path()).ok_or(Error::NotFound)?;
        self.info.id = format!("my.mail.ru://{id}");
        let url = join(
            &page,
            &format!(
                "https://my.mail.ru/{user}/ajax?ajax_call=1&func_name=video.get_item&mna=&mnb=&arg_id={id}&_={}",
                chrono::Utc::now().timestamp_millis()
            ),
        )?;
        let mut h = xhr();
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
        );
        let ajax = self.request(url, None, h.clone())?.1.replace('\\', "");
        if ajax.contains("Access to video denied") || ajax.contains("b-video__layer-error") {
            return Err(Error::NotFound);
        }
        let signed =
            first(rx!(r#""signVideoUrl"\s*:\s*"([^"]+)""#), &ajax).ok_or(Error::Protocol)?;
        self.info.name = named(
            first(rx!(r#""videoTitle"\s*:\s*"([^"]+)""#), &ajax).ok_or(Error::Protocol)?,
            "mp4",
        );
        let data = parse_json(&self.request(join(&page, signed)?, None, h)?.1)?;
        let best = data["videos"]
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .find(|v| string(&v["key"]).is_ok() && string(&v["url"]).is_ok())
            .ok_or(Error::Protocol)?;
        self.link.url = page;
        self.target(string(&best["url"])?)
    }
}
fn quality(v: &Value) -> u64 {
    v["size"]
        .as_u64()
        .unwrap_or_else(|| match v["name"].as_str() {
            Some(s) if s.eq_ignore_ascii_case("hd") => 10000,
            Some(s) if s.eq_ignore_ascii_case("sd") => 1000,
            _ => 100,
        })
}
