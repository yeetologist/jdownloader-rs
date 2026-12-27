use super::{Error, Url, Value, Visit, first, links, rx, size, wait};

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

fn note(h: &str) -> Result<&str, Error> {
    if rx!("This note either is private or has been deleted").is_match(h) {
        return Err(Error::NotFound);
    }
    first(
        rx!(r#"href\s*=\s*["'](https?[^<>"']+)["']>\s*Download Link\s*:\s*Click Here"#),
        h,
    )
    .or_else(|| {
        first(
            rx!(r#"<div class\s*=\s*["']plaintext[^"']*["']>([^<>]+)</div>"#),
            h,
        )
    })
    .or_else(|| first(rx!(r#"<div class\s*=\s*["']richtext["']>(.*?)</div>"#), h))
    .ok_or(Error::Protocol)
}
pub(super) fn note_response(h: &str) -> Result<super::Response, Error> {
    errors(h)?;
    let text = note(h)?;
    http::Response::builder()
        .header("content-type", "text/plain; charset=utf-8")
        .header("content-length", text.len())
        .body(Box::new(std::io::Cursor::new(text.as_bytes().to_vec())) as _)
        .map_err(|_| Error::Protocol)
}
impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let id = self.link.fid.clone();
        let site = self.link.site;
        let original = self.link.url.clone();
        let endpoint = match site {
            "abbywinters.com" | "adultempire.com" | "bentbox.co" | "camvault.xyz" | "mygf.com" => {
                return Err(Error::AccountRequired);
            }
            "bangbros.com" if original.host_str() == Some("members.bangbros.com") => {
                return Err(Error::AccountRequired);
            }
            _ if links::ard(site) => return self.target(original.as_str()),
            "aparat.com" => format!(
                "https://www.aparat.com/api/fa/v1/video/video/show/videohash/{id}?pr=1&mf=1"
            ),
            "blockfilestore.com" => {
                format!("https://www.blockfilestore.com/api/file/get-public-file?fileId={id}")
            }
            _ if site.starts_with("amazon.") && !original.query_pairs().any(|(k, _)| k == "s") => {
                format!(
                    "https://www.{site}/drive/v1/shares/{id}?shareId={id}&resourceVersion=V2&ContentType=JSON&asset=ALL"
                )
            }
            _ => original.to_string(),
        };
        let h = self.page(Url::parse(&endpoint).map_err(|_| Error::InvalidUrl)?)?;
        match site {
            "anotepad.com" => {
                note(&h)?;
                let title = first(
                    rx!(r#"span class=["']note_title["'][^>]*>([^<]+)</span>"#),
                    &h,
                )
                .unwrap_or(&id)
                .trim();
                self.info.name = format!("{title}.txt");
                Ok(Some(self.link.url.clone()))
            }
            "adrive.com" => self.adrive(&h),
            "blockfilestore.com" => {
                let data: Value = serde_json::from_str(&h).map_err(|_| Error::Protocol)?;
                let result = data["result"].as_object().ok_or(Error::NotFound)?;
                result
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or(Error::Protocol)?
                    .clone_into(&mut self.info.name);
                self.info.size = result.get("size").and_then(Value::as_u64);
                self.target(
                    result
                        .get("url")
                        .and_then(Value::as_str)
                        .ok_or(Error::Protocol)?,
                )
            }
            _ if links::buzz(site) => self.buzz(&h),
            _ if site.starts_with("amazon.") => self.amazon(&h),
            _ => self.media(&h, &id),
        }
    }
    fn buzz(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if self.link.url.path().ends_with("/notfound")
            || rx!(r">\s*File Not Found Or Deleted").is_match(h)
        {
            return Err(Error::NotFound);
        }
        if let Some(title) = first(
            rx!(r#"<meta[^>]+name=["']title["'][^>]+content=["']([^"]+?)["']\s*/?>"#),
            h,
        )
        .or_else(|| first(rx!(r#"<meta[^>]+content="([^"]+)"[^>]+name="title""#), h))
        {
            title.trim().clone_into(&mut self.info.name);
        }
        self.info.size =
            first(rx!(r"Size - ([^<]+) \| Views - [0-9]+"), h).and_then(|v| size(v, Some(true)));
        self.target(&format!(
            "{}/download",
            self.link.url.path().trim_end_matches('/')
        ))
    }
    fn adrive(&self, h: &str) -> Result<Option<Url>, Error> {
        if self.link.url.path() == "/login"
            || rx!("no longer available publicly|non-valid ADrive").is_match(h)
        {
            return Err(Error::NotFound);
        }
        let src = first(
            rx!(r#"["']((?:https?://[^/"']+)?/public/view/[^<>"']+)["']"#),
            h,
        )
        .or_else(|| {
            first(
                rx!(r#"<iframe[^>]+src="(https?://[a-z0-9]+\.adrive\.com/public/[^"]+\.html)""#),
                h,
            )
        })
        .ok_or(Error::Unsupported)?;
        self.target(src)
    }
    fn amazon(&mut self, h: &str) -> Result<Option<Url>, Error> {
        if rx!(r#"="error_page"|"message"\s*:\s*"(?:ShareId does not exist|Due to)"#).is_match(h) {
            return Err(Error::NotFound);
        }
        if h.trim_start().starts_with('{') {
            let data: Value = serde_json::from_str(h).map_err(|_| Error::Protocol)?;
            let node = &data["nodeInfo"];
            if node["kind"] != "FILE" {
                return Err(Error::Unsupported);
            }
            node["name"]
                .as_str()
                .ok_or(Error::Protocol)?
                .clone_into(&mut self.info.name);
            self.info.size = node["contentProperties"]["size"].as_u64();
            return self.target(node["tempLink"].as_str().ok_or(Error::Protocol)?);
        }
        first(rx!(r#"(?:fileName = "|class='file_name'>)([^<>"]+)"#), h)
            .ok_or(Error::Protocol)?
            .trim()
            .clone_into(&mut self.info.name);
        self.info.size = first(rx!(r#"(?:fSize = "|class="file_size">)([^<>"]+)"#), h)
            .and_then(|v| size(v, Some(true)));
        if !self.download {
            return Ok(None);
        }
        self.target(
            first(rx!(r#"downloadUrl: encodeURI\("(/[^<>"]+)"\)"#), h).ok_or(Error::Unsupported)?,
        )
    }
}
