use super::{Error, Url, Visit, first, json, number, parse_json, rx, site_host, size, string};
use scraper::{Html, Selector};

fn select(s: &str) -> Result<Selector, Error> {
    Selector::parse(s).map_err(|_| Error::Protocol)
}

fn mp4(name: &str) -> String {
    let name = name.trim();
    if rx!(r"\.mp4$").is_match(name) {
        name.to_owned()
    } else {
        format!("{name}.mp4")
    }
}

fn best_source(doc: &Html) -> Result<Option<String>, Error> {
    let selector = select("source[src]")?;
    let mut best = None;
    for node in doc.select(&selector) {
        let Some(src) = node.attr("src") else {
            continue;
        };
        if !node
            .attr("type")
            .is_some_and(|t| t.eq_ignore_ascii_case("video/mp4"))
            && !rx!(r"\.mp4(?:[?#]|$)").is_match(src)
        {
            continue;
        }
        let height = node
            .attr("sizes")
            .and_then(|s| first(rx!(r"^(\d+)"), s))
            .or_else(|| first(rx!(r"(\d+)\.mp4(?:[?#]|$)"), src))
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or_default();
        if best.is_none_or(|(n, _)| height > n) {
            best = Some((height, src));
        }
    }
    Ok(best.map(|(_, s)| s.to_owned()))
}

