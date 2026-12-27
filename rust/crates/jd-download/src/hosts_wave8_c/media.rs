use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, first, header, hostweb, is_file, join, pages, rx,
    size,
};
pub(super) fn title(b: &str) -> Option<&str> {
    first(rx!(r#"og:title["']\s+content=["']([^"']+)"#), b)
}
fn source(b: &str) -> Option<&str> {
    first(rx!(r#"<source\b[^>]*?\bsrc\s*=\s*["']?([^\s"'<>]+)"#), b)
}
fn preferred<'a>(
    b: &'a str,
    order: &[&str],
    pattern: &'a hostweb::text::Pattern,
) -> Option<&'a str> {
    pattern
        .captures_iter(b)
        .filter_map(|c| {
            let q = c.get(1)?.as_str();
            Some((
                order.iter().position(|s| s.eq_ignore_ascii_case(q))?,
                c.get(2)?.as_str(),
            ))
        })
        .min_by_key(|p| p.0)
        .map(|p| p.1)
}
fn filename(name: &str, ext: &str) -> String {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        name.to_owned()
    } else {
        format!("{name}.{ext}")
    }
}
fn extension(path: Option<&str>) -> &str {
    path.and_then(|p| first(rx!(r"\.([a-z0-9]{2,5})(?:[?#]|$)"), p))
        .unwrap_or("mp4")
}
impl Visit<'_> {
    pub(super) fn video(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let path = match self.link.site {
            "poopeegirls.com" => {
                let name=first(rx!(r"<title>([^<]+?)- Pooping and pissing girls, scat porn videos\. PooPeeGirls\.Com</title>"),b).unwrap_or(fid);
                let p = first(rx!(r#"['"](?:file|video)['"]\s*:\s*['"](http[^"']+)"#), b)
                    .or_else(|| first(rx!(r#"(?:file|url):\s*['"](http[^"']+)"#), b))
                    .or_else(|| source(b))
                    .or_else(|| first(rx!(r#"og:video["']\s+content=["']([^"']+)"#), b))
                    .or_else(|| first(rx!(r#"<video[^>]+src=["']([^"']+)"#), b))
                    .or_else(|| first(rx!(r#"(https?://cdn\.poopeegirls\.com/[^<>"'\s]+)"#), b));
                self.info.name = filename(name, extension(p));
                p
            }
            "fuqer.com" => {
                let slug = first(
                    rx!(r"/videos/([a-z0-9-]+)-[0-9]+\.html"),
                    self.link.url.path(),
                )
                .or_else(|| {
                    rx!(r"/videos/([a-z0-9-]+)-([0-9]+)\.html")
                        .captures_iter(b)
                        .find_map(|c| (c.get(2)?.as_str() == fid).then_some(c.get(1)?.as_str()))
                })
                .unwrap_or(fid);
                self.info.name = filename(&slug.replace('-', " "), "mp4");
                first(
                    rx!(r#"<source\s+src=["']([^"']+)["'][^>]*type=["']video/mp4"#),
                    b,
                )
            }
            "moviefap.com" => return self.movie(base, b),
            "freefuckvidz.com" => {
                if !is_file(base.as_str()) {
                    return Err(Error::NotFound);
                }
                let name = first(
                    rx!(r#"(?:class="content player clearfix">|>Embed</a></span>)\s*<h1>([^<]+)"#),
                    b,
                )
                .or_else(|| first(rx!(r"<title>([^<]+)"), b))
                .ok_or(Error::Protocol)?;
                self.info.name = format!("{}.mp4", name.trim());
                preferred(
                    b,
                    &["720p", "480p", "360p", "240p", "med", "low", "trailer"],
                    rx!(r#""([a-z0-9]+)"\s*(?:,\s*url)?\s*:\s*"([^"]+)""#),
                )
            }
            "pstream.net" => {
                self.info.name = filename(title(b).ok_or(Error::Protocol)?, "mp4");
                self.info.size =
                    first(rx!(r"File Size:<br>\s*([^<]+)"), b).and_then(|v| size(v, None));
                return if self.download {
                    Err(Error::Unsupported)
                } else {
                    Ok(None)
                };
            }
            "ancensored.com" => return self.clip(base, b),
            "pornziz.com" | "xnhub.com" => return self.frames(base, b),
            _ => return self.fembed(base, b),
        };
        if path.is_none() && self.download && b.contains(".m3u8") {
            return Err(Error::Unsupported);
        }
        path.map(|p| join(base, p)).transpose()
    }
    fn movie(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let private = b.contains("This video is set to private");
        if private && self.download {
            return Err(Error::AccountRequired);
        }
        let name = first(rx!(r#"id="view_title">\s*<h1>([^<]+)"#), b)
            .or_else(|| first(rx!(r#"id="title" name="title" value="([^"]+)"#), b))
            .unwrap_or(&self.link.fid)
            .to_owned();
        let config = first(rx!(r#"flashvars\.config\s*=\s*escape\("([^"]+)"#), b)
            .or_else(|| first(rx!(r#"id="config1" name="config1" value="([^"]+)"#), b));
        let target = if base.path().contains("embedding_feed") {
            first(rx!(r"<file>([^<]+)</file>"), b)
                .map(|p| join(base, p))
                .transpose()?
        } else if let Some(c) = config.filter(|_| !private) {
            let (u, xml) = self.page(join(base, c)?)?;
            if xml.len() < 30 {
                return Err(Error::NotFound);
            }
            preferred(
                &xml,
                &["1080p", "720p", "360p", "240p"],
                rx!(r"<res>([0-9]+p)</res>\s*<videoLink>([^<]+)"),
            )
            .or_else(|| first(rx!(r"<videoLink>([^<]+)"), &xml))
            .map(|p| join(&u, p))
            .transpose()?
        } else {
            None
        };
        let ext = extension(target.as_ref().map(Url::path));
        let ext = if target.is_none() || ext == "fid" || ext.len() > 4 {
            "flv"
        } else {
            ext
        };
        self.info.name = filename(&name, ext);
        Ok(target)
    }
    fn clip(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        if !base.path().contains("/clip/") {
            return Err(Error::NotFound);
        }
        let mut parts = self.link.url.path().split('/').skip(2);
        let name = parts.next().ok_or(Error::Protocol)?.replace('-', " ");
        let user = parts.next().ok_or(Error::Protocol)?.replace('-', " ");
        self.info.name = format!("{} - {}.mp4", user.trim(), name.trim());
        let mut path = first(rx!(r#""([a-z0-9_-]+\.php\?file=[^"]+)""#), b)
            .or_else(|| source(b))
            .ok_or(Error::Protocol)?
            .to_owned();
        if let Some(hash) = first(rx!(r#"data:\s*\{\s*hash:\s*['"]([a-f0-9]+)"#), b) {
            let mut h = HeaderMap::new();
            h.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
            h.insert(
                header::ACCEPT,
                HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
            );
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-www-form-urlencoded; charset=UTF-8"),
            );
            let r = self.request(
                &join(base, "/video/get-link")?,
                Some(format!("hash={hash}")),
                h,
            )?;
            let text = hostweb::read_text(r)?;
            pages::errors(self.link.site, &text)?;
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
                && let Some(src) = json["src"].as_str()
            {
                src.clone_into(&mut path);
            }
        }
        join(base, &path).map(Some)
    }
    fn frames(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let frame = first(
            rx!(r#"<iframe[^>]+src=["'](https?://(?:www\.)?xnhub\.com/embed/[0-9]+)["']"#),
            b,
        );
        let (base, b) = if let Some(p) = frame {
            self.page(join(base, p)?)?
        } else {
            (base.clone(), b.to_owned())
        };
        let fallback =
            first(rx!(r"/video/([^/]+)\.html"), self.link.url.path()).unwrap_or(&self.link.fid);
        self.info.name = filename(title(&b).unwrap_or(fallback), "mp4");
        if let Some(src) = source(&b) {
            return join(&base, src).map(Some);
        }
        let inner = first(
            rx!(r#"<iframe[^>]+src=["']([^"']+)["'][^>]+allowfullscreen"#),
            &b,
        )
        .ok_or(Error::Protocol)?;
        let (u, html) = self.page(join(&base, inner)?)?;
        let src = source(&html).ok_or(if html.len() <= 100 {
            Error::Unsupported
        } else {
            Error::Protocol
        })?;
        join(&u, src).map(Some)
    }
    fn fembed(&mut self, base: &Url, b: &str) -> Result<Option<Url>, Error> {
        let label = self
            .link
            .url
            .fragment()
            .and_then(|s| s.strip_prefix("label="))
            .ok_or(Error::Unsupported)?
            .to_owned();
        let fid = self.link.fid.clone();
        let page = if base.path().starts_with("/v/") {
            self.page(join(base, &format!("/f/{fid}"))?)?.1
        } else {
            String::new()
        };
        let re = rx!(r"<title>\s*([^<]*?)\s*(?:-\s*Free\s*download)?\s*</title>");
        let name = first(re, &page).or_else(|| first(re, b)).unwrap_or(&fid);
        let mut found = false;
        for tag in rx!(r"<source\s+[^>]+>").find_iter(b) {
            let tag = tag.as_str();
            if let (Some(src), Some(ext)) = (
                source(tag),
                first(rx!(r#"type=["']?video/([a-z0-9]+)"#), tag),
            ) {
                found = true;
                if first(rx!(r#"title=["']([0-9]+p)"#), tag).unwrap_or("1080p") == label {
                    self.info.name = format!("{name}-{label}.{ext}");
                    return join(base, src).map(Some);
                }
            }
        }
        if found {
            return Err(Error::NotFound);
        }
        if self.link.site == "fileone.tv" {
            return Err(Error::Unsupported);
        }
        let api = join(base, &format!("/api/source/{fid}"))?;
        let r = self.request(&api, Some(String::new()), HeaderMap::new())?;
        let text = hostweb::read_text(r)?;
        pages::errors(self.link.site, &text)?;
        let json: serde_json::Value = serde_json::from_str(&text).map_err(|_| Error::Protocol)?;
        if json["success"] != true {
            return Err(Error::NotFound);
        }
        let parsed;
        let data = if let Some(s) = json["data"].as_str() {
            parsed = serde_json::from_str::<serde_json::Value>(s).map_err(|_| Error::Protocol)?;
            &parsed
        } else {
            &json["data"]
        };
        let item = data
            .as_array()
            .and_then(|a| a.iter().find(|v| v["label"] == label))
            .ok_or(Error::NotFound)?;
        let ext = item["type"].as_str().unwrap_or("mp4");
        self.info.name = format!("{name}-{label}.{ext}");
        let path = item["file"].as_str().ok_or(Error::Protocol)?;
        let mut base = base.clone();
        if path.starts_with('/') {
            base.set_host(Some(&format!("www.{}", self.link.site)))
                .map_err(|_| Error::InvalidUrl)?;
        }
        join(&base, path).map(Some)
    }
}
