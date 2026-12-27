use super::{
    Error, HeaderMap, HeaderValue, Url, Visit, files::ajax, first, header, header_value, rx, size,
    wait,
};
use scraper::{Html, Selector};

pub(super) fn errors(url: &Url, text: &str) -> Result<(), Error> {
    if url.path().contains("/notfound/video_missing")
        || url.as_str().contains("code=DL_FileNotFound")
        || rx!(r#"Video not found<|class="play-error"|This video (?:was (?:deleted|removed)|has been deleted)"#).is_match(text)
        || rx!(r"The video (?:does not exist|is not active)|/404\.gif|fa fa-exclamation").is_match(text)
        || rx!(r"Your requested file is not found|No file found|File not found<|or access limited<|List file info failed|File was not found").is_match(text)
    {
        return Err(Error::NotFound);
    }
    if url.path() == "/upgrade"
        || rx!(r"daily downloadlimit|rate limit exceeded|Please wait, while downloading")
            .is_match(text)
    {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"Waiting time:").is_match(text) {
        let minutes = first(rx!(r#"id="min">([0-9]+)"#), text).and_then(|s| s.parse::<u64>().ok());
        let seconds = first(rx!(r#"id="sec">([0-9]+)"#), text).and_then(|s| s.parse::<u64>().ok());
        return Err(minutes
            .zip(seconds)
            .map_or(Error::RateLimited(None), |(m, s)| {
                wait(m.saturating_mul(60).saturating_add(s))
            }));
    }
    if rx!(r"You have got max allowed|Dostigli ste download limit").is_match(text) {
        return Err(wait(600));
    }
    if rx!(r"For parallel downloads please").is_match(text) {
        return Err(wait(300));
    }
    if rx!(r"downloadpw|Password Error").is_match(text) {
        return Err(Error::Restricted);
    }
    if rx!(r"premium (?:only|acount)|account required|Pristup ovom sadržaju imaju samo").is_match(text)
        || rx!(r"assets/images/no\.jpg|Your? are not authorized to see the video|Deine Nutzerrechte reichen|File is private and cannot be downloaded").is_match(text)
    {
        return Err(Error::AccountRequired);
    }
    if url.as_str().contains("capcha_incorrect")
        || rx!(r"g-recaptcha-response|cf-turnstile-response|captcha_required|captcha number error|secimginp|/cdn-cgi/challenge-platform/").is_match(text)
    {
        return Err(Error::CaptchaRequired);
    }
    Ok(())
}

pub(super) fn bytes(raw: &str) -> Option<u64> {
    let normalized = raw
        .replace("Гб", "GB")
        .replace("МБ", "MB")
        .replace("Мб", "MB")
        .replace("Кб", "KB");
    size(&normalized, Some(true))
}

impl Visit<'_> {
    fn start_page(&mut self) -> Result<(Url, String), Error> {
        let mut url = self.link.url.clone();
        let mut h = HeaderMap::new();
        match self.link.site {
            "bato.to" => {
                h = ajax();
                h.insert(
                    header::REFERER,
                    HeaderValue::from_static("https://bato.to/reader"),
                );
            }
            "tokyvideo.com" => self.cookies.set_domain(self.link.site, "lang", "en_US"),
            "yapfiles.ru" => url.set_query(Some("hq=1&adlt=1")),
            "model-kartei.de" => {
                self.cookies.set_domain(self.link.site, "mk4_language", "2");
                h.insert(header::REFERER, header_value(url.as_str())?);
                let page = self.request(
                    Url::parse("https://www.model-kartei.de/l.php?l=en")
                        .map_err(|_| Error::InvalidUrl)?,
                    None,
                    h.clone(),
                )?;
                if page.0.path() == url.path() {
                    return Ok(page);
                }
            }
            _ => {}
        }
        self.request(url, None, h)
    }
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let (url, mut html) = self.start_page()?;
        self.link.url = url;
        if self.link.site == "grabitshare.com" {
            if let Some(href) = first(rx!(r#"The document has moved <a href="([^"]+)""#), &html) {
                let next = self.link.url.join(href).map_err(|_| Error::InvalidUrl)?;
                (self.link.url, html) = self.page(next)?;
            }
            return self.grab(html);
        }
        match self.link.site {
            "tropicshare.com" => self.tropic(&html),
            "fileskachat.com" => {
                if let Some(name) = first(rx!(r"Файл:</td><td[^>]*>([^<]+)"), &html) {
                    name.clone_into(&mut self.info.name);
                }
                self.info.size = first(rx!(r"Размер:\s*([^<]+)"), &html).and_then(bytes);
                self.target(&format!("/getfile/{}", self.link.fid))
            }
            "cloudgenic.net" => {
                if let Some(name) = first(rx!(r"title>\s*Download\s*([^<]+)"), &html) {
                    name.clone_into(&mut self.info.name);
                }
                if !self.download {
                    return Ok(None);
                }
                if rx!(r"<b>Status:?\s*</b>[^<]*only for").is_match(&html) {
                    return Err(Error::AccountRequired);
                }
                self.target(
                    first(rx!(r#"window\.location\.href\s*=\s*["']([^"']+)"#), &html)
                        .ok_or(Error::Protocol)?,
                )
            }
            "yapfiles.ru" => self.yap(&html),
            "bato.to" => {
                let image = rx!(
                    r#"src=["'](https?://[a-z0-9_]+\.(?:batoto\.net|bato\.to)/comics/(?:[^/"']+/)+read[^/"']+/[^"']+\.[a-z]+)["']"#
                );
                let src = first(image, &html).ok_or(Error::Protocol)?;
                let title = first(rx!(r"document\.title\s*=\s*'([^']+) \| Batoto!"), &html)
                    .unwrap_or(&self.link.fid);
                self.info.name =
                    format!("{title}.{}", src.rsplit('.').next().ok_or(Error::Protocol)?);
                self.target(src)
            }
            _ => self.video(html),
        }
    }

    fn yap(&mut self, html: &str) -> Result<Option<Url>, Error> {
        let part = self
            .link
            .url
            .path()
            .strip_prefix("/show")
            .and_then(|s| s.strip_suffix(".html"))
            .ok_or(Error::Protocol)?;
        let ext = part.rsplit('.').next().ok_or(Error::Protocol)?;
        let name = first(rx!(r"<title>ЯП файлы - ([^<]+)"), html)
            .or_else(|| first(rx!(r#"property="og:title" content="([^"]+)"#), html))
            .map_or_else(|| part.replace('/', "_"), str::to_owned);
        self.info.name = format!("{}.{ext}", name.trim_end_matches(&format!(".{ext}")));
        self.info.size = first(rx!(r"размер:\s*([^<]+)"), html).and_then(bytes);
        let token = first(rx!(r#"token=([^"'&\s]+)"#), html)
            .map_or_else(String::new, |v| format!("&token={v}"));
        self.target(&format!("/files{part}?hq=1{token}"))
    }

    fn grab(&mut self, mut html: String) -> Result<Option<Url>, Error> {
        if let Some(name) = first(rx!(r#"title="Click this to report ([^"]*)""#), &html)
            .or_else(|| first(rx!(r#"<font size="4">([^<]+)"#), &html))
        {
            if name.is_empty() {
                return Err(Error::NotFound);
            }
            name.clone_into(&mut self.info.name);
        }
        self.info.size = first(rx!(r"File ?size:</b></td>\s*<td[^>]*>([^<]+)"), &html)
            .or_else(|| first(rx!(r"&nbsp;</font>([^<]+?)&nbsp;"), &html))
            .and_then(bytes);
        if !self.download {
            return Ok(None);
        }
        for selector in [
            "form[name=myform],form[name=validateform],form[name=valideform],form[name=verifyform]",
            "form:has(input[name=downloadtype])",
        ] {
            if html.contains("captcha.php") {
                return Err(Error::CaptchaRequired);
            }
            let doc = Html::parse_document(&html);
            let forms = Selector::parse(selector).map_err(|_| Error::Protocol)?;
            let Some(form) = doc.select(&forms).next() else {
                continue;
            };
            let mut url = self
                .link
                .url
                .join(form.attr("action").unwrap_or(""))
                .map_err(|_| Error::InvalidUrl)?;
            if url.origin() != self.link.url.origin() {
                return Err(Error::InvalidUrl);
            }
            let inputs = Selector::parse("input[name]").map_err(|_| Error::Protocol)?;
            let mut q = url::form_urlencoded::Serializer::new(String::new());
            for input in form.select(&inputs) {
                if let Some(name) = input.attr("name") {
                    q.append_pair(name, input.attr("value").unwrap_or(""));
                }
            }
            let params = q.finish();
            let body = if form
                .attr("method")
                .is_some_and(|m| m.eq_ignore_ascii_case("post"))
            {
                Some(params)
            } else {
                url.set_query(Some(&params));
                None
            };
            (self.link.url, html) = self.request(url, body, HeaderMap::new())?;
        }
        let src = first(
            rx!(r#"((?:https?://[a-z0-9.-]+)?/getfile\.php\?id=[0-9]+[^"'<>\s]*)"#),
            &html,
        )
        .ok_or(Error::Protocol)?;
        self.target(src)
    }
}
