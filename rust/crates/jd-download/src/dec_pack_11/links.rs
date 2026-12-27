use super::{
    Crawler, Entry, Error, HeaderMap, Page, Result, Url, ajax, decode, extract_plaintext_urls,
    first, is_container, join, leaf, required, rx, site_host, title, unbase, url, values,
};

impl Crawler<'_> {
    pub(super) fn link(&mut self, u: &Url) -> Result<()> {
        let headers = if self.site == "parisanime.com" {
            ajax(u)
        } else {
            HeaderMap::new()
        };
        let prime = self.site.starts_with("primewire.");
        let p = self.request(u, &headers, None, !prime && self.site != "otrkeyfinder.com")?;
        if let Some(target) = p.location {
            if prime
                || (self.site == "otrkeyfinder.com"
                    && !target.host_str().is_some_and(|s| self.allowed(s)))
            {
                self.push(Entry::new(target));
                return Ok(());
            }
            return Err(Error::NotFound);
        }
        let b = p.body.as_str();
        match self.site {
            "otrkeyfinder.com" => self.add(
                first(
                    rx!(r#"id=["']mirror-link["']\s+href=["'](https?://[^"']+)"#),
                    b,
                )
                .ok_or(Error::NotFound)?,
            ),
            "parisanime.com" => {
                if b.trim().eq_ignore_ascii_case("no link found") {
                    return Err(Error::NotFound);
                }
                let target = required(rx!(r#"data-url=["']((?:https?:)?//[^"']+)"#), b)?;
                self.push(Entry::new(join(&p.url, target)?));
                Ok(())
            }
            "prnt.sc" => {
                if !is_container(&p.url) || b.contains("/img/0_173a7b_211be8ff.png") {
                    return Err(Error::NotFound);
                }
                self.add(required(
                    rx!(r#"name=["']twitter:image:src["']\s*content=["'](https?://[^"']+)"#),
                    b,
                )?)
            }
            "anonymizer.link" | "prialepaste.com" => {
                if let Some(hash) = u.fragment() {
                    let base = required(
                        rx!(r#"var url_redir\s*=\s*"(https?://[^/]+/redirect[^"]+)"#),
                        b,
                    )?;
                    let encoded: String =
                        url::form_urlencoded::byte_serialize(hash.as_bytes()).collect();
                    let next = url(&format!("{base}{encoded}"))?;
                    let redirect = self.request(&next, &HeaderMap::new(), None, false)?;
                    self.push(Entry::new(redirect.location.ok_or(Error::Protocol)?));
                } else {
                    if b.contains("Entrada no existe!") {
                        return Err(Error::NotFound);
                    }
                    let table = required(rx!(r"<table[^>]*>(.*?)</table>"), b)?;
                    for raw in values(rx!(r#"href\s*=\s*["'](https?://[^"']+)"#), table) {
                        self.add(raw)?;
                    }
                }
                Ok(())
            }
            _ => Err(Error::CaptchaRequired),
        }
    }
    pub(super) fn blog(&mut self, p: &Page) -> Result<()> {
        let b = &p.body;
        if b.contains(">403 Forbidden<") || b.contains("No htmlCode read") {
            return Err(Error::NotFound);
        }
        self.title = Some(
            first(rx!(r#"<title>(.*?) - Porn4k\.to"#), b)
                .or_else(|| first(rx!(r#"rel="bookmark" title="([^"]+)""#), b))
                .map_or_else(|| leaf(&p.url).to_owned(), decode),
        );
        let section=first(rx!(r#"<div class="entry">(.*?)(?:</article>|</div>\s*<br />)"#),b)
            .or_else(||first(rx!(r#"(?:<table class="dltable"|class='easySpoilerTitleA')(.*?)class='easySpoilerConclude'"#),b))
            .or_else(||first(rx!(r"<strong>(.*?)</a></strong></p>"),b))
            .or_else(||first(rx!(r#"class="post-title"(.*?)class="crp_related"#),b)).unwrap_or(b);
        for pattern in [
            rx!(r#"["']https?://xxx-blog\.to/download/\?(https?://[^"']+)"#),
            rx!(r#"<a href=["'](https?://[^"']+)["']\s+target=["']_blank"#),
        ] {
            for raw in values(pattern, section) {
                let link = url(raw)?;
                if !matches!(site_host(&link), Some("xxx-blog.to" | "porn4k.to")) {
                    self.push(Entry::new(link).with_password(Some("xxx-blog.dl.am".to_owned())));
                }
            }
            if !self.items.is_empty() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn porn(&mut self, u: &Url) -> Result<()> {
        if u.path().starts_with("/out/") {
            let encoded = required(rx!(r"^/out/./[^/]+/(.+)$"), u.path())?;
            let raw = percent_encoding::percent_decode_str(encoded)
                .decode_utf8()
                .map_err(|_| Error::Protocol)?;
            let text =
                unbase(&raw).or_else(|_| unbase(raw.rsplit_once('/').ok_or(Error::Protocol)?.0))?;
            for target in extract_plaintext_urls(&text, None) {
                self.push(Entry::new(target));
            }
            return Ok(());
        }
        let id = required(rx!(r"-(\d+)$"), u.path())?;
        let page = self.get(&join(u, &u.path().replace("/embed/", "/"))?)?;
        if !page.url.path().contains(id)||rx!(r#"id="error"><h2>404|No such video|<title>PORN\.COM</title>|/removed(?:_dmca|_deleted_single)?\.png"#).is_match(&page.body){return Err(Error::NotFound);}
        if page.body.contains("only available to members") {
            return Err(Error::AccountRequired);
        }
        let name = first(rx!(r#"embedURL:"[^"]+",title:"([^"]+)""#), &page.body)
            .map(decode)
            .or_else(|| title(&page.body))
            .ok_or(Error::Protocol)?;
        let name = name.trim_end_matches(" - PORN.COM");
        for c in rx!(r#"(\d+p|low|med|hq|hd)",\s*url:\s*"(https?[^"]+)""#).captures_iter(&page.body)
        {
            let q = match &c[1] {
                "low" => "240p",
                "med" => "360p",
                "hq" => "480p",
                "hd" => "720p",
                q => q,
            };
            let target = url(&c[2].replace("\\/", "/"))?;
            let ext = leaf(&target).rsplit_once('.').map_or("mp4", |(_, e)| e);
            let file = format!("{name}_{q}.{ext}");
            self.push(
                Entry::new(target)
                    .with_name(Some(file))
                    .with_referer(Some(page.url.clone())),
            );
        }
        Ok(())
    }
}
