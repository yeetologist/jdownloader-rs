use super::{
    Error, HeaderMap, Url, Value, Visit, decode, first, header, header_value, links,
    pages::{json, parse},
    rx, wait,
};

fn date(v: &Value) -> Option<&str> {
    first(rx!(r"^(\d{4}-\d\d-\d\d)"), v["createdAt"].as_str()?)
}
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
impl Visit<'_> {
    pub(super) fn peertube(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let u = self
            .link
            .url
            .join(&format!("/api/v1/videos/{id}"))
            .map_err(|_| Error::Protocol)?;
        let data = json(&self.page(u)?)?;
        if let Some(e) = data["error"].as_str().filter(|s| !s.is_empty()) {
            return Err(if e.eq_ignore_ascii_case("Video not found") {
                Error::NotFound
            } else {
                Error::Restricted
            });
        }
        self.info.name = if let Some(title) = data["name"].as_str() {
            let prefix = date(&data).map(|s| format!("{s}_")).unwrap_or_default();
            let owner = data["account"]["name"]
                .as_str()
                .map(|s| format!("{s}_"))
                .unwrap_or_default();
            format!("{prefix}{}_{owner}{title}.mp4", site.replace('.', "_"))
        } else {
            format!("{id}.mp4")
        };
        let file = data["files"]
            .as_array()
            .and_then(|a| a.first())
            .or_else(|| {
                data["streamingPlaylists"]
                    .as_array()?
                    .iter()
                    .filter_map(|p| p["files"].as_array())
                    .flatten()
                    .find(|f| f["fileDownloadUrl"].as_str().is_some_and(|s| !s.is_empty()))
            });
        if let Some(f) = file {
            self.info.size = number(&f["size"]).filter(|&s| s > 0);
            return self.target(f["fileDownloadUrl"].as_str().ok_or(Error::Protocol)?);
        }
        if !self.download && data["streamingPlaylists"][0]["playlistUrl"].is_string() {
            return Ok(None);
        }
        Err(Error::Unsupported)
    }
    pub(super) fn iwara(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let image = self.link.url.path().starts_with("/image");
        let kind = if image { "image" } else { "video" };
        let v = json(&self.page(parse(&format!("https://apiq.iwara.tv/{kind}/{id}"))?)?)?;
        if v["private"] == true || v["message"] == "errors.privateVideo" {
            return Err(Error::AccountRequired);
        }
        if v["embedUrl"].is_string() {
            return Err(Error::Unsupported);
        }
        let title = match (date(&v), v["user"]["name"].as_str(), v["title"].as_str()) {
            (Some(d), Some(user), Some(t)) => format!("{d}_{user} {t}"),
            (_, Some(user), Some(t)) => format!("{user}_{id}_{t}"),
            (_, _, Some(t)) => format!("{id}_{t}"),
            _ => id.to_owned(),
        };
        if image {
            let f = &v["files"][0];
            let name = f["name"].as_str().ok_or(Error::NotFound)?;
            let ext = name.rsplit_once('.').map_or("jpg", |(_, e)| e);
            self.info.name = format!("{title}.{ext}");
            self.info.size = number(&f["size"]);
            let mut u = parse("https://filesq.iwara.tv/image/large")?;
            u.path_segments_mut()
                .map_err(|()| Error::Protocol)?
                .push(f["id"].as_str().ok_or(Error::Protocol)?)
                .push(name);
            return Ok(Some(u));
        }
        self.info.name = format!("{title}.mp4");
        self.info.size = number(&v["file"]["size"]);
        if !self.download {
            return Ok(None);
        }
        let u = parse(v["fileUrl"].as_str().ok_or(Error::NotFound)?)?;
        let part = u
            .path_segments()
            .and_then(|mut p| p.next_back())
            .ok_or(Error::Protocol)?;
        let expires = u
            .query_pairs()
            .find(|(k, _)| k == "expires")
            .ok_or(Error::Protocol)?
            .1;
        let hash =
            sha1_smol::Sha1::from(format!("{part}_{expires}_mSvL05GfEmeEmsEYfGCnVpEjYgTJraJN"))
                .digest();
        let mut h = HeaderMap::new();
        h.insert("x-version", header_value(&hash.to_string())?);
        h.insert(header::ORIGIN, header_value("https://www.iwara.tv")?);
        h.insert(header::REFERER, header_value("https://www.iwara.tv/")?);
        let choices = json(&self.request(u, h, None)?)?;
        let best = choices
            .as_array()
            .ok_or(Error::Protocol)?
            .iter()
            .filter_map(|q| {
                let name = q["name"].as_str()?.to_ascii_lowercase();
                let rank = match name.as_str() {
                    "source" => u32::MAX,
                    "preview" => 180,
                    s => s.trim_end_matches('p').parse().ok()?,
                };
                Some((rank, q["src"]["view"].as_str()?))
            })
            .max_by_key(|(rank, _)| *rank)
            .ok_or(Error::RateLimited(None))?;
        self.target(best.1)
    }
    pub(super) fn mega(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_TYPE, header_value("application/json")?);
        let api = self.link.url.join("/api").map_err(|_| Error::Protocol)?;
        let body = serde_json::json!({"m":"info","link":id}).to_string();
        let v = json(&self.request(api, h, Some(body))?)?;
        if let Some(e) = v["error"]
            .as_i64()
            .or_else(|| v["error"].as_str()?.parse().ok())
            .filter(|&e| e != 0)
        {
            return Err(match e {
                3 | 23 => Error::NotFound,
                24 => Error::Restricted,
                -6 | -19 => wait(300),
                _ => wait(900),
            });
        }
        if v["pass"] == true
            || v["pass"]
                .as_str()
                .is_some_and(|p| !matches!(p, "false" | "" | "0"))
        {
            return Err(Error::Restricted);
        }
        v["name"]
            .as_str()
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        self.info.size = number(&v["size"]);
        if self.download {
            return Err(Error::Unsupported);
        }
        Ok(None)
    }
    pub(super) fn kemono(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let api = parse(&format!(
            "https://{site}/api/v1{}",
            self.link.url.path().trim_end_matches('/')
        ))?;
        let data = json(&self.page(api)?)?;
        let post = data.get("post").unwrap_or(&data);
        let mut files = std::iter::once(&post["file"])
            .chain(post["attachments"].as_array().into_iter().flatten())
            .filter(|f| f["path"].is_string());
        let file = files.next().ok_or(Error::Unsupported)?;
        if files.next().is_some() {
            return Err(Error::Unsupported);
        }
        let path = file["path"].as_str().ok_or(Error::Protocol)?;
        file["name"]
            .as_str()
            .or_else(|| path.rsplit('/').next())
            .ok_or(Error::Protocol)?
            .clone_into(&mut self.info.name);
        let sub = if site == "pawchive.pw" { "file." } else { "" };
        self.target(&format!("https://{sub}{site}/data{path}"))
    }
    pub(super) fn video(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        self.info.name = format!("{}.mp4", id.replace('-', " "));
        match self.link.site {
            "instagram.com" => {
                if h.contains("accounts/login") || h.contains("is_private\":true") {
                    return Err(Error::AccountRequired);
                }
                if h.contains("Page Not Found") || h.contains("page isn't available") {
                    return Err(Error::NotFound);
                }
                if h.contains("edge_sidecar_to_children") {
                    return Err(Error::Unsupported);
                }
                let src = first(
                    rx!(r#"property=["']og:video(?::secure_url)?["']\s+content=["']([^"']+)"#),
                    h,
                )
                .or_else(|| first(rx!(r#""video_url"\s*:\s*"([^"]+)""#), h));
                let (src, ext) = if let Some(s) = src {
                    (s, "mp4")
                } else {
                    (
                        first(
                            rx!(r#"property=["']og:image["']\s+content=["']([^"']+)"#),
                            h,
                        )
                        .ok_or(Error::Unsupported)?,
                        "jpg",
                    )
                };
                self.info.name = format!("{id}.{ext}");
                self.target(&src.replace("\\/", "/").replace("\\u0026", "&"))
            }
            "kamababax.com" => {
                if !rx!(r#"schema\.org/VideoObject|class=["']video-player["']"#).is_match(h) {
                    return Err(Error::NotFound);
                }
                let src = first(
                    rx!(
                        r#"<source\s+src=["']([^"']+)["'][^>]*type=["'](?:video/)?(?:mp4|flv)["']"#
                    ),
                    h,
                )
                .or_else(|| first(rx!(r#"itemprop="contentURL"[^>]*content="([^"]+)""#), h));
                self.target(src.ok_or(Error::Protocol)?)
            }
            "kink.com" => {
                let setup =
                    first(rx!(r#"data-setup="([^"]+)"#), h).ok_or(Error::AccountRequired)?;
                let data = json(&decode(&setup.replace("&quot;", "\"")))?;
                self.info.name = data["title"]
                    .as_str()
                    .map_or_else(|| format!("{id}.mp4"), |t| format!("{id}_{t}.mp4"));
                let src = data["trailer"]["sources"]
                    .as_array()
                    .and_then(|a| a.iter().max_by_key(|v| number(&v["resolution"])))
                    .and_then(|s| s["url"].as_str())
                    .ok_or(Error::AccountRequired)?;
                self.target(src)
            }
            site if links::jules(site) => {
                let movies = rx!(r#"movie\["[^"]+"\]\["[^"]+"\]\s*=\s*(\{.*?\})"#)
                    .captures_iter(h)
                    .filter_map(|c| json(c.get(1)?.as_str()).ok())
                    .filter(|v| v["path"].is_string())
                    .max_by_key(|v| number(&v["movie_width"]));
                let src = movies
                    .as_ref()
                    .and_then(|v| v["path"].as_str())
                    .or_else(|| {
                        first(
                            rx!(r#"<source data-bitrate="trailer"[^>]*src="([^"]+)""#),
                            h,
                        )
                    });
                self.target(src.ok_or(Error::AccountRequired)?)
            }
            _ => Err(Error::InvalidUrl),
        }
    }
}
