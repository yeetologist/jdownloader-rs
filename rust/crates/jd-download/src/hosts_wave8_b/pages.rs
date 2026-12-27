use super::{
    Error, Response, Url, Visit, first, header, hostweb, is_file, parse_json, rx, string, wait,
};
pub(super) fn errors(s: &str) -> Result<(), Error> {
    if rx!(r"The download of this file has been disabled|This video has been removed|It appears that was deleted|Removed from Boob Inspector|files_deleted|文件不存在或已删除|videoDeletedBox|Der gewünschte Film ist \(zur Zeit\) nicht").is_match(s){
return Err(Error::NotFound)
}
    if rx!(r"premium[ -]only|account required|login required|please log in to download").is_match(s)
    {
        return Err(Error::AccountRequired);
    }
    if rx!(r"g-recaptcha|h-captcha|cf-turnstile|captcha required").is_match(s) {
        return Err(Error::CaptchaRequired);
    }
    if let Some(n) = first(rx!(r"(?:wait|retry after)\s+(\d+)\s*(?:seconds?|s)\b"), s)
        .and_then(|n| n.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"access denied|not available in your country").is_match(s) {
        return Err(Error::Restricted);
    }
    Ok(())
}
pub(super) fn text(r: Response) -> Result<String, Error> {
    let s = hostweb::read_text(r)?;
    errors(&s)?;
    Ok(s)
}

