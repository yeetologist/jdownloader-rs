use super::{Error, HeaderMap, Url, Visit, decode, first, rx, size, validate, wait};
use crate::collection::{FileCategory, extract_extension_ref, filename_without_extension};
use scraper::{Html, Selector};

pub(super) fn errors(url: &Url, text: &str) -> Result<(), Error> {
    if url.path().contains("removed.php")
        || rx!(r"Upload not found|File not found|This video has been remove|Video Unavailable")
            .is_match(text)
        || rx!(r"Файл не найден|لم نتمكن من إيجاد الملف|запрашиваемая страница не найдена")
            .is_match(text)
        || rx!(r#"<font size="8">404</font>"#).is_match(text)
    {
        return Err(Error::NotFound);
    }
    if rx!(r"captcha_required|g-recaptcha|h-captcha|cf-turnstile|/cdn-cgi/challenge-platform/")
        .is_match(text)
    {
        return Err(Error::CaptchaRequired);
    }
    if rx!(r"premium[- ]only|account required|login required").is_match(text) {
        return Err(Error::AccountRequired);
    }
    if let Some(s) =
        first(rx!(r"please wait\s+([0-9]+)\s+seconds"), text).and_then(|n| n.parse().ok())
    {
        return Err(wait(s));
    }
    if rx!(r"rate limit exceeded|download limit reached|too many requests").is_match(text) {
        return Err(Error::RateLimited(None));
    }
    if rx!(r"access denied|invalid password").is_match(text) {
        return Err(Error::Restricted);
    }
    Ok(())
}

fn bytes(text: Option<&str>) -> Option<u64> {
    size(text?, Some(true))
}

impl Visit<'_> {
    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let path = self.link.url.path();
        if self.link.site == "worldclips.ru" && rx!(r"^/clips/(top|new)/[0-9]+$").is_match(path)
            || self.link.site == "softpedia.com" && rx!(r"/index[0-9]*\.shtml$").is_match(path)
        {
            return Err(Error::NotFound);
        }
        let (url, h) = self.page(self.link.url.clone())?;
        self.link.url = url;
        match self.link.site {
            "softpedia.com" => self.softpedia(&h),
            "coolrom.com" => self.coolrom(&h),
            "getshared.com" => self.shared(&h),
            "top4top.io" => self.top(&h),
            "worldclips.ru" => self.world(&h),
            "mega.dp.ua" => self.mega(&h),
            "youjizz.com" => self.youjizz(&h),
            "girlfriendvideos.com" => self.girlfriend(&h),
            "ivoox.com" => self.ivoox(&h),
            "pixabay.com" => self.pixabay(&h),
            "turboviplay.com" => self.turbo(&h),
            _ => Err(Error::InvalidUrl),
        }
    }

    fn form(&self, h: &str, selector: &str) -> Result<(Url, Option<String>), Error> {
        let html = Html::parse_document(h);
        let forms = Selector::parse(selector).map_err(|_| Error::Protocol)?;
        let form = html.select(&forms).next().ok_or(Error::Protocol)?;
        let action = form.value().attr("action").ok_or(Error::Protocol)?;
        let mut url = self.link.url.join(action).map_err(|_| Error::Protocol)?;
        validate(self.link.site, &url)?;
        if url.origin() != self.link.url.origin() {
            return Err(Error::InvalidUrl);
        }
        let inputs = Selector::parse("input[name]:not([disabled])").map_err(|_| Error::Protocol)?;
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        for input in form.select(&inputs) {
            let v = input.value();
            match v.attr("type").unwrap_or_default() {
                "button" | "submit" | "reset" | "file" => continue,
                "checkbox" | "radio" if v.attr("checked").is_none() => continue,
                _ => {}
            }
            if let Some(name) = v.attr("name") {
                params.append_pair(name, v.attr("value").unwrap_or_default());
            }
        }
        let data = params.finish();
        if form
            .value()
            .attr("method")
            .is_some_and(|m| m.eq_ignore_ascii_case("post"))
        {
            Ok((url, Some(data)))
        } else {
            if !data.is_empty() {
                url.set_query(Some(&data));
            }
            Ok((url, None))
        }
    }

    fn shared(&mut self, h: &str) -> Result<Option<Url>, Error> {
        self.info.name = format!("file-{}.zip", self.link.fid);
        if rx!(r#"action=["'][^"']*handler/password"#).is_match(h) {
            return self.blocked(Error::Restricted);
        }
        if rx!(r#"id=["']stats-total["'][^>]*>\s*1\s*<"#).is_match(h)
            && let Some(n) = first(rx!(r#"class=["']name["'][^>]*>([^<]+)"#), h)
        {
            let n = n.trim();
            self.info.name = if n.to_ascii_lowercase().ends_with(".zip") {
                n.to_owned()
            } else if extract_extension_ref(n)
                .is_some_and(|ext| FileCategory::from_extension(ext) != FileCategory::Other)
            {
                format!("{}.zip", filename_without_extension(n))
            } else {
                format!("{n}.zip")
            };
        }
        self.info.size = bytes(first(rx!(r">([^<]+)</b>\s*<br\s*/?>\s*Total size"), h));
        if !self.download {
            return Ok(None);
        }
        let (url, post) = self.form(h, "form[action$='handler/download']")?;
        self.post = post;
        Ok(Some(url))
    }

    fn top(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        self.info.name = first(
            rx!(r#"class=["']title_page["'][^>]*>([^<]+?)\s*\| تحميل"#),
            h,
        )
        .map_or_else(
            || fid.replace('-', "."),
            |name| {
                format!(
                    "{}.{}",
                    name.trim(),
                    fid.rsplit_once('-').map_or("zip", |(_, ext)| ext)
                )
            },
        );
        self.info.size = bytes(first(rx!(r">حجم الملف</td>\s*<td[^>]*>([^<]+)"), h));
        if !self.download {
            return Ok(None);
        }
        let (url, post) = self.form(h, "form[action*='/process/']")?;
        let (_, body) = self.request(url, post, HeaderMap::new())?;
        self.target(
            first(rx!(r#"(https?://[^/<> "']+/f_[^<>"'\s]+)"#), &body).ok_or(Error::Protocol)?,
        )
    }

    fn mega(&mut self, h: &str) -> Result<Option<Url>, Error> {
        self.info.name = self
            .link
            .url
            .path()
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?
            .to_owned();
        if rx!(r#"name=["']pass["']"#).is_match(h) {
            return self.blocked(Error::Restricted);
        }
        if let Some(name) = first(rx!(r#"class=["']urlfile["'][^>]*>([^<]+)"#), h) {
            name.clone_into(&mut self.info.name);
        }
        if !self.download {
            return Ok(None);
        }
        self.target(
            first(
                rx!(r#"class=["']hidden-link["'][^>]*data-link=["'](https://[^"']+)"#),
                h,
            )
            .ok_or(Error::Protocol)?,
        )
    }

    fn world(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let row = first(rx!(r#"<tr class=["']off["']>(.*?)</tr>"#), h).ok_or(Error::Protocol)?;
        let mut cells = rx!(r"<td>([^<]*)</td>")
            .captures_iter(row)
            .filter_map(|c| c.get(1).map(|m| m.as_str()));
        let units = cells
            .next()
            .ok_or(Error::Protocol)?
            .replace('Г', "G")
            .replace('М', "M")
            .replace(['к', 'К'], "K")
            .replace(['Б', 'б'], "B");
        self.info.size = bytes(Some(&units));
        let ext = cells.next().ok_or(Error::Protocol)?;
        let name = self.link.fid.replace('/', " - ").replace('+', " ");
        self.info.name = format!(
            "{}.{ext}",
            percent_encoding::percent_decode_str(&name).decode_utf8_lossy()
        );
        self.blocked(Error::AccountRequired)
    }

    fn coolrom(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let fallback = self
            .link
            .url
            .path()
            .rsplit('/')
            .next()
            .ok_or(Error::Protocol)?
            .trim_end_matches(".php");
        self.info.name = first(rx!(r"Dateiname:\s*</b>\s*([^<]+)"), h)
            .unwrap_or(fallback)
            .to_owned();
        self.info.size = bytes(first(rx!(r"Dateigröße:\s*</b>\s*([^<]+)"), h));
        if !self.download {
            return Ok(None);
        }
        let url = self
            .link
            .url
            .join(&format!("/dlpop.php?id={}", self.link.fid))
            .map_err(|_| Error::Protocol)?;
        let (_, body) = self.page(url)?;
        self.target(
            first(
                rx!(r#"(https?://[^/"'<>\s]+/dli?/[0-9]+/[^<>"'\s]+)"#),
                &body,
            )
            .ok_or(Error::Protocol)?,
        )
    }

    fn softpedia(&mut self, h: &str) -> Result<Option<Url>, Error> {
        let names = [
            rx!(r#"FILENAME:.*?title=["']([^"']+)"#),
            rx!(r"google_ad_section_start --><h1>([^<]+)"),
            rx!(r"Softpedia guarantees that <b>([^<]+)"),
            rx!(r#"yahooBuzzArticleHeadline = "([^"]+)"#),
            rx!(r#"og:title["'] content=["'](?:Download )?([^"']+?)(?: Download)?["']"#),
            rx!(r#"title="Click here to download ([^"]+)"#),
            rx!(
                r"<title>(?:(?:Free )?Download )?([^<]+?)(?: Free Download)?(?: - Softpedia)?</title>"
            ),
        ];
        if let Some(name) = names.iter().find_map(|re| first(re, h)) {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = bytes(first(rx!(r"([0-9.]+ [GMK]B)"), h));
        if !self.download {
            return Ok(None);
        }
        let id = first(rx!(r"spjs_prog_id\s*=\s*([0-9]+)"), h).ok_or(Error::Protocol)?;
        let root = first(rx!(r#"sp_xaja_root\s*=\s*["']([^"']+)"#), h).ok_or(Error::Protocol)?;
        let url = self
            .link
            .url
            .join(&format!("{root}_xaja/dlinfo.php"))
            .map_err(|_| Error::Protocol)?;
        let (base, body) = self.request(url, Some(format!("t=15&id={id}")), HeaderMap::new())?;
        let body = decode(&body);
        let mirror = first(
            rx!(r#"["']([^"'<>]*dyn-postdownload\.php/[^"'<>]+)"#),
            &body,
        )
        .or_else(|| {
            rx!(r#"(/dyn-postdownload\.php\?p=([0-9]+)&t=[0-9]+&i=[0-9]+)"#)
                .captures_iter(&body)
                .filter(|c| c.get(2).is_some_and(|m| m.as_str() == id))
                .filter_map(|c| c.get(1).map(|m| m.as_str()))
                .max_by_key(|s| s.ends_with("&t=0&i=1"))
        })
        .ok_or(Error::Protocol)?;
        let (_, body) = self.page(base.join(mirror).map_err(|_| Error::Protocol)?)?;
        let src = first(rx!(r#";\s*url=(https?://[^"']+)"#), &body)
            .or_else(|| first(rx!(r#"please <a href=["'](https?://[^"']+)"#), &body))
            .or_else(|| {
                first(
                    rx!(r#"(https?://download[^/]+\.softpedia\.com/dl/[^"']+)"#),
                    &body,
                )
            })
            .ok_or(Error::Protocol)?;
        self.target(src)
    }
}
