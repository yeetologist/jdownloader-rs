use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, first, header, pages, parse_json, rx, size, string,
};
fn quality(s: &str) -> u32 {
    if s.contains("4K") {
        2160
    } else {
        first(rx!(r"(\d+)"), s)
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    }
}
fn sources(s: &str) -> Option<&str> {
    let entries = rx!(r#"\{[^{}]*(?:file|src)['"]?\s*:[^{}]*\}|<(?:source|video)\b[^>]*>"#);
    entries
        .find_iter(s)
        .filter_map(|e| {
            let src = first(
                rx!(r#"(?:file|src)['"]?\s*[:=]\s*['"]([^'"]+)"#),
                e.as_str(),
            )?;
            let label = first(
                rx!(r#"(?:label|desc|res)['"]?\s*[:=]\s*['"]?([^'", >}]+)"#),
                e.as_str(),
            )
            .unwrap_or("");
            Some((quality(label), src))
        })
        .max_by_key(|p| p.0)
        .map(|p| p.1)
        .or_else(|| {
            first(
                rx!(r#"(?:videoFile|file|hlsAuto|sources)['"]?\s*[:=]\s*\[?\s*['"]([^'"]+)"#),
                s,
            )
        })
}
impl Visit<'_> {
    pub(super) fn video(&mut self) -> Result<Option<Url>, Error> {
        if self.link.site != "porndig.com" {
            let mut headers = HeaderMap::new();
            headers.append(
                header::SET_COOKIE,
                HeaderValue::from_static("age_verification=1; Path=/"),
            );
            headers.append(
                header::SET_COOKIE,
                HeaderValue::from_static("wspop=1; Path=/"),
            );
            if self.link.site == "bigcamtube.com" {
                headers.append(
                    header::SET_COOKIE,
                    HeaderValue::from_static("age_verify=1; Path=/"),
                );
            }
            self.cookies.absorb(&self.link.url, &headers);
        }
        let (_, mut s) = self.page(self.link.url.clone())?;
        pages::errors(&s)?;
        let slug = self
            .link
            .url
            .path()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .ok_or(Error::InvalidUrl)?
            .trim_end_matches(".html");
        let slug = if self.link.site == "porndig.com" {
            slug.replace('-', " ")
        } else {
            rx!(r"^\d+-|-\d+$").replace_all(slug, "").replace('-', " ")
        };
        self.info.name = format!("{slug}.mp4");
        if self.link.site == "porndig.com" {
            let official = rx!(
                r#"<a href=['"]([^'"]+/download/[^'"]+)['"][^>]*>\s*<span class=['"]link_name['"]>\s*([^<]+)(.*?)</a>"#
            );
            let best = official
                .captures_iter(&s)
                .filter_map(|c| {
                    let bytes = size(first(rx!(r#"file_size['"]>([^<]+)"#), &c[3])?, None)?;
                    Some((bytes, c.get(1)?.as_str()))
                })
                .max_by_key(|p| p.0);
            if let Some((bytes, src)) = best {
                self.info.size = Some(bytes);
                return self.target(src);
            }
            if let Some(src) = first(rx!(r#"<iframe[^>]*src=['"]([^'"]+player/[^'"]+)"#), &s) {
                s = self.page(self.join(src)?)?.1;
                pages::errors(&s)?;
            }
        } else {
            let title = first(rx!(r"<title>([^<]+?) (?:-|at) [^<]+</title>"), &s)
                .or_else(|| first(rx!(r#"og:title['"][^>]*content=['"]([^'"]+)"#), &s))
                .or_else(|| first(rx!(r#"<div id=['"]maincolumn2['"]>\s*<h1>([^<]+)"#), &s));
            if let Some(t) = title {
                self.info.name = format!("{}.mp4", t.trim().trim_end_matches(".mp4"));
            }
            if !self.download {
                return Ok(None);
            }
        }
        let clean = s.replace("\\/", "/");
        self.target(sources(&clean).ok_or(Error::Protocol)?)
    }
    pub(super) fn veoh(&mut self) -> Result<Option<Url>, Error> {
        let (_, s) = self.page(self.join(&format!(
            "https://www.veoh.com/watch/getVideo/{}",
            self.link.fid
        ))?)?;
        let data = parse_json(&s)?;
        if !data["error"].is_null() && data["error"] != "null" {
            return Err(Error::NotFound);
        }
        let title = data["title"].as_str().unwrap_or(&self.link.fid);
        let ext = title
            .rsplit_once('.')
            .map(|p| p.1)
            .filter(|s| s.len() <= 4 && s.parse::<u64>().is_err())
            .unwrap_or("mp4");
        self.info.name = format!("{title}.{ext}");
        if !self.download {
            return Ok(None);
        }
        for key in ["HQ", "Regular"] {
            for v in [&data["src"][key], &data[key]] {
                if let Ok(src) = string(v) {
                    return self.target(src);
                }
            }
        }
        Err(Error::Unsupported)
    }
    pub(super) fn viz(&mut self) -> Result<Option<Url>, Error> {
        let mut parts = self.link.fid.split('_');
        let (Some(id), Some(page), Some(index)) = (parts.next(), parts.next(), parts.next()) else {
            return Err(Error::InvalidUrl);
        };
        let url=self.join(&format!("https://www.viz.com/manga/get_manga_url?manga_id={id}&page={index}&device_id=3&loadermax=1"))?;
        self.info.name = format!("{id}_{page}.jpg");
        let suffix = format!("{page}.jpg");
        let home = self.join("https://www.viz.com/")?;
        let mut h = HeaderMap::new();
        h.insert(
            header::SET_COOKIE,
            HeaderValue::from_static("curtain_seen=true; Path=/"),
        );
        self.cookies.absorb(&home, &h);
        pages::errors(&self.page(home)?.1)?;
        let mut headers = HeaderMap::new();
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Error::Protocol)?
            .as_millis();
        headers.insert(
            header::REFERER,
            super::header_value(&format!("https://www.viz.com/assets/reader-{ms}.swf"))?,
        );
        let (_, r) = self.request(url, None, headers)?;
        let s = super::hostweb::read_text(r)?;
        pages::errors(&s)?;
        let clean = s.replace("\\/", "/");
        let src = clean
            .split('"')
            .find(|s| s.starts_with("http") && s.contains(&suffix))
            .or_else(|| clean.starts_with("http").then_some(clean.trim()))
            .ok_or(Error::Protocol)?;
        self.target(src)
    }
    pub(super) fn image(&mut self) -> Result<Option<Url>, Error> {
        if self.link.url.scheme() == "ehentaiarchive"
            || self
                .link
                .url
                .host_str()
                .is_some_and(|h| super::on_domain(h, "exhentai.org"))
        {
            return Err(Error::AccountRequired);
        }
        if self.link.url.path().starts_with("/mpv/") {
            return Err(Error::Unsupported);
        }
        let (_, s) = self.page(self.link.url.clone())?;
        pages::errors(&s)?;
        let src = first(
            rx!(r#"<div id=['"]i3['"]>.*?<img [^>]*src=['"]([^'"]+)"#),
            &s,
        )
        .or_else(|| {
            first(
                rx!(r#"<img [^>]*src=['"]([^'"]{30,}\.(?:jpe?g|png|gif))['"]"#),
                &s,
            )
        })
        .ok_or(Error::Protocol)?;
        let title = first(rx!(r#"<h\d+[^>]*id="gn"[^>]*>([^<]+)"#), &s).or_else(|| {
            first(
                rx!(r"<title>([^<]+?)(?: - E-Hentai Galleries)?</title>"),
                &s,
            )
        });
        let fallback = match (title, self.link.fid.split_once('_')) {
            (Some(name), Some((gallery, page))) => format!("{name}_{gallery}-{page:0>4}.jpg"),
            _ => format!("{}.jpg", self.link.fid),
        };
        self.info.name = first(rx!(r"<div>([^<>]+\.(?:jpe?g|png|gif|webp))\s*::"), &s)
            .map_or(fallback, str::to_owned);
        self.info.size =
            first(rx!(r":: ([^:<>]+)</div><div class=.sn"), &s).and_then(|v| size(v, None));
        self.target(src)
    }
}