pub(super) fn extension(name: &str, ext: &str) -> String {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
        name.to_owned()
    } else {
        format!("{name}.{ext}")
    }
}
impl Visit<'_> {
    pub(super) fn resolve(&mut self) -> Result<Option<Url>, Error> {
        let (url, s) = self.page(self.link.url.clone())?;
        let fid = &self.link.fid;
        let site = self.link.site;
        let offline = match site {
            "freetp.org" => s.encode_utf16().take(200).count() < 200,
            "nubilefilms.com" | "unkn0wn.cloud" | "transfiles.ru" => !url.as_str().contains(fid),
            "vdisk.weibo.com" => !is_file(url.as_str()),
            "picstate.com" => !url.path().contains("/view") || !s.contains("image_container"),
            "free18.net" => rx!(r#"URL=http://www\.free18\.net/["']"#).is_match(&s),
            _ => false,
        };
        if offline {
            return Err(Error::NotFound);
        }
        let target = match site {
            "bestcam.tv" | "dctp.tv" | "pornez.net" => return self.stream(&url, &s),
            "nubilefilms.com"
            | "manhub.com"
            | "boobinspector.com"
            | "collectionofbestporn.com"
            | "free18.net" => self.video(&s)?,
            "vidble.com" | "picstate.com" => self.image(&s)?,
            _ => return self.data(&s),
        };
        if let Some(u) = &target
            && site != "free18.net"
        {
            self.probe(u.clone())?;
        }
        Ok(target)
    }
    fn probe(&mut self, url: Url) -> Result<(), Error> {
        let (url, r) = self.request(url, None, super::HeaderMap::new())?;
        if rx!(r"\.(m3u8|mpd)$").is_match(url.path()) {
            return Err(Error::Unsupported);
        }
        let mime = r
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|s| s.to_str().ok())
            .unwrap_or_default();
        if mime.contains("html") {
            let html = hostweb::read_text(r)?;
            errors(&html)?;
            return match self.link.site {
                "picstate.com" | "vidble.com" if self.download => Err(wait(600)),
                "picstate.com" | "vidble.com" => Ok(()),
                _ => Err(Error::NotFound),
            };
        }
        if mime.contains("mpegurl") || mime.contains("dash+xml") {
            return Err(Error::Unsupported);
        }
        self.info.size = r
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse().ok());
        Ok(())
    }
    fn stream(&mut self, url: &Url, s: &str) -> Result<Option<Url>, Error> {
        self.info.name = match self.link.site {
            "bestcam.tv" => format!(
                "{}.mp4",
                first(
                    rx!(r#"class=["']breadcrumb-item active["'][^>]*>([^<]+)"#),
                    s
                )
                .or_else(|| og_title(s))
                .unwrap_or(&self.link.fid)
                .trim()
            ),
            "pornez.net" => {
                let slug = |u: &Url| {
                    first(rx!(r"^/video[a-z0-9_]+/([a-z0-9_-]+)"), u.path())
                        .map(|v| v.replace('-', " "))
                };
                let title = slug(url)
                    .or_else(|| slug(&self.link.url))
                    .unwrap_or_else(|| self.link.fid.clone());
                format!("{}.mp4", title.trim())
            }
            _ => {
                let raw = first(rx!(r"window\.__PRELOADED_STATE__\s*=\s*(\{.*?\});"), s)
                    .or_else(|| {
                        first(
                            rx!(r#"type=["']application/json["'][^>]*>(.*?)</script>"#),
                            s,
                        )
                    })
                    .ok_or(Error::Protocol)?;
                let v = parse_json(raw)?;
                let item = v
                    .pointer("/ivms/media_items/0")
                    .filter(|v| !v.is_null())
                    .or_else(|| v.pointer("/props/pageProps/media"))
                    .ok_or(Error::Protocol)?;
                let date = string(&item["airdate"])
                    .or_else(|_| string(&item["web_airdate"]))
                    .unwrap_or_default();
                format!("{date}_dctpTV_{}.mp4", string(&item["title"])?)
            }
        };
        if self.download {
            Err(Error::Unsupported)
        } else {
            Ok(None)
        }
    }
    fn image(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let mut title = self.link.fid.as_str();
        let (src, default) = if self.link.site == "vidble.com" {
            (
                first(
                    rx!(r#"property=["']og:image["']\s+content=["']([^"']+)"#),
                    s,
                ),
                "png",
            )
        } else {
            let src = first(
                rx!(r#"["'](https?://[^/"']+/files/[a-z0-9_-]+/[^"']+)["']"#),
                s,
            )
            .or_else(|| {
                let c = rx!(r#"<img\s+src=["'](https?://[^"']+)["']\s+alt=["']([^"']+)"#)
                    .captures(s)?;
                title = c.get(2)?.as_str();
                Some(c.get(1)?.as_str())
            });
            (src, "jpg")
        };
        let target = src.map(|u| self.target(u)).transpose()?.flatten();
        self.info.name = extension(title, ext(target.as_ref(), default));
        Ok(target)
    }
    fn video(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let packed = if self.link.site == "free18.net" {
            unpack(s)
        } else {
            None
        };
        let (title, src) = match self.link.site {
            "nubilefilms.com" => {
                let trailer = rx!(r#"<video\s+id=["']tubeThumbVideo_([0-9]+)[^>]*>.*?</video>"#)
                    .captures_iter(s)
                    .any(|c| c.get(1).is_some_and(|v| v.as_str() == fid));
                let src = trailer.then(|| source(s)).flatten();
                if self.download && src.is_none() {
                    return Err(Error::AccountRequired);
                }
                (og_title(s).unwrap_or(fid), src)
            }
            "free18.net" => {
                let title = first(rx!(r#"<h1 class=["']wat_title["']>([^<]+)"#), s)
                    .or_else(|| first(rx!(r"<title>([^<]+)- Www\.Free18\.Net</title>"), s))
                    .unwrap_or(fid);
                let src = packed
                    .as_deref()
                    .or_else(|| first(rx!(r#"src=["'](https?://[^"']+\.mp4)["']"#), s));
                if self.download
                    && src.is_none()
                    && rx!(r#"<source[^>]*src=""[^>]*type="video/mp4""#).is_match(s)
                {
                    return Err(Error::Unsupported);
                }
                (title, src)
            }
            "boobinspector.com" => {
                let src = first(rx!(r#""low"\s*:\s*"(http://[^"]+)""#), s)
                    .or_else(|| first(rx!(r#""\d{3}p"\s*:\s*"(https?://[^"]+)""#), s));
                if self.download && src.is_none() {
                    return Err(Error::RateLimited(None));
                }
                (first(rx!(r"<title>([^<]+)</title>"), s).unwrap_or(fid), src)
            }
            "manhub.com" => {
                let title = first(rx!(r#"<h2 class=["']h2-head["']>([^<]+)"#), s)
                    .or_else(|| first(rx!(r"<title>([^<]+) \| Man Hub &trade;</title>"), s));
                let src = first(
                    rx!(r#"['"](?:file|video)['"]\s*:\s*['"](https?://[^"']+)"#),
                    s,
                )
                .or_else(|| first(rx!(r#"file:\s*"(https?://[^"]+)"#), s))
                .or_else(|| source(s))
                .or_else(|| first(rx!(r#"var url\s*=\s*"(https?://[^"]+)"#), s));
                (
                    title.ok_or(Error::Protocol)?,
                    Some(src.ok_or(Error::Protocol)?),
                )
            }
            _ => {
                let title =
                    first(rx!(r#"class=["']header icon1["']>\s*<h1>([^<]+)"#), s).or_else(|| {
                        first(
                            rx!(r"<title>([^<]+)- Collection Of Best Porn - HD Porn Tube</title>"),
                            s,
                        )
                    });
                (
                    title.ok_or(Error::Protocol)?,
                    Some(quality(s).ok_or(Error::Protocol)?),
                )
            }
        };
        let target = src
            .map(|u| {
                if u.starts_with("//") {
                    self.target(&format!("https:{u}"))
                } else {
                    self.target(u)
                }
            })
            .transpose()?
            .flatten();
        let suffix = ext(target.as_ref(), "mp4");
        self.info.name = match self.link.site {
            "free18.net" | "boobinspector.com" => format!("{}.mp4", title.trim()),
            "nubilefilms.com" if !matches!(suffix, "mp4" | "flv") || og_title(s).is_none() => {
                extension(title, "mp4")
            }
            _ => extension(title, suffix),
        };
        Ok(target)
    }
}
fn og_title(s: &str) -> Option<&str> {
    first(rx!(r#"property=["']og:title["']\s+content="([^"]+)""#), s)
        .or_else(|| first(rx!(r#"content="([^"]+)"\s+property=["']og:title["']"#), s))
}
fn source(s: &str) -> Option<&str> {
    first(
        rx!(r#"<source\s+src=["']((?:https?:)?//[^"']+)["'][^>]*type=["']video/(?:mp4|flv)["']"#),
        s,
    )
}
fn ext<'a>(u: Option<&'a Url>, default: &'a str) -> &'a str {
    u.and_then(|u| first(rx!(r"\.([a-z0-9]{2,5})$"), u.path()))
        .unwrap_or(default)
}
fn quality(s: &str) -> Option<&str> {
    let sources =
        rx!(r#"<source\s+src=["'](https?://[^"']+)["'][^>]*\bres=["'](1080|720|540|360|240)["']"#);
    let labels = rx!(r#"file:\s*["'](https?://[^"']+)["'],\s*label:\s*["'](HD|SD)["']"#);
    for (re, order) in [
        (sources, &["1080", "720", "540", "360", "240"][..]),
        (labels, &["HD", "SD"][..]),
    ] {
        for q in order {
            if let Some(c) = re
                .captures_iter(s)
                .find(|c| c.get(2).is_some_and(|v| v.as_str() == *q))
            {
                return Some(c.get(1)?.as_str());
            }
        }
    }
    first(rx!(r#"(https?://[a-z0-9.-]+/dl/[^<>"'&]+)"#), s)
}
fn unpack(s: &str) -> Option<String> {
    rx!(r"p\}\('(.+?)',(\d+),(\d+),'([^']+)'\.split\('\|'\)")
        .captures_iter(s)
        .take(8)
        .find_map(|c| {
            if c.get(0)?.len() > 16384 {
                return None;
            }
            let p = c.get(1)?.as_str().replace('\\', "");
            let base = c.get(2)?.as_str().parse().ok()?;
            let n: usize = c.get(3)?.as_str().parse().ok()?;
            if !(2..=36).contains(&base) || n > 512 {
                return None;
            }
            let words: Vec<_> = c.get(4)?.as_str().split('|').collect();
            let mut out = String::new();
            let mut start = 0;
            for m in rx!(r"\b[a-z0-9]+\b").find_iter(&p) {
                out.push_str(p.get(start..m.start())?);
                let word = usize::from_str_radix(m.as_str(), base)
                    .ok()
                    .filter(|i| *i < n)
                    .and_then(|i| words.get(i))
                    .filter(|w| !w.is_empty())
                    .copied()
                    .unwrap_or(m.as_str());
                out.push_str(word);
                if out.len() > 65536 {
                    return None;
                }
                start = m.end();
            }
            out.push_str(p.get(start..)?);
            first(rx!(r#""(https?://[^"]+)""#), &out).map(str::to_owned)
        })
}
