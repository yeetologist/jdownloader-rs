use super::{
    Error, Url, Visit, first,
    pages::{self, field, og},
    rx, url_name,
};
impl Visit<'_> {
    pub(super) fn gopro(&mut self, id: &str) -> Result<Option<Url>, Error> {
        let mut parts = id.split('/');
        let media = parts.next().ok_or(Error::InvalidUrl)?;
        let variant = parts.next().ok_or(Error::InvalidUrl)?;
        let base = format!("https://api.gopro.com/media/{media}");
        let meta = self.api_json(&base)?;
        let v = self.api_json(&format!("{base}/download"))?;
        let embedded = &v["_embedded"];
        let digits = meta["item_count"].as_u64().unwrap_or(1).to_string().len();
        let numbered = variant.parse::<u64>().ok().and_then(|index| {
            embedded["files"]
                .as_array()?
                .iter()
                .find(|item| item["item_number"] == index)
        });
        let source = numbered
            .or_else(|| {
                embedded["variations"].as_array()?.iter().find(|item| {
                    let label = item["label"].as_str().unwrap_or_default();
                    label == variant
                        || (variant == "source" && matches!(label, "concat" | "baked_source"))
                        || item["item_number"]
                            .as_u64()
                            .is_some_and(|n| variant == format!("{label}_{n:0digits$}"))
                })
            })
            .or_else(|| {
                embedded["sidecar_files"]
                    .as_array()?
                    .iter()
                    .find(|item| item["label"] == variant)
            })
            .ok_or(Error::NotFound)?;
        let src = field(source, "url")?;
        self.info.name = meta["filename"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| url_name(src.split('?').next()?.rsplit('/').next()?))
            .ok_or(Error::Protocol)?;
        self.probe = true;
        self.target(src)
    }
    pub(super) fn foundry(&mut self, mut u: Url, id: &str) -> Result<Option<Url>, Error> {
        u.set_query(Some("enterAgree=1&size=0"));
        if u.path().starts_with("/stories/") {
            let title = u
                .path_segments()
                .and_then(Iterator::last)
                .ok_or(Error::Protocol)?;
            self.info.name = format!("{id}_{title}");
            self.probe = true;
            return self.target(u.as_str());
        }
        let h = self.page(u)?;
        let title = self
            .link
            .url
            .path()
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?;
        let src = first(rx!(r#"["'](//pictures\.hentai-foundry\.com/[^"']+)"#), &h)
            .ok_or(Error::Protocol)?;
        let ext = first(rx!(r"(\.[a-z]{3,5})(?:\?.*)?$"), src).unwrap_or(".jpg");
        self.info.name = format!("{title}_{id}{ext}");
        self.target(src)
    }
    pub(super) fn freeview(&mut self, mut h: String, id: &str) -> Result<Option<Url>, Error> {
        if h.contains("404 Error Page") {
            return Err(Error::NotFound);
        }
        if self.link.url.path().starts_with("/embed/") {
            let path = rx!(r#"(?:https?://[^/"'<> ]+)?/videos?/[0-9]+/[a-z0-9-]+"#)
                .find_iter(&h)
                .map(|m| m.as_str())
                .find(|s| s.contains(&format!("/{id}/")))
                .ok_or(Error::NotFound)?;
            h = self.page(self.link.url.join(path).map_err(|_| Error::Protocol)?)?;
            if h.contains("404 Error Page") {
                return Err(Error::NotFound);
            }
        }
        let slug = self
            .link
            .url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?;
        self.info.name = format!("{}.mp4", slug.replace('-', " ").trim());
        let src = first(
            rx!(r#"<source\s+src=["']([^"']+)["'][^>]*type=["']video/mp4"#),
            &h,
        )
        .or_else(|| first(rx!(r#""contentUrl"\s*:\s*"([^"]+)"#), &h));
        if let Some(s) = src {
            self.probe = !self.download;
            return self.target(&s.replace("\\/", "/"));
        }
        if !self.download {
            return Ok(None);
        }
        if h.contains("sponsor") && h.contains("VISIT OFFICIAL SITE") {
            return Err(Error::AccountRequired);
        }
        if h.contains(".m3u8") || h.contains(".mpd") {
            return Err(Error::Unsupported);
        }
        Err(Error::Protocol)
    }
    pub(super) fn dude(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if h.contains("404 - Sorry, nothing found") {
            return Err(Error::NotFound);
        }
        let title=first(rx!(r#"(?:og:(?:title|description)["']\s+content=["']|<title>)\s*([^<"]+?)\s*(?:\||-)\s*Hentaidude\.com"#),h).unwrap_or("0");
        self.info.name = format!("{title}.mp4");
        let c=rx!(r#"action:\s*['"]msv-get-sources['"],\s*id:\s*['"]([0-9]+)['"],\s*nonce:\s*['"]([a-f0-9]+)['"]"#).captures(h).ok_or(Error::Protocol)?;
        let body = format!(
            "action=msv-get-sources&id={}&nonce={}",
            c.get(1).ok_or(Error::Protocol)?.as_str(),
            c.get(2).ok_or(Error::Protocol)?.as_str()
        );
        let u = self
            .link
            .url
            .join("/wp-admin/admin-ajax.php")
            .map_err(|_| Error::Protocol)?;
        let text = self.form(&u, body)?.replace("\\/", "/");
        pages::errors(&text)?;
        let src = first(
            rx!(r#"(https?://cdn[0-9]+\.hentaidude\.com/index[^"'<>\s]*)"#),
            &text,
        )
        .ok_or(Error::Protocol)?;
        self.probe = true;
        self.target(src)
    }
    pub(super) fn imagefap(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if h.contains("/captcha.php") {
            return Err(Error::CaptchaRequired);
        }
        if self.link.url.path() == "/video.php" {
            if h.contains("00:00</td>") || !h.contains("vid_duration") {
                return Err(Error::NotFound);
            }
            let title = first(rx!(r">Title:</td>\s*<td[^>]*>([^<]+)"), h).ok_or(Error::Protocol)?;
            self.info.name = format!("{title}.mp4");
            if !self.download {
                return Ok(None);
            }
            let config = first(
                rx!(r#"(?:flashvars\.config\s*=\s*escape\(|url\s*:\s*)["'](https?://[^"']+)"#),
                h,
            )
            .ok_or(Error::Protocol)?;
            let xml = self.page(
                self.link
                    .url
                    .join(&super::decode(config))
                    .map_err(|_| Error::Protocol)?,
            )?;
            let src = rx!(r"<videoLink>(https?://[^<]+)</videoLink>")
                .captures_iter(&xml)
                .filter_map(|c| c.get(1).map(|m| m.as_str()))
                .max_by_key(|s| {
                    first(rx!(r"-([0-9]+)p\."), s)
                        .and_then(|p| p.parse::<u32>().ok())
                        .unwrap_or_default()
                })
                .ok_or(Error::Protocol)?;
            self.target(src)
        } else {
            if h.contains("The image you are trying to access does not exist") {
                return Err(Error::NotFound);
            }
            let title = first(
                rx!(r"<title>\s*([^<]+?)\s+(?:in gallery|uploaded by|Porn Pic)"),
                h,
            )
            .unwrap_or(id);
            self.info.name = if title.contains('.') {
                title.to_owned()
            } else {
                format!("{title}.jpg")
            };
            if !self.download {
                return Ok(None);
            }
            let src = rx!(r#"https?://[^/"'\s]+/images/full/[^"'<>\s]+"#)
                .find_iter(h)
                .map(|m| m.as_str())
                .find(|s| s.contains(id))
                .ok_or(Error::Unsupported)?;
            self.target(src)
        }
    }
    pub(super) fn facebook(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        if h.contains("This content isn't available") {
            return Err(Error::NotFound);
        }
        if self.link.url.path().starts_with("/login") {
            return Err(Error::AccountRequired);
        }
        let photo = self.link.key.ends_with("/photo");
        let title = og(h).unwrap_or(id).trim_end_matches(" | Facebook");
        let ext = if photo { "jpg" } else { "mp4" };
        self.info.name = if title.contains(id) {
            format!("{title}.{ext}")
        } else {
            format!("{title}_{id}.{ext}")
        };
        let src = if photo {
            first(rx!(r#"og:image["']\s+content=["']([^"']+)"#), h)
        } else {
            first(
                rx!(r#""(?:browser_native_hd_url|playable_url_quality_hd)"\s*:\s*"([^"]+)""#),
                h,
            )
            .or_else(|| {
                first(
                    rx!(r#""(?:browser_native_sd_url|playable_url)"\s*:\s*"([^"]+)""#),
                    h,
                )
            })
        };
        let Some(src) = src else {
            return Err(if h.contains("dash_manifest") || h.contains(".m3u8") {
                Error::Unsupported
            } else {
                Error::AccountRequired
            });
        };
        self.probe = true;
        self.target(
            &src.replace("\\/", "/")
                .replace("\\u0025", "%")
                .replace("\\u0026", "&"),
        )
    }
}
