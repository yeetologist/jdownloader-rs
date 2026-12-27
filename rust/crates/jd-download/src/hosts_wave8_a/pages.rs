use super::{Error, Url, Value, Visit, first, hostweb, rx, size, wait};

pub(super) fn errors(h: &str) -> Result<(), Error> {
    if rx!(r"captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
        .is_match(h)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium[- ]only|account required|login required").is_match(h) {
        return Err(Error::AccountRequired);
    }
    if let Some(n) = first(rx!(r"please wait\s+([0-9]+)\s+seconds"), h).and_then(|s| s.parse().ok())
    {
        return Err(wait(n));
    }
    if rx!(r"too many requests|rate limit exceeded|download limit reached").is_match(h) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"access denied|password required").is_match(h) {
        return Err(Error::Restricted);
    }
    Ok(())
}

pub(super) fn og(h: &str) -> Option<&str> {
    first(
        rx!(r#"(?:property|name)=["']og:title["']\s+content=["']([^"']+)"#),
        h,
    )
}
fn json(h: &str) -> Result<Value, Error> {
    serde_json::from_str(h).map_err(|_| Error::Protocol)
}
impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        let original = self.link.url.clone();
        let site = self.link.site;
        let endpoint = match site {
            "younow.com" => {
                format!("https://cdn2.younow.com/php/api/broadcast/videoPath/broadcastId={id}")
            }
            "mediasetplay.mediaset.it" => format!(
                "https://feed.entertainment.tv.theplatform.eu/f/PR1GhC/mediaset-prod-ext-programs/guid/-/{id}"
            ),
            "xxxaporn.com" if original.path().starts_with("/video/") => {
                format!("https://media.xxxaporn.com/media/player/config_embed.php?vkey={id}")
            }
            "givemegay.com" => {
                for (k, v) in [
                    ("jwplayer.volume", "30"),
                    ("jwplayer.mute", "true"),
                    ("_gat", "1"),
                ] {
                    self.cookies.set_domain(site, k, v);
                }
                for k in ["vplv", "lv"] {
                    self.cookies.set_domain(site, k, &format!("{id}%3Agallery"));
                }
                original.to_string()
            }
            _ => original.to_string(),
        };
        let h = self.page(Url::parse(&endpoint).map_err(|_| Error::Protocol)?)?;
        match site {
            "younow.com" | "mediasetplay.mediaset.it" | "javynow.com" | "mp4player.site" => {
                self.stream(&h, &id)
            }
            "givemegay.com" => self.gallery(&h, &id, &original),
            "temp.sh" | "volafile.org" => self.shared(&h, original),
            "videos.sapo.pt" => self.sapo(&h, &original),
            "palcomix.com" | "xbooru.com" | "tookapic.com" => self.image(&h, &id, &original),
            _ => self.video(&h, &id, &original),
        }
    }
    fn stream(&mut self, h: &str, id: &str) -> Result<Option<Url>, Error> {
        let available = match self.link.site {
            "younow.com" => {
                let data = json(h)?;
                let code = data["errorCode"]
                    .as_u64()
                    .or_else(|| data["errorCode"].as_str()?.parse().ok())
                    .unwrap_or_default();
                if code == 247 {
                    self.info.name = format!("{id}.mp4");
                    return if self.download {
                        Err(Error::Restricted)
                    } else {
                        Ok(None)
                    };
                }
                if code > 0 || data["videoAvailable"] == false {
                    return Err(Error::NotFound);
                }
                if data["videoAvailable"] != true {
                    return Err(Error::Protocol);
                }
                let user = data["profileUrlString"].as_str().unwrap_or("null");
                let title = data["broadcastTitle"].as_str().unwrap_or("null");
                self.info.name = format!("{user}_{id} - {title}.mp4");
                data["hls"].as_str().is_some_and(|s| !s.is_empty())
            }
            "mediasetplay.mediaset.it" => {
                let data = json(h)?;
                self.info.name = format!("{}.mp4", data["title"].as_str().unwrap_or(id).trim());
                data["media"][0]["publicUrl"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
            }
            "javynow.com" => {
                if rx!(r#"id=["']deleted["']"#).is_match(h) {
                    return Err(Error::NotFound);
                }
                let title = first(rx!(r"<title>([^<]+) JavyNow</title>"), h)
                    .filter(|s| !s.eq_ignore_ascii_case("no title"))
                    .unwrap_or(id);
                self.info.name = format!("{}.mp4", title.trim());
                rx!(r"function\(p,a,c,k,e,d\)|application/x-mpegURL|\.m3u8").is_match(h)
            }
            _ => {
                if rx!(r">\s*Video is not found").is_match(h) {
                    return Err(Error::NotFound);
                }
                let title = og(h).unwrap_or(id).trim();
                self.info.name = format!(
                    "{}.mp4",
                    rx!(r"\.(?:mp4|avi|mkv|flv|webm)$").replace_all(title, "")
                );
                h.replace("\\/", "/").contains("/m3u8/")
            }
        };
        if !self.download {
            Ok(None)
        } else if available {
            Err(Error::Unsupported)
        } else {
            Err(Error::Protocol)
        }
    }
    fn gallery(&mut self, h: &str, id: &str, original: &Url) -> Result<Option<Url>, Error> {
        let title = first(rx!(r#"id=["']video_title["'][^>]*>\s*<h4>([^<]+)"#), h)
            .map(str::to_owned)
            .or_else(|| {
                first(rx!(r"/[0-9]+/([^/]+)\.html$"), original.path()).map(|v| v.replace('-', " "))
            })
            .ok_or(Error::Protocol)?;
        self.info.name = format!("{}.mp4", title.trim());
        let api = format!("https://www.givemegay.com/?action=show_download_link&gallery_id={id}");
        let body = self.page(Url::parse(&api).map_err(|_| Error::Protocol)?)?;
        let data = json(&body)?;
        let file = &data["data"];
        if file["filesize"].is_null() {
            errors(&body)?;
            return Err(Error::Protocol);
        }
        self.info.size = size(
            file["filesize"].as_str().ok_or(Error::Protocol)?,
            Some(true),
        );
        file["download_url"]
            .as_str()
            .map_or(Ok(None), |s| self.target(s))
    }
    fn shared(&mut self, h: &str, original: Url) -> Result<Option<Url>, Error> {
        let leaf = original
            .path_segments()
            .and_then(|mut p| p.next_back())
            .and_then(hostweb::text::url_name)
            .ok_or(Error::Protocol)?;
        if self.link.site == "volafile.org" {
            self.info.name=first(rx!(r"<title>Download ([^<]+) - Volafile\.org Live Filesharing (?:&|&amp;) Chat</title>"),h).map_or(leaf,str::to_owned);
            self.cookies.set_domain(
                original.host_str().ok_or(Error::Protocol)?,
                "allow-download",
                "1",
            );
            return Ok(Some(original));
        }
        self.info.name = leaf;
        self.info.size = first(rx!(r"th>\s*File Size\s*</th>\s*<td>([^<]+)</td>"), h)
            .and_then(|s| size(s, Some(true)));
        if !self.download {
            return Ok(None);
        }
        let form = jd_form::DocumentParser::new()
            .map_err(|_| Error::Protocol)?
            .forms(h)
            .map_err(|_| Error::Protocol)?
            .into_iter()
            .find(|f| rx!(r"Click here to download").is_match(&f.html))
            .ok_or(Error::Protocol)?;
        let mut url = self
            .link
            .url
            .join(form.action.as_deref().unwrap_or(""))
            .map_err(|_| Error::InvalidUrl)?;
        if url.origin() != self.link.url.origin() {
            return Err(Error::InvalidUrl);
        }
        let mut pairs = url::form_urlencoded::Serializer::new(String::new());
        for f in form.fields {
            if !f.field.disabled
                && let Some(k) = f.field.key
            {
                pairs.append_pair(&k, f.field.value.as_deref().unwrap_or_default());
            }
        }
        let body = pairs.finish();
        if form.method == jd_form::method::Method::Post {
            self.post = Some(body);
        } else if !body.is_empty() {
            url.set_query(Some(&body));
        }
        Ok(Some(url))
    }
}
