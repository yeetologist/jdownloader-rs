use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, Page, Result, Url, array, decode,
    extract_href_urls, extract_plaintext_urls, field, first, header, join, json, leaf, number,
    referer_headers, required, rx, url, values,
};

impl Crawler<'_> {
    pub(super) fn wiki(&mut self, u: &Url, s: &str) -> Result<()> {
        let data = json(first(rx!(r"tdata\s*=\s*(\{.*?\})\s*;"), s).ok_or(Error::NotFound)?)?;
        let model = decode(
            data["cname"]
                .as_str()
                .or_else(|| first(rx!(r"messanger\.cfname = '([^']+)'"), s))
                .ok_or(Error::NotFound)?,
        );
        self.title = Some(model.clone());
        let images = array(&data["gallery"])?;
        if images.is_empty() {
            return Err(Error::NotFound);
        }
        let target = first(rx!(r"pid=(\d+)"), u.as_str()).and_then(|id| id.parse().ok());
        let selected = target.filter(|id| images.iter().any(|x| number(&x["pid"]) == Some(*id)));
        for image in images {
            let id = number(&image["pid"]).ok_or(Error::Protocol)?;
            if selected.is_some_and(|x| x != id) {
                continue;
            }
            self.push(
                Entry::new(url(&format!("https://pics.wikifeet.com/{id}.jpg"))?)
                    .with_name(Some(format!("{model}_{id}.jpg"))),
            );
            if self.full() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn tags(&mut self, u: &Url) -> Result<()> {
        let query = u.query().ok_or(Error::InvalidUrl)?;
        self.title = query.strip_prefix("tags=").map(decode);
        let mut next = u.clone();
        for page in 1..=self.options.max_pages {
            let p = self.get(&next)?;
            let before = self.items.len();
            let mut count = 0;
            for id in values(rx!(r#"id=["']p(\d+)["']"#), &p.body) {
                self.push(
                    Entry::new(url(&format!("https://yande.re/post/show/{id}"))?)
                        .with_name(Some(format!("{id}.jpg"))),
                );
                count += 1;
                if self.full() {
                    return Ok(());
                }
            }
            if count < 14 || before == self.items.len() {
                break;
            }
            next = url(&format!("https://yande.re/post?{query}&page={}", page + 1))?;
        }
        Ok(())
    }
    pub(super) fn album(&mut self, u: &Url) -> Result<()> {
        let mut p = self.get(u)?;
        let max = first(
            rx!(r#"imgpagebar["'][^>]*>\s*<h2>\s*1\s*/\s*(\d+)"#),
            &p.body,
        )
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            values(rx!(r"page-(\d+)\.html"), &p.body)
                .filter_map(|s| s.parse::<usize>().ok())
                .max()
        })
        .unwrap_or(1);
        self.title = first(rx!(r"<center>\s*<span[^>]*>([^<]+)</span>"), &p.body)
            .map(decode)
            .or_else(|| {
                first(rx!(r"/content/.+/([\w-]+)/.+/index\.html"), u.path())
                    .map(|s| s.replace('_', " "))
            });
        for page in 1..=max.min(self.options.max_pages) {
            if page > 1 {
                p = self.get(&join(&p.url, &format!("page-{page}.html"))?)?;
            }
            let before = self.items.len();
            for link in links(&p) {
                if rx!(
                    r"^https?://(?:\w+\.)?zzup\.com/viewimage/[^/]+/[^/]+/[^/]+/[a-z0-9-]+\.html$"
                )
                .is_match(link.as_str())
                {
                    let name = format!("{}.jpg", leaf(&link).trim_end_matches(".html"));
                    self.push(Entry::new(link).with_name(Some(name)));
                    if self.full() {
                        return Ok(());
                    }
                }
            }
            if before == self.items.len() {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn comic(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if u.path().matches('/').count() == 3 {
            let s = p
                .body
                .replace("\\u002F", "/")
                .replace("\\u002f", "/")
                .replace("\\/", "/")
                .replace("\\\"", "\"");
            self.title = first(rx!(r"<title>([^<]+)"), &s)
                .map(|x| decode(x).trim_end_matches(" • Zero Scans").to_owned());
            let list = json(required(rx!(r#"good_quality"?\s*:\s*(\[[^\]]+\])"#), &s)?)?;
            let images = array(&list)?;
            let width = images.len().to_string().len();
            for (i, v) in images.iter().enumerate() {
                let link = join(&join(&p.url, "/storage/")?, field(v)?)?;
                let name = format!("{:0width$}_{}", i + 1, leaf(&link));
                self.push(Entry::new(link).with_name(Some(name)));
                if self.full() {
                    break;
                }
            }
            return Ok(());
        }
        let id = required(rx!(r#"\bid"?\s*:\s*(\d+)"#), &p.body)?;
        let mut next = join(
            &p.url,
            &format!("/swordflake/comic/{id}/chapters?sort=desc&page=1"),
        )?;
        for _ in 0..self.options.max_pages {
            let v = json(&self.get(&next)?.body)?;
            let before = self.items.len();
            for chapter in array(&v["data"]["data"])? {
                let chapter = number(&chapter["id"]).ok_or(Error::Protocol)?;
                self.add(&format!("https://zscans.com{}/{chapter}", u.path()))?;
                if self.full() {
                    return Ok(());
                }
            }
            let Ok(raw) = field(&v["data"]["next_page_url"]) else {
                break;
            };
            if before == self.items.len() {
                break;
            }
            next = join(&next, raw)?;
        }
        Ok(())
    }
    pub(super) fn channel(&mut self, u: &Url) -> Result<()> {
        if u.path().matches('/').count() == 2 {
            return self.add(u.as_str());
        }
        self.get(u)?;
        let user = leaf(u);
        self.title = Some(user.into());
        let info = url(&format!(
            "https://api.younow.com/php/api/broadcast/info/user={user}/curId=0"
        ))?;
        let id = number(&json(&self.get(&info)?.body)?["userId"]).ok_or(Error::NotFound)?;
        let mut created = 0;
        let mut headers = referer_headers(&url(&format!("https://www.younow.com/{user}/channel"))?);
        headers.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        for _ in 0..self.options.max_pages {
            let page = url(&format!(
                "https://cdn.younow.com/php/api/moment/profile/channelId={id}/createdBefore={created}/records=20"
            ))?;
            let v = json(&self.request(&page, &headers, None, true)?.body)?;
            let before = created;
            let Some(items) = v["items"].as_array() else {
                break;
            };
            for item in items {
                if !item["type"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("collection"))
                {
                    continue;
                }
                let bid = number(&item["broadcastId"]).unwrap_or_default();
                created = number(&item["created"]).unwrap_or_default();
                let dest = url(&format!("https://www.younow.com/{user}/{bid}"))?;
                if bid == 0 || created == 0 || self.seen.contains(&dest) {
                    return Ok(());
                }
                let suffix = if let Ok(title) = field(&item["broadcastTitle"]) {
                    format!("_{title}")
                } else {
                    let date = i64::try_from(created)
                        .ok()
                        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
                        .ok_or(Error::Protocol)?;
                    format!(" - {}", date.format("%B %d, %Y"))
                };
                self.push(Entry::new(dest).with_name(Some(format!("{user}_{bid}{suffix}.mp4"))));
                if self.full() {
                    return Ok(());
                }
            }
            if created == before || v["hasMore"] == false {
                break;
            }
        }
        Ok(())
    }
    pub(super) fn voucher(&mut self, u: &Url) -> Result<()> {
        let token = leaf(u);
        let v = json(
            &self
                .get(&join(u, &format!("/api/v2/redeem/link/{token}"))?)?
                .body,
        )?;
        if !v["errors"].is_null() {
            return Err(Error::NotFound);
        }
        let shop = &v["shopId"];
        let shop = shop
            .as_str()
            .map_or_else(|| shop.to_string(), str::to_owned);
        self.title = Some(format!(
            "{shop}_{}_{token}",
            number(&v["valueInCent"]).ok_or(Error::Protocol)?
        ));
        let mut codes = array(&v["merchantCodes"])?;
        let opened;
        if codes.is_empty() {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            let payload = serde_json::json!({"redeemLinkToken":token});
            opened = json(
                &self
                    .request(
                        &join(u, "/api/v2/redeem/merchantcode")?,
                        &headers,
                        Some(payload.to_string()),
                        false,
                    )?
                    .body,
            )?;
            if !opened["errors"].is_null() {
                return Err(Error::NotFound);
            }
            codes = array(&opened)?;
        }
        let mut missing = false;
        for (i, code) in codes.iter().enumerate() {
            let Ok(link) = field(&code["link"]) else {
                missing = true;
                continue;
            };
            let pdf = rx!(
                r"^https?://api\.wunschgutschein\.(at|de)/v2/redeem/merchant-code/pdf/[a-f0-9]{32}/\d+$"
            );
            let name = if pdf.is_match(link) {
                let cents = number(&code["valueInCent"]).ok_or(Error::Protocol)?;
                let suffix = if codes.len() > 1 {
                    format!("_{i}")
                } else {
                    String::new()
                };
                Some(format!("{shop}_{token}{}_{cents}{suffix}.pdf", cents / 100))
            } else {
                None
            };
            self.push(Entry::new(url(link)?).with_name(name));
        }
        if missing {
            return Err(Error::Unsupported);
        }
        Ok(())
    }
}

pub(super) fn links(p: &Page) -> impl Iterator<Item = Url> {
    extract_href_urls(&p.body, &p.url)
        .into_iter()
        .chain(extract_plaintext_urls(&p.body, None))
}