impl Visit<'_> {
    pub(super) fn playmate(&mut self) -> Result<Option<Url>, Error> {
        let data = self.json(
            &format!(
                "https://playmate.to/api/video-meta?filecode={}",
                self.link.fid
            ),
            None,
        )?;
        if data["success"] == false {
            return Err(Error::NotFound);
        }
        self.info.name = mp4(string(&data["title"]).unwrap_or(&self.link.fid));
        if !self.download {
            return Ok(None);
        }
        let stream = self.json(
            "https://playmate.to/api/s",
            Some(json!({"c":self.link.fid,"d":"web"})),
        )?;
        string(&stream["sx"])?;
        Err(Error::Unsupported)
    }

    pub(super) fn html(&mut self) -> Result<Option<Url>, Error> {
        let site = self.link.site;
        let mut url = self.link.url.clone();
        if matches!(site, "hypnotube.com" | "shesfreaky.com") && url.path().starts_with("/embed/") {
            url.set_path(&format!("/video/-{}.html", self.link.fid));
        }
        let (mut page, mut text) = self.page(url)?;
        if page.path().contains("/age-gate") {
            return Err(Error::Restricted);
        }
        if site == "desihoes.com" && page.path().starts_with("/embed/") {
            let real = first(rx!(r#"https?://[^/"'\s]+/video/[0-9]+/[a-z0-9-]+"#), &text)
                .ok_or(Error::NotFound)?;
            (page, text) = self.page(Url::parse(real).map_err(|_| Error::InvalidUrl)?)?;
        }
        if site == "icerbox.biz" && !page.as_str().contains(&self.link.fid) {
            return Err(Error::NotFound);
        }
        if rx!(r"LINK NO LONGER AVAILABLE|רוב הסיכויים שנמחק|קובץ זה נמחק|הקובץ אינו קיים|This page could not be found|selected is not currently available|video creator deactivating the video|/deleted-scenes/")
.is_match(&text){
return Err(Error::NotFound);
}
        if matches!(site, "pxp.news" | "desihoes.com" | "porndoe.com")
            && site_host(page.as_str()) != Some(site)
        {
            return Err(Error::NotFound);
        }
        match site {
            "icerbox.biz" | "megaload.org" => self.account_page(&text),
            "brighteon.com" => self.brighteon(&text),
            "porndoe.com" => self.porndoe(&page, &text),
            _ => self.video(&page, &text),
        }
    }

    fn account_page(&mut self, text: &str) -> Result<Option<Url>, Error> {
        let (name, bytes) = if self.link.site == "icerbox.biz" {
            (
                first(rx!(r"הורדת קובץ\s*\[([^\]]+)\]"), text)
                    .or_else(|| first(rx!(r#"שם הקובץ:\s*</b>\s*<span title="([^"]+)""#), text)),
                first(rx!(r"גודל הקובץ:\s*</b>\s*<span[^>]*>([^<]+)"), text),
            )
        } else {
            (
                first(
                    rx!(r#"class\s*=\s*["']file-details["'][^>]*>\s*(?:<h[^>]*>)?\s*([^<]+)"#),
                    text,
                ),
                first(
                    rx!(r#"class\s*=\s*["']download-meta["'][^>]*>\s*(?:<h[^>]*>)?\s*([^<]+)"#),
                    text,
                ),
            )
        };
        if self.link.site == "megaload.org" && name.is_none() && bytes.is_none() {
            return Err(Error::Protocol);
        }
        if let Some(name) = name {
            name.clone_into(&mut self.info.name);
        }
        self.info.size = bytes.and_then(|s| size(s, Some(true)));
        self.blocked(Error::AccountRequired)
    }

    fn brighteon(&mut self, text: &str) -> Result<Option<Url>, Error> {
        let raw = first(
            rx!(r#"<script[^>]*id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#),
            text,
        )
        .ok_or(Error::Protocol)?;
        let root = parse_json(raw)?;
        let props = &root["props"]["pageProps"];
        let v = &props["video"];
        let date =
            first(rx!(r"(\d{4}-\d\d-\d\d)"), string(&v["createdAt"])?).ok_or(Error::Protocol)?;
        self.info.name = format!(
            "{date}_{}_{}.mp4",
            string(&props["channel"]["shortUrl"])?,
            string(&v["name"])?
        );
        if v["fullVideoIsForSale"] == true {
            return self.blocked(Error::AccountRequired);
        }
        let sources = v["source"].as_array().ok_or(Error::Protocol)?;
        if let Some(src) = sources
            .iter()
            .filter(|s| s["type"] == "video/mp4")
            .max_by_key(|s| number(&s["height"]))
        {
            return self.target(string(&src["src"])?);
        }
        self.blocked(Error::Unsupported)
    }

    fn porndoe(&mut self, page: &Url, text: &str) -> Result<Option<Url>, Error> {
        let title = first(rx!(r"<h1[^>]*>\s*([^<]+)"), text)
            .or_else(|| first(rx!(r"/(?:watch|video)/(.+)"), page.path()))
            .ok_or(Error::Protocol)?;
        self.info.name = mp4(title);
        let Some(id) = first(rx!(r#"["']id["']\s*:\s*["']?([0-9]+)"#), text) else {
            return self.blocked(Error::Protocol);
        };
        let api = page
            .join(&format!("/service/index?device=desktop&page=video&id={id}"))
            .map_err(|_| Error::Protocol)?;
        let data = self.json(api.as_str(), None)?;
        let sources = &data["payload"]["player"]["sources"];
        let best = sources["mp4"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["link"].as_str().is_some_and(|s| s.contains(".mp4")))
            .max_by_key(|v| number(&v["height"]));
        if let Some(v) = best {
            return self.target(string(&v["link"])?);
        }
        self.blocked(if sources["hls"].is_null() && sources["dash"].is_null() {
            Error::Protocol
        } else {
            Error::Unsupported
        })
    }

    fn video(&mut self, page: &Url, text: &str) -> Result<Option<Url>, Error> {
        let doc = Html::parse_document(text);
        let name = match self.link.site {
            "desihoes.com" => page
                .path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .map(|s| s.replace('-', " ")),
            "pxp.news" => doc
                .select(&select(".player_details h1")?)
                .next()
                .map(|n| n.text().collect()),
            _ => doc
                .select(&select("meta[property='og:title'],meta[name='og:title']")?)
                .next()
                .and_then(|n| n.attr("content"))
                .map(str::to_owned)
                .or_else(|| {
                    first(rx!(r"/video/([a-z0-9-]+)-[0-9]+\.html"), page.path())
                        .map(|s| s.replace('-', " "))
                }),
        };
        self.info.name = mp4(name.as_deref().unwrap_or(&self.link.fid));
        if rx!(r"This is a private video|You must be friends with").is_match(text) {
            return self.blocked(Error::AccountRequired);
        }
        if let Some(src) = best_source(&doc)? {
            return self.target(&src);
        }
        if self.link.site == "desihoes.com"
            && let Some(src) = first(rx!(r#"["'](https?://[^"']+\.mp4)["']"#), text)
        {
            return self.target(src);
        }
        self.blocked(if rx!(r"\.m3u8|\.mpd|vid_files").is_match(text) {
            Error::Unsupported
        } else {
            Error::Protocol
        })
    }
}
