use super::{
    Error, HeaderMap, Url, Value, Visit, api::progressive, files::meta, first, hostweb, json,
    links, rx, status, validate,
};

impl Visit<'_> {
    pub(super) fn video(&mut self, s: &str) -> Result<Option<Url>, Error> {
        match self.link.site {
            "naughtymachinima.com" => self.machinima(s),
            "milfzr.com" => self.milfzr(s),
            "boysfood.com" => self.boysfood(s),
            "sextvx.com" => self.sextvx(s),
            "al4a.com" => {
                let slug = first(rx!(r"^/video/(.+)-[0-9]+\.html$"), self.link.url.path())
                    .map(|v| v.replace('-', " "));
                let title = meta(s, "og:title")
                    .or(slug.as_deref())
                    .unwrap_or(&self.link.fid)
                    .to_owned();
                self.named(&title, ".mp4");
                self.source(player(s), s)
            }
            "suno.com" => {
                let id = self.link.fid.clone();
                let title = first(rx!(r"<title>([^<]+)"), s)
                    .unwrap_or(&id)
                    .trim()
                    .trim_end_matches(" | Suno");
                self.named(title, ".mp3");
                if let Some(src) = meta(s, "og:audio") {
                    return self.target(src);
                }
                let hash = id.replace('-', "").to_ascii_lowercase();
                let uuid =
                    rx!(r"^(.{8})(.{4})(.{4})(.{4})(.{12})$").replace_all(&hash, "$1-$2-$3-$4-$5");
                self.target(&format!("https://cdn1.suno.ai/{uuid}.mp3"))
            }
            _ => Err(Error::InvalidUrl),
        }
    }
    fn source(&self, src: Option<&str>, s: &str) -> Result<Option<Url>, Error> {
        if let Some(url) = src {
            return self.target(&url.replace("\\/", "/"));
        }
        if rx!(r"\.(?:m3u8|mpd)\b|#EXTM3U").is_match(s) {
            return Err(Error::Unsupported);
        }
        self.blocked(Error::Protocol)
    }
    fn machinima(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if !self
            .link
            .url
            .path()
            .contains(&format!("/{}", self.link.fid))
        {
            return Err(Error::NotFound);
        }
        let slug = first(rx!(r"^/video/[0-9]+/([^/]+)$"), self.link.url.path())
            .map(|v| v.replace('-', " "));
        let title = slug
            .as_deref()
            .or_else(|| meta(s, "og:title"))
            .or_else(|| first(rx!(r"<title>([^<]+) - Naughty Machinima"), s))
            .unwrap_or(&self.link.fid)
            .to_owned();
        self.named(&title, ".mp4");
        if rx!(r"This is a private video").is_match(s) {
            return self.blocked(Error::AccountRequired);
        }
        let src = rx!(r#"src\s*=\s*["']([^"']*/media/videos/[^"']+\.mp4[^"']*)"#)
            .captures_iter(s)
            .filter_map(|c| c.get(1).map(|v| v.as_str()))
            .filter(|u| u.contains(&self.link.fid))
            .max_by_key(|u| {
                first(rx!(r"_([0-9]+)p\.mp4"), u)
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or_else(|| {
                        if u.contains("/hd/") {
                            720
                        } else if u.contains("/iphone/") {
                            360
                        } else {
                            0
                        }
                    })
            });
        self.source(src, s)
    }
    fn milfzr(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if s.chars().count() < 100 || !links::is_file(self.link.url.as_str()) {
            return Err(Error::NotFound);
        }
        if !self.info.canonical.contains("/?p=")
            && let Some(id) = first(
                rx!(r#"rel=["']shortlink["'][^>]*href=["']https?://[^/]+/\?p=([0-9]+)"#),
                s,
            )
        {
            self.info.id = format!("milfzr.com://{id}");
        }
        let sources = first(rx!(r#"sources["']?\s*:\s*(\[.*?\])"#), s).and_then(|v| json(v).ok());
        let src = sources
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let file = v["file"]
                    .as_str()
                    .filter(|f| !f.is_empty() && progressive(f))?;
                let label = &v["label"];
                let q = if let Some(n) = label.as_u64() {
                    n
                } else if label.as_str()?.eq_ignore_ascii_case("full") {
                    10000
                } else {
                    label.as_str()?.strip_suffix('p')?.parse().ok()?
                };
                (q > 0).then_some((q, file))
            })
            .max_by_key(|(q, _)| *q)
            .map(|(_, url)| url)
            .or_else(|| player(s));
        let title = first(rx!(r#"<h1 class=["']entry-title["'][^>]*>([^<]+)"#), s)
            .or_else(|| meta(s, "og:title"))
            .unwrap_or(&self.link.fid)
            .to_owned();
        self.named(
            &title,
            if src.is_some_and(|u| u.contains(".flv")) {
                ".flv"
            } else {
                ".mp4"
            },
        );
        if let Some(src) = src {
            return self.target(&src.replace("//videos-up", "//milfzr.com/videos-up"));
        }
        if !s.contains("posterImage") && !rx!(r"\.(?:m3u8|mpd)\b").is_match(s) {
            return Err(Error::NotFound);
        }
        self.source(None, s)
    }
    fn boysfood(&mut self, page: &str) -> Result<Option<Url>, Error> {
        let next;
        let s = if self.link.url.path().starts_with("/embed/") {
            let url =
                rx!(r"(?:https?://[a-z0-9.]+)?/(?:videos|free-porn-videos)/[0-9]+/[a-z0-9-]+")
                    .find_iter(page)
                    .filter_map(|m| self.endpoint(m.as_str()).ok())
                    .find(|u| links::parse(u.as_str()).is_ok_and(|l| l.key == self.link.key))
                    .ok_or(Error::NotFound)?;
            (self.link.url, next) = self.page(url)?;
            &next
        } else {
            page
        };
        let title = self
            .link
            .url
            .path()
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?
            .replace('-', " ");
        self.named(&title, ".mp4");
        let src = first(rx!(r#"Download:\s*<a href=["']([^"']+)"#), s)
            .or_else(|| first(rx!(r#""contentUrl"\s*:\s*"([^"]+)"#), s));
        self.source(src, s)
    }
    fn sextvx(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let fallback = self
            .link
            .url
            .path()
            .rsplit('/')
            .next()
            .unwrap_or(&self.link.fid)
            .replace('-', " ");
        let title = first(rx!(r"<h1>([^<]+)"), s)
            .or_else(|| first(rx!(r#"class=["']block-title["']>\s*<h[0-9]+>([^<]+)"#), s))
            .or_else(|| first(rx!(r#"itemprop=["']name["']>([^<]+)"#), s))
            .unwrap_or(&fallback);
        self.named(title, ".mp4");
        let Some(src) = first(rx!(r#"<source[^>]*?src=["']([^"']+)["'][^>]*video/mp4"#), s) else {
            return self.source(None, s);
        };
        let u = self.endpoint(&super::decode(src))?;
        validate(self.link.site, &u)?;
        let r = self
            .api
            .get(&u, &HeaderMap::new(), self.cookies.header_for(&u))
            .map_err(|_| Error::Network)?;
        self.cookies.absorb(&u, r.headers());
        status(&r, self.link.site)?;
        if let Some(next) = hostweb::redirect(r.status(), r.headers(), &u) {
            return self.target(next?.as_str());
        }
        let text = hostweb::read_text(r)?;
        if text.len() > 500 || !text.starts_with("http") {
            return Err(Error::Protocol);
        }
        self.target(text.trim())
    }
}
fn player(s: &str) -> Option<&str> {
    first(rx!(r#"'(?:file|video)'\s*:\s*'([^']+)'"#), s)
        .or_else(|| first(rx!(r#"\b(?:file|url)\s*:\s*["']([^"']+)"#), s))
        .or_else(|| {
            first(
                rx!(r#"<source[^>]*?src=["']([^"']+)["'][^>]*video/(?:mp4|flv)"#),
                s,
            )
        })
        .or_else(|| meta(s, "og:video"))
        .or_else(|| first(rx!(r#"var (?:defFile|mobFile)\s*=\s*["']([^"']+)"#), s))
}
