use super::{Error, Url, Visit, decode, first, rx, size, wait};
use crate::hostweb::text::url_name;
use scraper::{Html, Selector};

pub(super) fn errors(site: &str, s: &str) -> Result<(), Error> {
    let missing = match site {
        "animegg.org" => rx!(r"animegg-unavailable\.jpg|No\s+videos exist for this episode"),
        "dlupload.com" => rx!(r"Sorry, there's nothing at this address"),
        "wikifortio.com" => rx!(r"doesn't exist or has expired|We are sorry but file '"),
        "yourfilestore.com" => rx!(
            r"I cannot find what you|<h1>\s*Sorry!\s*</h1>|It looks like you got something wrong"
        ),
        "zoom.us" => rx!(r#"class=["']error-message["']"#),
        "realgfporn.com" => rx!(
            r#"class=["']deleted["']|Free Amateur and Homemade Porn Videos\s+– Real Girlfriend Porn"#
        ),
        _ => rx!(r"Not found err:1002"),
    };
    if missing.is_match(s) {
        return Err(Error::NotFound);
    }
    let account = rx!(
        r"premium only|premium account required|login required|account required|Sign up now to watch this video"
    );
    if account.is_match(s) {
        return Err(Error::AccountRequired);
    }
    if rx!(r"File is password protected|>\s*Enter password|Folder password required").is_match(s) {
        return Err(Error::Restricted);
    }
    if rx!(r"captcha_required|needRecaptcha\s*:\s*true|cf-turnstile-response|captcha_key")
        .is_match(s)
        || site != "dlupload.com" && rx!(r"g-recaptcha|h-captcha").is_match(s)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"reached your [0-9]+-hour download limit").is_match(s) {
        return Err(wait(300));
    }
    Ok(())
}

impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        if self.link.site == "imgbank.cz" {
            self.cookies
                .set_domain("imgbank.cz", "USER_SELECTED_LANG", "en");
        }
        let (url, s) = self.page(self.link.url.clone())?;
        self.referer = url;
        match self.link.site {
            "dlupload.com" => self.dlupload(&s),
            "wikifortio.com" => Ok(Some(self.wiki(&s))),
            "imgbank.cz" => {
                let src = first(rx!(r#"rel=["']image_src["']\s+href=["']([^"']+)"#), &s)
                    .ok_or(Error::Protocol)?;
                let media = self.target(src)?;
                if let Some(name) = media
                    .as_ref()
                    .and_then(Url::path_segments)
                    .and_then(|mut p| url_name(p.next_back()?))
                {
                    self.info.name = name;
                }
                Ok(media)
            }
            "yourfilestore.com" => {
                let fallback = self
                    .link
                    .url
                    .path_segments()
                    .and_then(|mut p| url_name(p.next_back()?.strip_suffix(".html")?));
                self.info.name = first(rx!(r"have requested\s*<strong>([^<]+)"), &s)
                    .map(|s| s.replace('\\', ""))
                    .or(fallback)
                    .ok_or(Error::Protocol)?;
                self.target("/get/file")
            }
            "literotica.com" => self.story(&s),
            _ => self.video(&s),
        }
    }
    fn wiki(&mut self, s: &str) -> Url {
        let name = first(rx!(r"File name:\s*<strong>([^<]+)"), s)
            .or_else(|| first(rx!(r#"name=["']fileName["']\s+value=["']([^"']+)"#), s))
            .unwrap_or(&self.link.fid);
        name.clone_into(&mut self.info.name);
        self.info.size = first(rx!(r"Size:</td>\s*<td>([^<]+)"), s).and_then(|v| size(v, None));
        self.post = Some(
            url::form_urlencoded::Serializer::new(String::new())
                .append_pair("act", "download")
                .append_pair("fid", &self.link.fid)
                .append_pair("fileName", decode(name).trim())
                .finish(),
        );
        self.link.url.clone()
    }
    fn dlupload(&mut self, s: &str) -> Result<Option<Url>, Error> {
        if let Some(name) =
            first(rx!(r"<title>\s*DLUpload -([^<]+)</title>"), s).filter(|n| !n.trim().is_empty())
        {
            name.clone_into(&mut self.info.name);
        } else if rx!(r"<h4[^>]*>File Information</h4>").is_match(s) {
            return Err(Error::NotFound);
        }
        self.info.size =
            first(rx!(r"File Size\s*</td>\s*<td[^>]*>([^<]+)"), s).and_then(|v| size(v, None));
        if !self.download {
            return Ok(None);
        }
        self.cookies
            .set_domain("dlupload.com", "RedirectCookies", "FilePage2");
        let (url, form) = self.page(self.join(&format!("/FilePage2/{}", self.link.fid))?)?;
        self.referer = url;
        let doc = Html::parse_document(&form);
        let forms = Selector::parse("form[action]").map_err(|_| Error::Protocol)?;
        let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
        let f = doc
            .select(&forms)
            .find(|f| f.attr("action").is_some_and(|a| a.contains("/Download/")))
            .ok_or(Error::Protocol)?;
        let action = self
            .referer
            .join(f.attr("action").ok_or(Error::Protocol)?)
            .map_err(|_| Error::InvalidUrl)?;
        if action.origin() != self.referer.origin() {
            return Err(Error::InvalidUrl);
        }
        let token = std::env::var("JD_DLUPLOAD_CAPTCHA")
            .ok()
            .filter(|v| !v.is_empty())
            .ok_or(Error::CaptchaRequired)?;
        let mut fields = url::form_urlencoded::Serializer::new(String::new());
        let blank = ["ContinentName", "CountryName", "CityName"];
        for i in f.select(&inputs) {
            if let Some(k) = i
                .attr("name")
                .filter(|k| !blank.contains(k) && *k != "g-recaptcha-response")
            {
                fields.append_pair(k, i.attr("value").unwrap_or_default());
            }
        }
        for k in blank {
            fields.append_pair(k, "");
        }
        self.post = Some(fields.append_pair("g-recaptcha-response", &token).finish());
        self.cookies
            .set_domain("dlupload.com", "RedirectCookies", "FilePage3");
        Ok(Some(action))
    }
}
