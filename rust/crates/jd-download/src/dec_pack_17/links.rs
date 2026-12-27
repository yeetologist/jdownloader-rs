use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, Page, Result, Url, decode,
    extract_plaintext_urls, field, first, is_container, join, json, leaf, number, parse_http_url,
    referer_headers, required, rx, size, url, url_name, values,
};
use scraper::{Html, Selector};

impl Crawler<'_> {
    pub(super) fn art(&mut self, u: &Url) -> Result<()> {
        let index = rx!(
            r"^/members(?:/(?:messages|community|contact|streaming|index|updates|videos|models|favorite))?/?$"
        );
        if index.is_match(u.path()) {
            return Err(Error::Empty);
        }
        if !rx!(r"\.(mp4|wmv|mov|zip)$").is_match(u.path()) {
            return Err(Error::AccountRequired);
        }
        self.push(Entry::new(u.clone()).with_name(url_name(leaf(u))));
        Ok(())
    }
    pub(super) fn xiao(&mut self, u: &Url) -> Result<()> {
        let id = leaf(u);
        self.add(&match u.path().split('/').nth(1) {
            Some("videoh") => format!("https://mydaddy.cc/video/{id}/"),
            Some("videovideotr") => format!("https://www.porntrex.com/embed/{id}"),
            _ => format!("https://sxyprn.com/post/{id}.html"),
        })
    }
    pub(super) fn html(&mut self, u: &Url) -> Result<()> {
        let p = if matches!(self.site, "ex.ua" | "xxxaporn.com") {
            let p = self.request(u, &HeaderMap::new(), None, false)?;
            if let Some(dest) = p.location {
                if dest.host_str() == Some("www.ex.ua") && dest.path() == "/" {
                    return Err(Error::NotFound);
                }
                self.push(Entry::new(dest));
                return Ok(());
            }
            p
        } else {
            self.get(u)?
        };
        let s = p.body.as_str();
        match self.site {
            "wikifeet.com" => self.wiki(u, s)?,
            "wittytv.it" => {
                if let Some(id) = first(rx!(r#"var currentGUID\s*=\s*["'](FD\d+)"#), s) {
                    self.add(&format!(
                        "https://www.mediasetplay.mediaset.it/video/dummy/dummy2_{id}"
                    ))?;
                } else {
                    self.add(u.as_str())?;
                }
            }
            "wnacg.org" => {
                let path = required(
                    rx!(r#"down_btn[^"']*["']\s*href\s*=\s*["']((?:https?:)?//[^"']+)"#),
                    s,
                )?;
                let name = first(rx!(r#"download_filename["']>\s*(.*?)\s*</p"#), s).map(decode);
                self.push(Entry::new(join(&p.url, path)?).with_name(name));
            }
            "wolfstream.tv" => {
                let form = values(rx!(r"(<form\b.*?</form>)"), s)
                    .find(|f| rx!(r#"<input\b[^>]*\bname\s*=\s*["']?id\b"#).is_match(f))
                    .ok_or(Error::Protocol)?;
                self.push(Entry::new(join(
                    &p.url,
                    required(rx!(r#"<form\b[^>]*\baction=["']([^"']+)"#), form)?,
                )?));
            }
            "worldstarhiphop.com" => self.world(&p)?,
            "xchina.co" => self.china(&p)?,
            "xporn.to" => self.player(&p)?,
            "xxxaporn.com" if s.contains("No htmlCode read") => return Err(Error::NotFound),
            "xxxaporn.com" => self.add(
                first(
                    rx!(r#"(http://(?:www\.)?submityourflicks\.com/embedded/\d+)"#),
                    s,
                )
                .ok_or(Error::Unsupported)?,
            )?,
            "ex.ua" => return Err(Error::Protocol),
            "zaycev.net" => self.artist(&p)?,
            "zophar.net" => {
                if !is_container(&p.url) {
                    return Err(Error::NotFound);
                }
                let path = first(rx!(r#"["'](https?://[^/"']+/download_file/\d+)["']"#), s)
                    .ok_or(Error::NotFound)?;
                let bytes = first(
                    rx!(r#"Filesize</b></td>.*?<td align=["']right["']>([\d.]+ (?:KB|MB|B))"#),
                    s,
                )
                .and_then(|x| size(x, None));
                self.push(
                    Entry::new(url(path)?)
                        .with_size(bytes)
                        .with_name(url_name(leaf(u).trim_end_matches(".html"))),
                );
            }
            _ => self.wordpress(&p),
        }
        Ok(())
    }
    fn wordpress(&mut self, p: &Page) {
        let s = &p.body;
        if self.site == "cgpersia.com" {
            for block in values(rx!(r"<pre>\s*([^<]+)</pre>"), s) {
                for link in extract_plaintext_urls(block, None) {
                    self.push(Entry::new(link));
                }
            }
            return;
        }
        self.title = first(rx!(r"<title>([^<]+)"), s).map(decode);
        let pass =
            first(rx!(r"Passwor[td](?:</?\w+>|\s|:|\|)+([^<|]+)"), s).map(|x| decode(x.trim()));
        let bytes = first(rx!(r">\s*([\d.]+ (?:MB|GB))\s*<br"), s).and_then(|x| size(x, None));
        for path in values(rx!(r#"\bhref\s*=\s*["']((?:https?://|//|&#x)[^"']+)"#), s) {
            if let Some(link) = parse_http_url(path, Some(&p.url))
                && !is_container(&link)
                && !rx!(r"\.(css|xml)").is_match(link.path())
            {
                self.push(
                    Entry::new(link)
                        .with_size(bytes)
                        .with_password(pass.clone())
                        .with_referer((self.site == "hi10anime.com").then(|| p.url.clone())),
                );
            }
        }
    }
    fn artist(&mut self, p: &Page) -> Result<()> {
        self.title = first(
            rx!(r#"schema.org/MusicGroup["'][^>]*>\s*<meta content=["']([^"']+)"#),
            &p.body,
        )
        .map(decode);
        for path in values(
            rx!(r#"href=["'](/pages/\d+/\d+\.shtml)["'][^>]*track-link"#),
            &p.body,
        ) {
            self.push(Entry::new(join(&p.url, path)?));
        }
        if self.items.is_empty() {
            if rx!(r">\s*(Нет информации|Композиций не найдено)\s*<").is_match(&p.body)
            {
                return Err(Error::NotFound);
            }
            if !rx!(r">\s*0\s*треков\s*<").is_match(&p.body) {
                return Err(Error::Protocol);
            }
        }
        Ok(())
    }
    pub(super) fn short(&mut self, u: &Url) -> Result<()> {
        let p = self.request(u, &HeaderMap::new(), None, false)?;
        if let Some(dest) = p.location {
            return Err(if dest.host_str() == Some("recaptcha.cloud") {
                Error::CaptchaRequired
            } else {
                Error::Unsupported
            });
        }
        let q = self.submit(&p, false)?;
        let wait = required(rx!(r#""counter_value":\s*(\d+)"#), &q.body)?
            .parse::<u32>()
            .map_err(|_| Error::Protocol)?;
        if wait > 60 {
            return Err(Error::RateLimited(Some(std::time::Duration::from_secs(
                wait.into(),
            ))));
        }
        self.wait(wait * 4)?;
        let v = json(&self.submit(&q, true)?.body)?;
        match number(&v["code"]) {
            Some(400) => Err(Error::RateLimited(None)),
            Some(403) => Err(Error::Restricted),
            _ if v["status"] == "error" => Err(Error::NotFound),
            _ => {
                field(&v["status"])?;
                self.add(field(&v["url"])?)
            }
        }
    }
    fn submit(&mut self, p: &Page, last: bool) -> Result<Page> {
        let html = Html::parse_document(&p.body);
        let select = Selector::parse(if last {
            "form[action='/links/go']"
        } else {
            "form#form-continue"
        })
        .map_err(|_| Error::Protocol)?;
        let form = html.select(&select).next().ok_or(Error::Protocol)?;
        let mut dest = join(
            &p.url,
            form.attr("action")
                .filter(|x| !x.is_empty())
                .unwrap_or(p.url.as_str()),
        )?;
        if dest.origin() != p.url.origin() {
            return Err(Error::Unsupported);
        }
        let mut params = url::form_urlencoded::Serializer::new(String::new());
        for el in form
            .select(&Selector::parse("input[name]:not([disabled])").map_err(|_| Error::Protocol)?)
        {
            if let Some(name) = el.attr("name") {
                params.append_pair(name, el.attr("value").unwrap_or_default());
            }
        }
        let mut headers = referer_headers(&p.url);
        if last {
            self.cookies
                .set_domain(p.url.host_str().ok_or(Error::Protocol)?, "ab", "2");
            headers.insert(
                "x-requested-with",
                HeaderValue::from_static("XMLHttpRequest"),
            );
        }
        let body = if form
            .attr("method")
            .is_some_and(|x| x.eq_ignore_ascii_case("post"))
        {
            Some(params.finish())
        } else {
            dest.set_query(Some(&params.finish()));
            None
        };
        self.request(&dest, &headers, body, true)
    }
}
