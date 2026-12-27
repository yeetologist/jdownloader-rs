use super::{
    Error, Gallery, HeaderMap, HeaderValue, Method, Page, access, decode, first, header, join,
    leaf, rx, values,
};

fn og(html: &str) -> Option<&str> {
    first(
        rx!(r#"property=['"]og:title['"]\s+content=['"]([^'"]+)"#),
        html,
    )
    .or_else(|| {
        first(
            rx!(r#"content=['"]([^'"]+)['"]\s+property=['"]og:title"#),
            html,
        )
    })
}

impl Gallery<'_> {
    pub(super) fn single(&mut self, p: &Page) -> Result<(), Error> {
        let html = &p.body;
        let slug = leaf(&self.root).to_owned();
        match self.host {
            "abload.de" => self.abload(p),
            "ah-me.com" => return self.ah_me(p),
            "ffetish.photos" | "ffetish.video" => return self.ffetish(p),
            "hotpic.cc" => {
                let title = og(html)
                    .or_else(|| first(rx!(r"<title>([^<]+)"), html))
                    .map_or(slug.as_str(), |v| v);
                self.title(&rx!(r"\s*[-|]\s*HotPic\.[a-z]+\s*$").replace_all(title, ""));
                self.title(&slug);
                for c in rx!(
                    r#"<a[^>]*href=['"](https?://[^'"]+/i/[a-z0-9]+)['"][^>]*title=['"]([^'"]*)"#
                )
                .captures_iter(html)
                {
                    self.add(p, &c[1], Some(decode(&c[2]).replace('-', " ")), None, false);
                }
            }
            "postimages.org" => {
                self.title(&slug);
                for block in values(
                    rx!(
                        r#"(<div class=['"]col-sm-3 col-md-2 thumb-container['"].*?)class=['"]image-controls"#
                    ),
                    html,
                ) {
                    let Some(id) = first(rx!(r#"data-image=['"]([a-z0-9]+)['"]"#), block) else {
                        continue;
                    };
                    let name = first(rx!(r#"data-name=['"]([^'"]+)"#), block)
                        .zip(first(rx!(r#"data-ext=['"]([a-z]+)"#), block))
                        .map(|(v, e)| format!("{}.{e}", decode(v.trim())));
                    self.add(p, &format!("/{id}"), name, None, false);
                }
            }
            "pornpics.com" => {
                let fallback = slug
                    .rsplit_once('-')
                    .map_or(slug.as_str(), |(s, _)| s)
                    .replace('-', " ");
                self.title(first(rx!(r"<h1>\s*([^<]+)"), html).map_or(fallback.as_str(), |v| v));
                for u in values(
                    rx!(
                        r#"class=['"][^'"]*thumbwook[^'"]*['"][^>]*>\s*<a class=['"]rel-link['"] href=['"](https?://[^'"]+)"#
                    ),
                    html,
                ) {
                    self.add(p, u, None, None, false);
                }
            }
            "sexhd.pics" => {
                let fallback = slug.replace('-', " ");
                self.title(
                    first(rx!(r"<h4>Gallery\s*:([^<]+)"), html).map_or(fallback.as_str(), |v| v),
                );
                for u in values(
                    rx!(r#"class=['"]?relativetop*['"]?>\s*<a href=['"]([^'"]+)"#),
                    html,
                ) {
                    self.add(p, u, None, None, false);
                }
                if self.items.is_empty() && rx!(r"Gallery\s*: ! !\s*</h4>").is_match(html) {
                    return Err(Error::NotFound);
                }
            }
            "ashemaletube.com" => {
                self.title(&slug.replace('-', " "));
                for u in values(
                    rx!(r#"(https?://[^/'"<>]+/images/[^<>"']+-320-\d+\.jpg)"#),
                    html,
                ) {
                    self.add(p, &u.replacen("-320-", "-full-", 1), None, None, false);
                }
            }
            "spanking.photos" => {
                if rx!(r#"(?:(?:id|name)=['"]getlink|dle_skin\s*=)"#).is_match(html) {
                    return Err(Error::CaptchaRequired);
                }
                for u in values(
                    rx!(
                        r#"href=['"](https?://[^'"]+)['"][^<>]*target=['"]_blank['"] rel=['"]external noopener"#
                    ),
                    html,
                ) {
                    self.add(p, u, None, None, false);
                }
            }
            _ => return Err(Error::Unsupported),
        }
        Ok(())
    }

    fn ah_me(&mut self, p: &Page) -> Result<(), Error> {
        let html = &p.body;
        let id = first(rx!(r"/gallery/(\d+)"), self.root.path()).ok_or(Error::InvalidUrl)?;
        if !p.url.as_str().contains(id)
            || rx!(r#"gal_thumbs spec_right['"]>\s*</div>"#).is_match(html)
        {
            return Err(Error::NotFound);
        }
        let fallback = format!("ah-me.com gallery {id}");
        self.title(first(rx!(r"<h2>([^<]+)</h2>"), html).map_or(fallback.as_str(), |v| v));
        for raw in values(
            rx!(
                r#"class=['"]thumb['"][^>]*src=['"](https?://[^/'"]+/work/[^/'"]+/[^'"]+\.jpg)['"]"#
            ),
            html,
        ) {
            let full = rx!(r"/work/[^/]+/").replace_all(raw, "/work/orig/");
            self.add(p, &full, None, None, false);
        }
        Ok(())
    }
    fn abload(&mut self, p: &Page) {
        let html = &p.body;
        if !self.root.path().eq_ignore_ascii_case("/gallery.php") {
            if let Some(u) = first(
                rx!(r#"um die Originalgröße anzuzeigen\.</div><img src=['"](/img/[^'"]+)"#),
                html,
            )
            .or_else(|| first(rx!(r#"(/img/[^'"]+)['"]"#), html))
            {
                self.add(p, u, None, None, false);
            }
            return;
        }
        let title = first(
            rx!(r"<title>\s*Galerie\s*:([^<>]*?)- abload\.de\s*</title>"),
            html,
        )
        .or_else(|| {
            self.root
                .query()
                .and_then(|q| q.split_once('=').map(|(_, v)| v))
        })
        .map(str::to_owned);
        if let Some(t) = title {
            self.title(&t);
        }
        let json = rx!(r#""filename"\s*:\s*"([^<>"/]+)""#);
        let re = if json.is_match(html) {
            json
        } else {
            rx!(r#"/browseGallery\.php\?gal=[a-z0-9]+&(?:amp;)?img=([^<>"'/]+)"#)
        };
        for f in values(re, html) {
            self.add(
                p,
                &format!("https://abload.de/img/{f}"),
                Some(decode(f)),
                None,
                false,
            );
        }
    }

    fn ffetish(&mut self, p: &Page) -> Result<(), Error> {
        if let Some(title) = og(&p.body) {
            self.title(title);
        }
        let body = first(rx!(r#"class=['"]lazy['"](.*?)class=['"]ui-form"#), &p.body)
            .map_or(p.body.as_str(), |v| v);
        for u in values(rx!(r#"data-src=['"](/uploads/posts/[^'"]+)"#), body) {
            self.add(p, u, None, None, false);
        }
        if self.full() {
            return Ok(());
        }
        if rx!(r"engine/modules/antibot/antibot\.php|g-recaptcha|data-sitekey").is_match(&p.body) {
            return Err(Error::CaptchaRequired);
        }
        if let Some(raw) = first(
            rx!(r#"(https?://(?:[a-z0-9-]+\.)?ffetish\.(?:photos|video)/video/[^"']+)"#),
            &p.body,
        ) {
            let mut u = join(&p.url, raw)?;
            u.set_scheme("https").map_err(|()| Error::Protocol)?;
            self.redirect_link(&u)?;
        }
        Ok(())
    }

    pub(super) fn sxy(&mut self, p: &Page) -> Result<(), Error> {
        let hash = leaf(&self.root).to_owned();
        let title = first(
            rx!(r"<title>\s*([^<]+)\s*-\s*(?:PICS\.VC|SxyPix\.com)\s*</title>"),
            &p.body,
        )
        .and_then(|v| v.lines().next());
        self.title(title.map_or(hash.as_str(), |s| s));
        let mut data = url::form_urlencoded::Serializer::new(String::new());
        data.append_pair(
            "x",
            first(rx!(r#"data-x\s*=\s*['"]([^'"]*)"#), &p.body).ok_or(Error::Protocol)?,
        );
        if let Some(aid) = first(rx!(r#"data-aid\s*=\s*['"]([^'"]*)"#), &p.body) {
            data.append_pair("aid", aid);
        }
        let pid = first(rx!(r#"data-photoid\s*=\s*['"]([a-f0-9]{32})['"]"#), &p.body)
            .ok_or(Error::Protocol)?;
        data.append_pair("pid", pid)
            .append_pair("ghash", &hash)
            .append_pair("width", "1720");
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_str(&p.url.origin().ascii_serialization())
                .map_err(|_| Error::Protocol)?,
        );
        headers.insert(header::ACCEPT, HeaderValue::from_static("*/*"));
        let response = self.web.page_with_headers(
            Method::Post(data.finish()),
            &join(&p.url, "/php/gall.php")?,
            &headers,
        )?;
        access::status(response.status, self.host)?;
        let json: serde_json::Value =
            serde_json::from_str(&response.body).map_err(|_| Error::Protocol)?;
        for entry in json["r"].as_array().ok_or(Error::Protocol)? {
            if self.full() {
                break;
            }
            if let Some(raw) = entry
                .as_str()
                .and_then(|s| first(rx!(r#"data-src=['"]([^'"]+)"#), s))
            {
                let u = join(&response.url, raw)?;
                let name = format!("{:03}_{}", self.items.len() + 1, leaf(&u));
                self.add(&response, raw, Some(name), None, false);
            }
        }
        Ok(())
    }
}
