use super::{Error, Url, Visit, first, parse_json, rx, size};

fn title(s: &str) -> Option<&str> {
    first(rx!(r"<title>([^<]+)</title>"), s)
}
fn og(s: &str) -> Option<&str> {
    first(
        rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
        s,
    )
}
fn mp4(name: &str) -> String {
    let name = name.trim();
    if name.to_ascii_lowercase().ends_with(".mp4") {
        name.to_owned()
    } else {
        format!("{name}.mp4")
    }
}
impl Visit<'_> {
    pub(super) fn video(&mut self, s: &str) -> Result<Option<Url>, Error> {
        self.info.name = mp4(og(s).unwrap_or(&self.link.fid));
        match self.link.site {
            "animegg.org" => self.anime(s),
            "vidguard.to" => self.vidguard(s),
            "whatboyswant.com" => self.wbw(s),
            "realgfporn.com" => self.real(s),
            "teenpornocity.com" => {
                let src = format!("/video/{}/stream", self.link.fid);
                if !s.contains(&src) {
                    return Err(Error::Protocol);
                }
                self.target(&src)
            }
            "xfree.com" => {
                if rx!(r#"mimeType\s*:\s*["']audio"#).is_match(s) {
                    return Err(Error::Unsupported);
                }
                if og(s).is_none()
                    && let Some((_, t)) = self.referer.query_pairs().find(|(k, _)| k == "title")
                {
                    self.info.name = mp4(&t);
                }
                let src = first(
                    rx!(r#"property=["']og:video["']\s+content=["']([^"']+)"#),
                    s,
                )
                .ok_or(Error::Protocol)?;
                self.target(src)
            }
            _ => Err(Error::InvalidUrl),
        }
    }
    fn anime(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let sources = rx!(r"videoSources\s*=\s*(\[.*?\])\s*;");
        let mut html = s.to_owned();
        if !self.referer.path().starts_with("/embed/") {
            let mut found = false;
            for c in rx!(r#"<iframe\s+[^>]*src=["']([^"']*/embed/[0-9]+)["']"#)
                .captures_iter(s)
                .take(32)
            {
                let (url, page) = self.page(self.join(&c[1])?)?;
                if first(sources, &page).is_some_and(|v| v != "[]") {
                    self.referer = url;
                    html = page;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(Error::RateLimited(None));
            }
        }
        if let Some(t) = og(&html) {
            self.info.name = mp4(t);
        }
        let v = parse_json(first(sources, &html).ok_or(Error::Protocol)?)?;
        let entries = v.as_array().ok_or(Error::Protocol)?;
        let best = entries
            .iter()
            .filter_map(|e| {
                let h = first(rx!(r"([0-9]+)p"), e["label"].as_str()?)?
                    .parse::<u32>()
                    .ok()?;
                Some((h, e["file"].as_str()?))
            })
            .max_by_key(|(h, _)| (*h == 1080, *h))
            .ok_or(Error::RateLimited(None))?;
        self.target(best.1)
    }
    fn vidguard(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let name = first(rx!(r"<h4>(?:Download )?([^<]+)</h4>"), s)
            .or_else(|| {
                first(
                    rx!(r#"name=["']twitter:title["']\s+content=["']([^"']+)"#),
                    s,
                )
            })
            .or_else(|| title(s));
        if let Some(n) = name {
            self.info.name = mp4(n);
        }
        self.info.size = first(rx!(r"Download\s*<br\s*/?>([^<]+)"), s).and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        let page;
        let html = if self.referer.path().starts_with("/d/") {
            s
        } else {
            (self.referer, page) = self
                .page(self.join(&format!("/d/{}", self.link.fid))?)
                .map_err(|e| {
                    if e == Error::NotFound {
                        Error::RateLimited(None)
                    } else {
                        e
                    }
                })?;
            &page
        };
        let best = rx!(r#"href=["']([^"']+)["'][^>]*>\s*([0-9]+)p</a>"#)
            .captures_iter(html)
            .filter_map(|c| Some((c[2].parse::<u32>().ok()?, c.get(1)?.as_str())))
            .max_by_key(|(h, _)| *h);
        let src = best
            .map(|(_, s)| s)
            .or_else(|| first(rx!(r#"<a href=["']([^"']+)["'][^>]*>\s*Download"#), html))
            .ok_or(Error::CaptchaRequired)?;
        self.target(src)
    }
    fn real(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if !self.referer.as_str().contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        let slug = self
            .link
            .url
            .path()
            .trim_start_matches("/videos/")
            .rsplit_once('-')
            .map_or(self.link.fid.as_str(), |(n, _)| n);
        let name = first(rx!(r#"<h3 class=["']video_title["']>([^<]+)"#), s)
            .or_else(|| title(s))
            .unwrap_or(slug);
        self.info.name = mp4(name.trim_end_matches(" - Real Girlfriend Porn"));
        let src = [
            rx!(r#"<source\s+[^>]*src=["']([^"']+)"#),
            rx!(r#"['"]file['"]\s*,\s*['"]([^"']+)"#),
            rx!(r#"['"](https?://media[0-9]+\.realgfporn\.com/videos/[^'"]+)"#),
            rx!(r"&file=(https?://[^ ]+?)&height="),
            rx!(r#"name=["']filename["']\s+value=["']([^"']+)"#),
            rx!(r#"file\s*:\s*["']?([^"'\s,}]+)"#),
        ]
        .iter()
        .find_map(|p| first(p, s));
        if src.is_none() && rx!(r"Join [^<]*to watch the full length video").is_match(s) {
            return Err(Error::AccountRequired);
        }
        self.target(src.ok_or(Error::Protocol)?)
    }
    fn wbw(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let p = self.link.url.path();
        let video = first(rx!(r"^/videos/[^/]+/(.+)-[0-9]+$"), p);
        let movie = p.starts_with("/movies/");
        let name = video
            .map(|v| v.replace('-', " "))
            .or_else(|| title(s).map(str::to_owned))
            .or_else(|| first(rx!(r"^/babes/([^/]+)/"), p).map(|n| n.replace('-', " ")))
            .unwrap_or_else(|| self.link.fid.clone());
        let ext = if movie || video.is_some() {
            "mp4"
        } else {
            "jpg"
        };
        self.info.name = format!("{}.{ext}", name.trim().trim_end_matches(" - WhatBoysWant"));
        let src = first(
            rx!(r#"src=["'](/[^"']+)["'][^<]*class=["']img-fluid["']"#),
            s,
        )
        .or_else(|| first(rx!(r#"["'](/stream/videos[^"']+)"#), s));
        if !self.download {
            return Ok(None);
        }
        self.target(src.ok_or(if movie {
            Error::AccountRequired
        } else {
            Error::Protocol
        })?)
    }
}
