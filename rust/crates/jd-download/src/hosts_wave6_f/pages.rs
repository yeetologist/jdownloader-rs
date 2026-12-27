use super::{Error, Url, Visit, decode, first, hostweb, join, links, rx, size, validate, wait};
use scraper::{Html, Selector};
use serde_json::Value;

pub(super) fn errors(site: &str, b: &str) -> Result<(), Error> {
    let gone = match site {
        "bundestag.de" => rx!(r#"class=["']error["']"#),
        "pornhd.com" => rx!(r#"class=["'](?:player-container )?no-video["']"#),
        "sexyandfunny.com" => {
            rx!(r"<title>\s*- Sexy and Funny - SexyAndFunny\.com|>\s*Invalid video")
        }
        "dnbshare.com" => {
            rx!(r"not found\.|was deleted due to (?:low activity|reported infringement)")
        }
        "animegalleries.net" => rx!(r"The selected album/picture does not exist"),
        "fondsfinanz.de" => rx!(r">\s*Fehlercode 404"),
        "ti1ca.com" => rx!(r"Le fichier (?:n'existe pas ou|a été supprimé)"),
        _ => rx!(r"<title>\s*404\b"),
    };
    if gone.is_match(b) {
        return Err(Error::NotFound);
    }
    if rx!(r"captcha required|g-recaptcha\b|h-captcha\b|cf-turnstile\b").is_match(b) {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"(?:premium|members?)[ -]only|(?:login|account|premium membership|sign in) required|please (?:log in|sign in)").is_match(b){return Err(Error::AccountRequired)}
    if rx!(r"access denied|geo.blocked|private video").is_match(b) {
        return Err(Error::Restricted);
    }
    if let Some(n) =
        first(rx!(r"(?:please wait|retry in)\s+([0-9]+)\s*sec"), b).and_then(|n| n.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded").is_match(b) {
        return Err(Error::RateLimited(None));
    }
    Ok(())
}
fn attr<'a>(doc: &'a Html, sel: &str, key: &str) -> Option<&'a str> {
    doc.select(&Selector::parse(sel).ok()?)
        .find_map(|e| e.attr(key))
        .filter(|v| !v.is_empty())
}
fn title(doc: &Html, sel: &str) -> Option<String> {
    let t = doc
        .select(&Selector::parse(sel).ok()?)
        .next()?
        .text()
        .collect::<String>();
    (!t.trim().is_empty()).then(|| t.trim().to_owned())
}
fn quality<'a>(doc: &'a Html, b: &'a str) -> Option<&'a str> {
    for q in ["1080p", "720p", "480p", "360p", "240p"] {
        if let Some(src) = rx!(r#"["']([0-9]+p)["']\s*:\s*["']([^"']+)"#)
            .captures_iter(b)
            .find_map(|m| {
                if m.get(1)?.as_str() == q {
                    Some(m.get(2)?.as_str())
                } else {
                    None
                }
            })
            .or_else(|| attr(doc, &format!("source[label='{q}']"), "src"))
        {
            return Some(src);
        }
    }
    None
}
fn nine(b: &str, id: &str) -> Option<(String, Option<String>)> {
    let raw = first(rx!(r"window\._config\s*=\s*JSON\.parse\((.*?)\)\s*;"), b)?;
    let json: String = serde_json::from_str(raw).ok()?;
    let root: Value = serde_json::from_str(&json).ok()?;
    let data = root.get("data")?;
    let post = data
        .get("posts")
        .and_then(Value::as_array)
        .and_then(|posts| {
            posts
                .iter()
                .find(|p| p["id"] == id || p["id"].as_u64().is_some_and(|n| n.to_string() == id))
        })
        .or_else(|| data.get("post"))?;
    Some((
        post["title"]
            .as_str()
            .filter(|t| !t.is_empty())
            .unwrap_or(id)
            .to_owned(),
        post.pointer("/images/image460sv/url")
            .and_then(Value::as_str)
            .map(str::to_owned),
    ))
}
impl Visit<'_> {
    pub(super) fn extract(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        if site == "bigholestube.com" {
            self.cookies.set_domain(site, "ageCookieRemember", "1");
        }
        if site == "bundestag.de" && self.link.fid.is_empty() {
            return Err(Error::NotFound);
        }
        let (mut base, mut b) = self.page(self.link.url.clone())?;
        if site == "sexbot.com" && base.path().starts_with("/embed/") {
            let path = first(rx!(r"((?:https?://[^/<> ]+)?/video/[0-9]+/[a-z0-9-]+)"), &b)
                .ok_or(Error::NotFound)?;
            let dest = join(&base, path)?;
            validate(site, &dest)?;
            if links::link_id(dest.as_str())? != self.link.key {
                return Err(Error::NotFound);
            }
            (base, b) = self.page(dest)?;
            self.info.canonical = base.to_string();
        }
        if matches!(site, "efukt.com" | "mangatown.com")
            && links::site_host(base.as_str()) != Some(site)
            || site == "9gag.com" && base.as_str().contains("?post_removed=1")
            || site == "porn.se" && base.path() == "/404.php"
            || site == "pornhd.com" && !base.as_str().contains(&self.link.fid)
        {
            return Err(Error::NotFound);
        }
        self.link.url = base.clone();
        self.info.name = self.link.fallback.clone();
        let doc = Html::parse_document(&b);
        let src = match site {
            "bundestag.de" => self.bundestag(&b, &doc)?,
            "fondsfinanz.de" => Some(self.fonds(&doc)?),
            "hoodamateurs.com" => self.hood(&doc)?,
            "dnbshare.com" => self.dnb(&doc, &b)?,
            "ti1ca.com" => {
                if let Some(t) = first(rx!(r#"title=["']Téléchargez\s*([^"']+)"#), &b)
                    .filter(|s| !s.contains("..."))
                {
                    self.info.name = t.replace('-', " ");
                }
                self.info.size =
                    first(rx!(r#"octets["']>([^<]+)"#), &b).and_then(|s| size(s, Some(true)));
                first(rx!(r#"["'](https?://[^/\"']+/get/[^"']+)"#), &b).map(str::to_owned)
            }
            _ => self.media(&doc, &b)?,
        };
        let Some(src) = src else {
            if rx!(r"\.(?:m3u8|mpd)\b|application/(?:x-mpegurl|dash\+xml)").is_match(&b) {
                return Err(Error::Unsupported);
            }
            return Ok(None);
        };
        let media = join(&base, &src)?;
        validate(site, &media)?;
        if rx!(r"\.(m3u8|mpd|f4m?)$").is_match(media.path()) {
            return Err(Error::Unsupported);
        }
        if site == "mangatown.com"
            && let Some(name) = media
                .path_segments()
                .and_then(|mut s| s.next_back())
                .and_then(hostweb::text::url_name)
        {
            self.info.name = name;
        }
        Ok(Some(media))
    }
    fn media(&mut self, doc: &Html, b: &str) -> Result<Option<String>, Error> {
        let site = self.link.site;
        let og = attr(
            doc,
            "meta[property='og:title'],meta[name='og:title']",
            "content",
        );
        let mut ext = "mp4";
        let mut name = None;
        let player = || first(rx!(r#"["'](?:file|video)["']\s*:\s*["']([^"']+)"#), b);
        let js = || first(rx!(r#"\b(?:file|url)\s*:\s*["']([^"']+)"#), b);
        let source = || attr(doc, "source[src]", "src");
        let src = match site {
            "sexbot.com" => {
                name = links::parse(self.link.url.as_str())
                    .ok()
                    .map(|l| l.fallback);
                first(rx!(r#""contentUrl"\s*:\s*"([^"]+)"#), b)
            }
            "efukt.com" => {
                name = title(doc, "h1.title")
                    .or_else(|| title(doc, "#movie_title"))
                    .or_else(|| og.map(str::to_owned));
                if self.link.url.path().contains("gif.php") {
                    ext = "gif";
                    attr(doc, "a.image_anchor.anchored_item", "href")
                } else {
                    attr(doc, "source[type^='video']", "src").or_else(js)
                }
            }
            "pornhd.com" => {
                name = og
                    .map(str::to_owned)
                    .or_else(|| title(doc, "title"))
                    .map(|s| {
                        rx!(r"\s*- HD porn video \| PornHD$| on pornhd")
                            .replace_all(&s, "")
                            .into_owned()
                    });
                quality(doc, b)
            }
            "sexyandfunny.com" => {
                name = title(doc, ".content_title_main").or_else(|| {
                    first(
                        rx!(r"<title>([^<]+)- Sexy Videos - SexyAndFunny\.com</title>"),
                        b,
                    )
                    .map(str::to_owned)
                });
                if self.link.url.path().starts_with("/image_gallery/") {
                    ext = "jpeg";
                    attr(doc, ".content-photo img", "src")
                } else {
                    attr(
                        doc,
                        "source[type='video/mp4'],source[type='video/flv']",
                        "src",
                    )
                }
            }
            "trannytube.tv" => {
                name =
                    first(rx!(r"<title>([^<]+) at Tranny Tube TV</title>"), b).map(str::to_owned);
                player().or_else(js).or_else(source).or_else(|| {
                    first(
                        rx!(r#""(https?://[a-z0-9]+\.trannytube\.tv/video[0-9]+/f/[^"]+)"#),
                        b,
                    )
                })
            }
            "flyflv.com" => {
                name = title(doc, "h1[itemprop=name]");
                player()
                    .or_else(source)
                    .or_else(|| attr(doc, "meta[property='og:video']", "content"))
                    .or_else(|| first(rx!(r#"var fileUrl\s*=\s*["']([^"']+)"#), b))
            }
            "bigholestube.com" => {
                name = og.map(str::to_owned);
                let src = attr(doc, "[type^='video/'][src]", "src");
                if src.is_none()
                    && !rx!(r#"id=["'](?:playerbox|Video_Player)["']|\.m3u8|\.mpd"#).is_match(b)
                {
                    return Err(Error::NotFound);
                }
                src
            }
            "porn.se" => attr(doc, "source[type='video/mp4']", "src"),
            _ => return self.image(doc, b),
        };
        self.filename(name, src, ext);
        Ok(src.map(str::to_owned))
    }
    fn filename(&mut self, name: Option<String>, src: Option<&str>, default: &str) {
        let ext = if matches!(
            self.link.site,
            "9gag.com" | "animegalleries.net" | "flyflv.com" | "bigholestube.com" | "trannytube.tv"
        ) {
            src.and_then(|s| first(rx!(r"\.(mp4|webm|flv|mov|gif|png|jpe?g|webp)(?:[?#]|$)"), s))
                .unwrap_or(default)
        } else {
            default
        };
        if let Some(n) = name {
            self.info.name = n;
        }
        let base = self.info.name.trim();
        self.info.name = format!(
            "{}.{ext}",
            rx!(r"\.(mp4|webm|flv|mov|gif|png|jpe?g|webp)$").replace_all(base, "")
        );
    }
    fn image(&mut self, doc: &Html, b: &str) -> Result<Option<String>, Error> {
        match self.link.site {
            "9gag.com" => {
                let (name, video) = nine(b, &self.link.fid).unzip();
                let video = video.flatten();
                let src = video
                    .as_deref()
                    .or_else(|| attr(doc, "link[rel=image_src]", "href"));
                self.filename(name, src, if video.is_some() { "mp4" } else { "jpg" });
                Ok(src.map(str::to_owned))
            }
            "animegalleries.net" => {
                let src = attr(doc, "#photoholder img", "src").or_else(|| {
                    first(
                        rx!(r#"["'](https?://media\.animegalleries\.net/albums/[^"']+)"#),
                        b,
                    )
                });
                let name = first(rx!(r"Filename:\s*</td>\s*<td[^>]*>([^<]+)"), b)
                    .map(str::to_owned)
                    .or_else(|| {
                        src?.split('?')
                            .next()?
                            .rsplit('/')
                            .next()
                            .and_then(hostweb::text::url_name)
                    });
                self.info.size = first(
                    rx!(r"File Size\s*:\s*</td>\s*<td[^>]*>\s*<span[^>]*>([^<]+)"),
                    b,
                )
                .and_then(|s| size(s, Some(true)));
                self.filename(name, src, "jpg");
                Ok(src.map(str::to_owned))
            }
            "mangatown.com" => Ok(attr(doc, "#image", "src").map(str::to_owned).or_else(|| {
                first(rx!(r#"([a-z0-9.-]+\.[a-z]+/store/manga/[^<>"']+)"#), b)
                    .map(|s| format!("https://{s}"))
            })),
            _ => Err(Error::InvalidUrl),
        }
    }
    fn fonds(&mut self, doc: &Html) -> Result<String, Error> {
        let (u, _) = self.page(join(&self.link.url, "/film/redirect/index?popup=1")?)?;
        let date = first(
            rx!(r"amazonaws\.com/([0-9]{4}-[0-9]{2}-[0-9]{2})"),
            u.as_str(),
        )
        .ok_or(Error::Protocol)?;
        let t = title(doc, "title").ok_or(Error::Protocol)?;
        self.info.name = format!("{date}_fondsfinanz_{t}.mp4");
        if !u.path().ends_with("/index.php") {
            return Err(Error::Protocol);
        }
        Ok(u.as_str().replace("/index.php", "/video.mp4"))
    }
    fn hood(&mut self, doc: &Html) -> Result<Option<String>, Error> {
        let name = title(doc, "h1.title")
            .or_else(|| attr(doc, "meta[property='og:title']", "content").map(str::to_owned));
        self.filename(name, None, "mp4");
        let (_, xml) = self.page(join(
            &self.link.url,
            &format!("/misc/nuevo/config.php?id={}", self.link.fid),
        )?)?;
        Ok(first(
            rx!(r"<file>\s*(?:<!\[CDATA\[)?([^<>]+?)(?:\]\]>)?\s*</file>"),
            &xml,
        )
        .map(str::to_owned))
    }
    fn bundestag(&mut self, b: &str, doc: &Html) -> Result<Option<String>, Error> {
        let id = self.link.fid.clone();
        let mut name = rx!(r#"<h2><span class=["']datum["']>([^<]+)</span><br\s*/?>([^<]+)</h2>"#)
            .captures(b)
            .and_then(|m| {
                Some(format!(
                    "{} - {}",
                    m.get(1)?.as_str().trim(),
                    m.get(2)?.as_str().trim()
                ))
            });
        let ondemand = |s: &str| {
            first(
                rx!(r#""(https?://[^"<>]+/ondemand/[^"<>]+\.mp4[^"<>]*)""#),
                s,
            )
            .map(str::to_owned)
        };
        let mut src = attr(doc, "[name=data-downloadUrl]", "value")
            .map(str::to_owned)
            .or_else(|| ondemand(b));
        if src.is_none() {
            let (_, overlay) = self.page(join(
                &self.link.url,
                &format!("https://www.bundestag.de/mediathekoverlay?view=main&videoid={id}"),
            )?)?;
            if overlay.len() <= 50 {
                return Err(Error::NotFound);
            }
            src = ondemand(&overlay);
        }
        if name.is_none() || src.is_none() {
            let (_,playlist)=self.page(join(&self.link.url,&format!("https://webtv.bundestag.de/player/macros/_v_q_0_de/_s_embed_fade_old/pl/data/playlist_html.json?playout=hls&noflash=true&theov=2.83.1&singleton={id}"))?)?;
            let data: Value = serde_json::from_str(&playlist).map_err(|_| Error::Protocol)?;
            let entry = data.pointer("/pl/entries/0").ok_or(Error::Protocol)?;
            if src.is_none()
                && entry["video"]["src"]
                    .as_str()
                    .is_some_and(|v| !v.is_empty())
            {
                return Err(Error::Unsupported);
            }
            name = entry["title"].as_str().map(decode).or(name);
        }
        self.filename(name, None, "mp4");
        Ok(src)
    }
    fn dnb(&mut self, doc: &Html, b: &str) -> Result<Option<String>, Error> {
        if let Some(t) = attr(doc, "[name=file]", "value")
            .or_else(|| first(rx!(r"<em>Filename</em>:\s*([^<]+)"), b))
        {
            t.clone_into(&mut self.info.name);
        }
        self.info.size =
            first(rx!(r"<em>Filesize</em>:\s*([^<]+)"), b).and_then(|v| size(v, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let mut html = b.to_owned();
        if let Some(form) = doc
            .select(&Selector::parse("form#dlform").map_err(|_| Error::Protocol)?)
            .next()
        {
            let mut dest = join(&self.link.url, form.attr("action").unwrap_or(""))?;
            if dest.origin() != self.link.url.origin() {
                return Err(Error::InvalidUrl);
            }
            let mut data = url::form_urlencoded::Serializer::new(String::new());
            for input in form.select(&Selector::parse("input[name]").map_err(|_| Error::Protocol)?)
            {
                if let Some(k) = input.attr("name") {
                    data.append_pair(
                        k.trim_start_matches("dlform-"),
                        input.attr("value").unwrap_or(""),
                    );
                }
            }
            let data = data.finish();
            let body = if form
                .attr("method")
                .is_some_and(|m| m.eq_ignore_ascii_case("post"))
            {
                Some(data)
            } else {
                dest.set_query(Some(&data));
                None
            };
            let seconds = first(rx!(r"var c\s*=\s*([0-9]+);"), b)
                .and_then(|v| v.parse().ok())
                .unwrap_or(10);
            if seconds > 60 {
                return Err(wait(seconds));
            }
            hostweb::Session::new(self.api, Some(self.cancel), |_| false).pause(seconds)?;
            let r = self.request(&dest, body)?;
            if let Some(next) = hostweb::redirect(r.status(), r.headers(), &dest) {
                return Ok(Some(next?.as_str().replace("play=1", "play=0")));
            }
            html = hostweb::read_text(r)?;
            errors(self.link.site, &html)?;
        }
        Ok(first(rx!(r#"["']([^"'<>]*play=[^"'<>]+)"#), &html)
            .map(|s| s.replace("play=1", "play=0")))
    }
}
