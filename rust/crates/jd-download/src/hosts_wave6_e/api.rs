use super::{
    Error, HeaderMap, HeaderValue, Url, Value, Visit, files::meta, first, header, json, rx, wait,
};

fn string(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}
pub(super) fn progressive(src: &str) -> bool {
    !rx!(r"\.(?:m3u8|mpd)(?:[?#]|$)").is_match(src)
}
impl Visit<'_> {
    pub(super) fn likee(&mut self) -> Result<Option<Url>, Error> {
        let id = if self.link.url.host_str() == Some("l.likee.video") {
            let (url, _) = self.page(self.link.url.clone())?;
            url.query_pairs()
                .find(|(k, v)| k == "postId" && rx!(r"^[0-9]+$").is_match(v))
                .map(|(_, v)| v.into_owned())
                .ok_or(Error::NotFound)?
        } else {
            self.link.fid.clone()
        };
        let mut h = HeaderMap::new();
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://likee.video"),
        );
        h.insert(
            header::REFERER,
            HeaderValue::from_static("https://likee.video/"),
        );
        let u = self.endpoint(
            "https://api.like-video.com/likee-activity-flow-micro/videoApi/getVideoInfo",
        )?;
        let (_, s) = self.request(u, Some(serde_json::json!({"postIds":id}).to_string()), h)?;
        let payload = json(&s)?;
        let video = payload
            .pointer("/data/videoList/0")
            .ok_or(Error::NotFound)?;
        let post = string(&video["postId"])
            .map(str::to_owned)
            .or_else(|| video["postId"].as_u64().map(|n| n.to_string()))
            .unwrap_or(id);
        self.info.id = format!("likee.video://{post}");
        let date = video["postTime"]
            .as_i64()
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .ok_or(Error::Protocol)?;
        let name = string(&video["nickname"]).ok_or(Error::Protocol)?;
        let title = string(&video["title"]).unwrap_or(&post);
        self.named(
            &format!("{}_@{name} - {title}", date.format("%Y-%d-%m")),
            ".mp4",
        );
        self.target(
            &string(&video["videoUrl"])
                .ok_or(Error::Protocol)?
                .replacen("_4.mp4", ".mp4", 1),
        )
    }
    pub(super) fn coub(&mut self) -> Result<Option<Url>, Error> {
        let endpoint = format!("https://coub.com/api/v2/coubs/{}", self.link.fid);
        let (_, s) = self.page(self.endpoint(&endpoint)?)?;
        let payload = json(&s)?;
        let created = string(&payload["created_at"]).ok_or(Error::Protocol)?;
        let date = first(rx!(r"([0-9]{4}-[0-9]{2}-[0-9]{2})"), created).unwrap_or(created);
        let title = string(&payload["raw_video_title"])
            .or_else(|| string(&payload["title"]))
            .unwrap_or(&self.link.fid);
        self.named(&format!("{date}_{title}"), ".mp4");
        if let Some(src) = string(&payload["file_versions"]["share"]["default"]) {
            return self.target(&src.replace("%{type}", "mp4").replace("%{version}", "big"));
        }
        if !self.download {
            return Ok(None);
        }
        let (_, s) = self.page(self.endpoint(&format!("{endpoint}/share_video_status"))?)?;
        let status = json(&s)?;
        if let Some(src) = string(&status["url"]) {
            self.target(src)
        } else if string(&status["status"]).is_some() {
            Err(wait(60))
        } else {
            Err(Error::Protocol)
        }
    }
    pub(super) fn puls(&mut self) -> Result<Option<Url>, Error> {
        let mut h = HeaderMap::new();
        let id = if let Some(n) = first(rx!(r"([0-9]{5,})$"), &self.link.fid) {
            n.to_owned()
        } else {
            let url = self.endpoint(&format!(
                "https://www.puls4.com/api/json-fe/page/{}",
                self.link.fid
            ))?;
            let (_, s) = self.request(url, None, h.clone())?;
            first(rx!(r"/video-grid/([0-9]+)"), &s.replace('\\', ""))
                .ok_or_else(|| {
                    if s.contains("playerVideo") {
                        Error::Unsupported
                    } else {
                        Error::NotFound
                    }
                })?
                .to_owned()
        };
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/javascript, */*; q=0.01"),
        );
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        let url = self.endpoint(&format!(
            "https://www.puls4.com/api/video/single/{id}?version=v4"
        ))?;
        let (_, s) = self.request(url, None, h)?;
        if s.len() <= 10 {
            return Err(Error::NotFound);
        }
        let payload = json(&s)?;
        let files = payload["files"].as_object().ok_or(Error::NotFound)?;
        let title = string(&payload["title"]).unwrap_or(&id);
        let name = string(&payload["broadcast_date"])
            .map_or_else(|| title.to_owned(), |d| format!("{d}_puls4_{title}"));
        self.named(&name, ".mp4");
        let src = ["h3", "h1", "h2", "h4"]
            .into_iter()
            .filter_map(|key| string(&files.get(key)?["url"]))
            .find(|u| progressive(u))
            .ok_or(Error::Unsupported)?;
        self.target(src)
    }
    pub(super) fn vidyard(&mut self, page: &str) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        self.named(first(rx!(r"<title>([^<]+)"), page).unwrap_or(&id), ".mp4");
        let url = self.endpoint(&format!("https://play.vidyard.com/player/{id}.json"))?;
        let (_, s) = self.page(url)?;
        let payload = json(&s)?;
        if payload["type"] == "secure" {
            return self.blocked(Error::Restricted);
        }
        let (title, files) = if let Some(v) = payload.pointer("/payload/chapters/0") {
            (&v["name"], &v["sources"]["mp4"])
        } else if let Some(v) = payload.pointer("/payload/vyContext/chapterAttributes/0") {
            (&v["video_data"]["name"], &v["video_files"])
        } else {
            return Err(Error::Protocol);
        };
        let files = files.as_array().map_or(&[][..], Vec::as_slice);
        let selection = ["full_hd", "hd", "720p", "480p", "360p", "sd", "mp3"]
            .into_iter()
            .find_map(|p| {
                files
                    .iter()
                    .filter(|v| v["profile"] == p)
                    .filter_map(|v| string(&v["url"]).or_else(|| string(&v["unsecure_url"])))
                    .find(|u| progressive(u))
                    .map(|src| (src, p))
            });
        let (src, profile) = selection
            .or_else(|| {
                meta(page, "og:video")
                    .or_else(|| string(&payload["sd_url"]))
                    .or_else(|| string(&payload["sd_unsecure_url"]))
                    .map(|src| (src, "sd"))
            })
            .ok_or(Error::Unsupported)?;
        if let Some(t) = string(title) {
            self.named(t, if profile == "mp3" { ".mp3" } else { ".mp4" });
        }
        self.target(src)
    }
    pub(super) fn manga(&mut self, page: &str) -> Result<Option<Url>, Error> {
        let cid = first(rx!(r"var chapter_?id\s*=\s*([0-9]+)"), page).ok_or(Error::Protocol)?;
        let (path, n) = self
            .link
            .fid
            .strip_suffix(".html")
            .and_then(|p| p.rsplit_once('/'))
            .ok_or(Error::Protocol)?;
        let title = format!("manga_{}_{n}", path.replace('/', "_"));
        let url = self.endpoint(&format!(
            "/manga/{path}/chapterfun.ashx?cid={cid}&page={n}&key="
        ))?;
        let mut h = HeaderMap::new();
        h.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        h.insert(
            header::REFERER,
            super::header_value(self.link.url.as_str())?,
        );
        let (_, s) = self.request(url, None, h)?;
        let decoded = unpack(&s)?;
        let prefix =
            first(rx!(r#"var\s+pix\s*=\s*["']([^"']+)"#), &decoded).ok_or(Error::Protocol)?;
        let suffix = first(rx!(r#"var\s+pvalue\s*=\s*\[\s*["']([^"']+)"#), &decoded)
            .ok_or(Error::Protocol)?;
        let ext =
            first(rx!(r"(\.(?:jpe?g|png|gif|webp|avif))(?:[?#]|$)"), suffix).unwrap_or(".jpg");
        self.named(&title, ext);
        self.target(&format!("{prefix}{suffix}"))
    }
}
fn unpack(s: &str) -> Result<String, Error> {
    let Some(c) = rx!(r"'((?:\\.|[^'\\])*)',\s*([0-9]+),\s*([0-9]+),\s*'([^']*)'").captures(s)
    else {
        return Ok(s.replace("\\/", "/"));
    };
    let radix = c[2].parse::<u32>().map_err(|_| Error::Protocol)?;
    let count = c[3].parse::<usize>().map_err(|_| Error::Protocol)?;
    if !(2..=62).contains(&radix) || count > 4096 {
        return Err(Error::Protocol);
    }
    let words = c[4].split('|').take(count).collect::<Vec<_>>();
    let code = c[1].replace('\\', "");
    let mut out = String::new();
    let mut last = 0;
    for m in rx!(r"\b[a-z0-9]+\b").find_iter(&code) {
        let i = m.as_str().bytes().try_fold(0usize, |v, ch| {
            let digit = if ch.is_ascii_uppercase() && radix > 36 {
                u32::from(ch - b'A') + 36
            } else {
                char::from(ch).to_digit(radix.min(36))?
            };
            if digit >= radix {
                return None;
            }
            v.checked_mul(radix as usize)?.checked_add(digit as usize)
        });
        out.push_str(&code[last..m.start()]);
        out.push_str(
            i.and_then(|n| words.get(n).copied())
                .filter(|w| !w.is_empty())
                .unwrap_or(m.as_str()),
        );
        if out.len() > 4 << 20 {
            return Err(Error::Protocol);
        }
        last = m.end();
    }
    out.push_str(&code[last..]);
    Ok(out)
}
