use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, decode, first, header, json, link_id, rx, size,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use percent_encoding::percent_decode_str;
fn unbase(s: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(s).ok()?).ok()
}
fn quality(s: &str) -> Option<&str> {
    let sources=rx!(r#"src\s*:\s*"(https?://[^"]+)"[^<>{}]*?quality:\s*"([^"]+)""#).captures_iter(s)
    .chain(rx!(r#"<source\s+src\s*=\s*"(https?://[^"]+\.mp4)"[^>]*?(hd1080p|1080p|hd720p|720p|480p|medium)"#).captures_iter(s));
    let order = ["hd1080p", "1080p", "hd720p", "720p", "480p", "medium"];
    sources
        .filter_map(|c| {
            let quality = c.get(2)?.as_str();
            Some((
                order.iter().position(|q| q.eq_ignore_ascii_case(quality))?,
                c.get(1)?.as_str(),
            ))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, src)| src)
        .or_else(|| first(rx!(r#""(https?://movies\.gaskrank\.tv/[^"]+\.mp4)""#), s))
}
impl Visit<'_> {
    pub(super) fn gaskrank(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if self.link.url.path().contains("/404.php") {
            return Err(Error::NotFound);
        }
        let src = quality(s).ok_or(Error::Protocol)?;
        let ext = first(rx!(r"(\.[a-z0-9]{2,5})(?:\?|$)"), src).unwrap_or(".mp4");
        self.named(&self.link.fid.replace('-', " "), ext);
        self.target(src)
    }
    pub(super) fn player(&mut self, s: &str) -> Result<Option<Url>, Error> {
        let page;
        let html = if let Some(embed) = first(rx!(r"(/flplayer\.php\?id=\d+)"), s)
            && !self.link.url.as_str().ends_with(embed)
        {
            let (url, body) = self.page(self.endpoint(embed)?)?;
            self.info.id = link_id(url.as_str())?;
            page = body;
            &page
        } else {
            s
        };
        let title = first(rx!(r"<title>([^<]+)"), html)
            .or_else(|| first(rx!(r#"class="block-title">\s*<h\d+>([^<]+)"#), html))
            .unwrap_or(&self.link.fid)
            .to_owned();
        self.named(&rx!(r"SexTube6?\s*$").replace_all(&title, ""), ".mp4");
        if !self.download {
            return Ok(None);
        }
        let stream = first(rx!(r#"atob\("([^"]+)"#), html)
            .and_then(unbase)
            .and_then(|s| unbase(&s))
            .ok_or(Error::Protocol)?;
        if rx!(r#"title="\d+p"[^>]*src="https?://[^"]+""#).is_match(&stream) {
            Err(Error::Unsupported)
        } else {
            Err(Error::Protocol)
        }
    }
    fn track_name(&mut self) -> Option<String> {
        let url = self
            .endpoint(&format!(
                "https://api.deezer.com/track/{}?output=jsonp&callback=jQuery0_0&_=0",
                self.link.fid
            ))
            .ok()?;
        let (_, s) = self.page(url).ok()?;
        let v = json(first(rx!(r"jQuery\d+_\d+\((\{.+\})\)"), &s)?).ok()?;
        Some(format!(
            "{} - {}",
            v["artist"]["name"].as_str()?,
            v["title"].as_str()?
        ))
    }
    fn audio_page(&mut self) -> Result<String, Error> {
        let mut h = HeaderMap::new();
        h.insert(
            header::REFERER,
            HeaderValue::from_static("https://free-mp3-download.net/"),
        );
        let (url, s) = self.request(self.link.url.clone(), None, h)?;
        if !url.as_str().contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        self.link.url = url;
        Ok(s)
    }
    pub(super) fn audio(&mut self) -> Result<Option<Url>, Error> {
        let mut s = self.audio_page()?;
        let title = first(rx!(r"<p>Name\s*:\s*([^<]+)"), &s)
            .map(str::to_owned)
            .or_else(|| self.track_name())
            .unwrap_or_else(|| {
                let q = self
                    .link
                    .url
                    .query()
                    .and_then(|q| q.split_once("&q="))
                    .and_then(|(_, q)| unbase(&percent_decode_str(q).decode_utf8_lossy()));
                q.map_or_else(
                    || self.link.fid.clone(),
                    |q| format!("{}_{}", self.link.fid, decode(q.trim())),
                )
            });
        let mut formats: Vec<_> = rx!(r#"<input[^>]*name="format-type".*?</label>"#)
            .find_iter(&s)
            .filter_map(|m| {
                let id = first(rx!(r#"\bid="([a-z0-9-]+)""#), m.as_str())?;
                let bytes =
                    first(rx!(r"\(([^)]+)\)</label>"), m.as_str()).and_then(|v| size(v, None));
                Some((id.to_owned(), bytes))
            })
            .collect();
        formats.sort_by_key(|(id, _)| id != "mp3-320");
        if formats.is_empty() {
            return Err(if s.contains("g-recaptcha") {
                Error::CaptchaRequired
            } else {
                Error::Protocol
            });
        }
        for (index, (id, bytes)) in formats.iter().enumerate() {
            self.named(&title, if id == "flac" { ".flac" } else { ".mp3" });
            self.info.size = *bytes;
            if !self.download {
                return Ok(None);
            }
            if index > 0 {
                s = self.audio_page()?;
            }
            if s.contains("g-recaptcha") {
                return Err(Error::CaptchaRequired);
            }
            let fid = self.link.fid.parse::<u64>().map_err(|_| Error::Protocol)?;
            let data = serde_json::json!({"i":fid,"f":id,"h":""});
            let mut h = HeaderMap::new();
            h.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            let (_, src) = self.request(self.endpoint("/dl.php?")?, Some(data.to_string()), h)?;
            let url = Url::parse(src.trim()).map_err(|_| Error::Protocol)?;
            if url.path() != "/" {
                return self.target(url.as_str());
            }
        }
        Err(Error::RateLimited(None))
    }
}
