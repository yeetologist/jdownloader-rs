use super::{Error, Url, Visit, first, join, rx};
use serde_json::Value;

fn json(s: &str) -> Result<Value, Error> {
    serde_json::from_str(s).map_err(|_| Error::Protocol)
}
fn field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().filter(|x| !x.is_empty())
}
fn filename(title: &str, url: Option<&Url>) -> String {
    let ext = url
        .and_then(|u| first(rx!(r"(\.(?:mp4|flv|webm|mov|m4v))$"), u.path()))
        .unwrap_or(".mp4");
    let title = title.trim();
    if title.ends_with(ext) {
        title.to_owned()
    } else {
        format!("{title}{ext}")
    }
}
impl Visit<'_> {
    pub(super) fn video(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        match self.info.site {
            "7tv.de" => self.seven(base, s),
            "welt.de" => self.welt(base, s),
            "livestream.com" => self.live(base, s),
            "cliphunter.com" => self.clip(base, s),
            "pornone.com" => self.pornone(base, s),
            "aventertainments.com" => {
                if !base.as_str().contains(&self.link.fid) {
                    return Err(Error::NotFound);
                }
                self.info.name = filename(
                    first(rx!(r#"data-cast-title="([^"]+)"#), s).unwrap_or(&self.link.fid),
                    None,
                );
                if self.download && !s.contains("application/x-mpegurl") {
                    return Err(Error::Protocol);
                }
                self.stream()
            }
            "xyou.com" => {
                let name = first(rx!(r#"Views</span>([^<]+)</h1>"#), s).unwrap_or(&self.link.fid);
                let path = first(
                    rx!(r#"['"]?(?:file|video|url)['"]?\s*:\s*['"](https?://[^'"]+)"#),
                    s,
                )
                .or_else(|| {
                    first(
                        rx!(r#"<source src=["'](https?://[^"']+)["'] type=["']video/(?:mp4|flv)"#),
                        s,
                    )
                })
                .or_else(|| first(rx!(r#"property="og:video" content="([^"]+)"#), s))
                .ok_or(Error::Protocol)?;
                let url = join(base, path)?;
                self.info.name = filename(name, Some(&url));
                self.probe(url)
            }
            _ => self.script(base, s),
        }
    }
    fn script(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        let slug = first(rx!(r"/video/[0-9]+/([a-z0-9-]+)"), base.path())
            .or_else(|| first(rx!(r"target_url=http[^&]+?/video/[0-9]+/([a-z0-9-]+)"), s));
        let mut name = slug
            .map(|x| x.replace('-', " "))
            .or_else(|| {
                first(rx!(r"<title>([^<]+)"), s).map(|x| {
                    rx!(r" - Free Porn Videos, Sex Movies\. .*$")
                        .replace_all(x, "")
                        .into_owned()
                })
            })
            .unwrap_or_else(|| self.link.fid.clone());
        let fid = &self.link.fid;
        let config = first(rx!(r#"(?:config_url|configUrl)\s*:\s*['"]([^'"]+)['"]"#), s);
        let media = if !self.download {
            None
        } else if config.is_none() && s.contains(&format!("/video/download/{fid}")) {
            Some(join(base, &format!("/video/download/save/{fid}"))?)
        } else {
            let vid =
                first(rx!(r#"\bvid["']?\s*:\s*["']?([a-z0-9_-]+)"#), s).ok_or(Error::Protocol)?;
            let embed = first(rx!(r#"\bembed["']?\s*:\s*([0-9]+)"#), s).unwrap_or("0");
            let mut api = join(base, config.unwrap_or("/player_config_json/"))?;
            api.set_query(Some(&format!(
                "vid={vid}&aid=&domain_id=&embed={embed}&ref=&check_speed=0"
            )));
            let (_, body) = self.page(api, None, true)?;
            let data = json(&body)?;
            if let Some(title) = field(&data, "title") {
                title.clone_into(&mut name);
            }
            let files = &data["files"];
            Some(join(
                base,
                field(files, "hq")
                    .or_else(|| field(files, "lq"))
                    .ok_or(Error::Protocol)?,
            )?)
        };
        self.info.name = filename(&name, media.as_ref());
        Ok(media)
    }
    fn welt(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        if self.download
            && (s.contains("c-catch-up-error__text")
                || s.contains("aus lizenzrechtlichen Gründen nicht verfügbar"))
        {
            return Err(Error::Restricted);
        }
        let v = json(
            first(
                rx!(r#"<script[^>]*type=["']application/ld\+json[^>]*>(.*?)</script>"#),
                s,
            )
            .ok_or(Error::Protocol)?,
        )?;
        let date = field(&v, "datePublished")
            .and_then(|x| first(rx!(r"^(\d{4}-\d\d-\d\d)"), x))
            .map(|d| format!("{d}_"))
            .unwrap_or_default();
        let publisher = field(&v["publisher"], "name").unwrap_or("DIE WELT");
        let title = field(&v, "headline").unwrap_or(&self.link.fid);
        self.info.name = filename(&format!("{date}{publisher}_{title}"), None);
        let clean = s.replace(r"\/", "/");
        let best = rx!(r#"(https?://[^\s"'<>]+_([0-9]{3,4})\.mp4(?:\?[^"'\s<>]*)?)"#)
            .captures_iter(&clean)
            .filter_map(|c| Some((c.get(2)?.as_str().parse::<u32>().ok()?, c.get(1)?.as_str())))
            .max_by_key(|x| x.0);
        if let Some((_, path)) = best {
            return self.probe(join(base, path)?);
        }
        if let Some(c) = rx!(
            r#"https?://[^/]+/(?:i/)?([^"']+?/[a-z0-9_-]+_),([0-9,]+)\.mp4\.csmil/master\.m3u8"#
        )
        .captures(&clean)
        {
            let high = c[2]
                .split(',')
                .filter_map(|x| x.parse::<u32>().ok())
                .max()
                .ok_or(Error::Protocol)?;
            return self.probe(join(
                base,
                &format!("https://weltn24sfthumb-a.akamaihd.net/{}{high}.mp4", &c[1]),
            )?);
        }
        if clean.contains(".m3u8") {
            return self.stream();
        }
        Ok(None)
    }
    fn live(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        let config = json(
            first(rx!(r"window\.config\s*=\s*(\{.+?\})\s*;\s*</script>"), s)
                .ok_or(Error::Protocol)?,
        )?;
        let id = self.link.fid.clone();
        let mut entry = video_entry(&config["event"]["feed"], &id);
        if entry.is_none()
            && let Some(event) = first(rx!(r"/events/([0-9]+)/"), base.path())
        {
            let account = rx!(r"/accounts/([0-9]+)/events/([0-9]+)")
                .captures_iter(s)
                .find(|c| &c[2] == event)
                .and_then(|c| c.get(1))
                .ok_or(Error::NotFound)?
                .as_str();
            let url = join(
                base,
                &format!(
                    "https://api.new.livestream.com/accounts/{account}/events/{event}/feed.json?id={id}&type=video&newer=1&older=1"
                ),
            )?;
            let (_, body) = self.page(url, None, false)?;
            entry = video_entry(&json(&body)?, &id);
        }
        let data = entry.ok_or(Error::NotFound)?;
        let caption = field(&data, "caption").ok_or(Error::Protocol)?;
        self.info.name = filename(&format!("{id}_{caption}"), None);
        if let Some(path) =
            field(&data, "secure_progressive_url").filter(|x| !x.contains("unsupported.mp4"))
        {
            return self.probe(join(base, path)?);
        }
        field(&data, "secure_m3u8_url").ok_or(Error::Protocol)?;
        self.stream()
    }
    fn pornone(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        if !base.as_str().contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        let name = first(rx!(r#"videoname\s*=\s*'([^']+)'"#), s)
            .or_else(|| {
                first(
                    rx!(r"<title>([^<]+?) - (?:Vporn Video|vPorn.com)</title>"),
                    s,
                )
            })
            .unwrap_or(&self.link.fid);
        self.info.name = filename(name, None);
        let mut found = false;
        for key in [
            "videoUrlHD2",
            "videoUrlMedium2",
            "videoUrlLow2",
            "videoUrlHD",
            "videoUrlMedium",
            "videoUrlLow",
            "downloadUrl",
        ] {
            if let Some(path) = rx!(r#"flashvars\.(\w+)\s*=\s*"(https?://[^"]+)""#)
                .captures_iter(s)
                .find(|c| &c[1] == key)
                .and_then(|c| c.get(2))
            {
                found = true;
                match self.probe(join(base, path.as_str())?) {
                    Err(Error::NotFound | Error::Restricted) => {}
                    result => return result,
                }
            }
        }
        if found {
            return Err(Error::NotFound);
        }
        let path = first(rx!(r#"src="(https://[^"]+\.mp4)"[^>]+label="2160p""#), s)
            .or_else(|| first(rx!(r#"<source src="(https?://[^"]+)""#), s))
            .ok_or(Error::NotFound)?;
        self.probe(join(base, path)?)
    }
    fn clip(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        let title = first(rx!(r"/videos/[0-9]+/([a-z0-9-]+)"), base.path())
            .ok_or(Error::NotFound)?
            .replace('-', " ");
        let files =
            json(first(rx!(r"var\s+gexoFiles\s*=\s*(\{.*?\});"), s).ok_or(Error::Unsupported)?)?;
        let path = files
            .as_object()
            .ok_or(Error::Protocol)?
            .iter()
            .filter_map(|(k, v)| {
                let suffix = first(rx!(r"_([a-z0-9]+)\.(?:mp4|flv)$"), k)?;
                let rank = match suffix {
                    "fhd" => 1080,
                    "hd" => 720,
                    "h" => 540,
                    "p" => 480,
                    "i" => 361,
                    "l" => 360,
                    _ => suffix.trim_end_matches('p').parse().unwrap_or(0),
                };
                Some((rank, field(v, "url")?))
            })
            .max_by_key(|x| x.0)
            .ok_or(Error::Unsupported)?
            .1;
        if !path.starts_with("http") {
            return Err(Error::Unsupported);
        }
        let url = join(base, path)?;
        self.info.name = filename(&title, Some(&url));
        self.probe(url)
    }
    pub(super) fn nrk(&mut self, url: &Url) -> Result<Option<Url>, Error> {
        let path = url.path();
        let clip = first(rx!(r"/([a-z]{4}[0-9]{8})/sesong"), path);
        let page = if clip.is_none() {
            self.page(url.clone(), None, false)?.1
        } else {
            String::new()
        };
        let id = clip
            .or_else(|| first(rx!(r#"data-program-id="([a-z0-9_-]+)""#), &page))
            .ok_or(Error::Protocol)?;
        let host =
            first(rx!(r#"data-psapi-base-url="([^"]+)""#), &page).unwrap_or("https://psapi.nrk.no");
        let mut api = join(url, &format!("{host}/programs/{id}"))?;
        if let Some(key) = first(rx!(r#"data-key="([a-f0-9]{32})""#), &page) {
            api.query_pairs_mut().append_pair("apiKey", key);
        }
        let (endpoint, data) = self.page(api, None, false)?;
        let v = json(&data)?;
        let fallback = self.link.fid.replace('-', " ");
        let series = field(&v, "seriesTitle").unwrap_or(&fallback);
        let season = first(rx!(r"/sesong[-/]([0-9]+)"), path).ok_or(Error::Protocol)?;
        let ep = first(rx!(r"/episode[-/]([0-9]+)"), path).ok_or(Error::Protocol)?;
        let title = field(&v, "title")
            .filter(|t| !t.eq_ignore_ascii_case(series))
            .map(|t| format!(" - {t}"))
            .unwrap_or_default();
        self.info.name = format!("{series}_S{season:0>2}E{ep:0>2}{title}.mp4");
        if self.download
            && !field(&v["availability"], "status")
                .is_some_and(|x| x.eq_ignore_ascii_case("available"))
        {
            return Err(Error::Restricted);
        }
        if self.download {
            let manifest = join(
                &endpoint,
                &format!("/playback/manifest/program/{id}?eea-portability=true"),
            )?;
            let (_, body) = self.page(manifest, None, false)?;
            let details = json(&body)?;
            let assets = details["playable"]["assets"]
                .as_array()
                .ok_or(Error::Protocol)?;
            if !assets.iter().any(|a| {
                matches!(field(a, "format"), Some("HLS" | "HDS")) && field(a, "url").is_some()
            }) {
                return Err(Error::Protocol);
            }
        }
        self.stream()
    }
    fn seven(&mut self, base: &Url, s: &str) -> Result<Option<Url>, Error> {
        if self.download {
            return Err(Error::Unsupported);
        }
        let date = first(
            rx!(r#"property="og:(?:published|modified)_time" content="(\d{4}-\d\d-\d\d)"#),
            s,
        )
        .ok_or(Error::Unsupported)?;
        let brand = base
            .host_str()
            .and_then(|h| h.trim_start_matches("www.").split('.').next())
            .ok_or(Error::InvalidUrl)?;
        let resources = json(
            first(rx!(r#"contentResources?"?\s*[:=]\s*(\[.+?\])"#), s).ok_or(Error::Unsupported)?,
        )?;
        let entry = resources
            .as_array()
            .and_then(|v| {
                v.iter()
                    .find(|item| item.get("id").is_some() && field(item, "contentType").is_some())
            })
            .ok_or(Error::NotFound)?;
        self.info.name = seven_name(entry, date, brand)?;
        Ok(None)
    }
}
fn video_entry(feed: &Value, id: &str) -> Option<Value> {
    feed["data"]
        .as_array()?
        .iter()
        .find(|x| {
            let key = &x["data"]["id"];
            x["type"] == "video" && (key == id || key.as_u64().is_some_and(|n| n.to_string() == id))
        })
        .map(|x| x["data"].clone())
}
fn seven_name(entry: &Value, date: &str, brand: &str) -> Result<String, Error> {
    use std::fmt::Write;
    let mut title = field(entry, "title").ok_or(Error::Protocol)?.to_owned();
    let format = field(entry, "formatName").unwrap_or("null");
    let mut name = format!("{date}_{brand}_{format}");
    if field(entry, "formatName").is_some() {
        name.push('_');
        name.push_str(format);
    }
    if field(entry, "contentType") == Some("full") {
        for (re, reverse) in [
            (rx!(r"Staffel (\d+) Episode (\d+): "), false),
            (rx!(r"Episode (\d+) - Staffel (\d+)"), true),
            (rx!(r"Staffel (\d+) - Episode (\d+)"), false),
        ] {
            if let Some(c) = re.captures(&title) {
                let (season, episode) = if reverse {
                    (&c[2], &c[1])
                } else {
                    (&c[1], &c[2])
                };
                write!(name, "_S{season:0>2}E{episode:0>2}").map_err(|_| Error::Protocol)?;
                title = rx!(r"Folge \d+")
                    .replace_all(&title.replace(&c[0], ""), "")
                    .into_owned();
                break;
            }
        }
    }
    if !title.trim().is_empty() {
        name.push_str(" - ");
        name.push_str(&title);
    }
    name.push_str(".mp4");
    Ok(name)
}
