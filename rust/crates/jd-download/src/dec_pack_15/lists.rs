use super::{
    Crawler, Entry, Error, HashSet, HeaderValue, Result, Url, Value, decode, extract_href_urls,
    extract_plaintext_urls, field, first, header, join, json, leaf, links, referer_headers,
    required, rx, url, values,
};

impl Crawler<'_> {
    pub(super) fn thing(&mut self, u: &Url) -> Result<()> {
        let Some((kind, id)) = u
            .path()
            .trim_start_matches('/')
            .split_once(':')
            .filter(|(_, s)| !s.contains('/'))
        else {
            return self.cards(u);
        };
        let token = self.thing_token()?;
        let copies = kind.eq_ignore_ascii_case("make");
        let resource = if copies { "copies" } else { "things" };
        let mut headers = referer_headers(u);
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.thingiverse.com/"),
        );
        let mut bearer =
            HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Error::Protocol)?;
        bearer.set_sensitive(true);
        headers.insert(header::AUTHORIZATION, bearer);
        let api = url(&format!("https://www.thingiverse.com/api/{resource}/{id}"))?;
        let data = json(&self.request(&api, &headers, None, false)?.body)?;
        if copies {
            return self.add(field(&data["thing"]["public_url"])?);
        }
        self.title = Some(decode(field(&data["name"])?.trim()));
        for key in ["files", "images"] {
            for item in data["zip_data"][key].as_array().into_iter().flatten() {
                self.push(
                    Entry::new(url(field(&item["url"])?)?)
                        .with_name(item["name"].as_str().map(str::to_owned)),
                );
            }
        }
        Ok(())
    }

    fn cards(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let raw = required(rx!(r#""data"\s*:\s*\[?\s*(\{[^}]+\})"#), &p.body)?;
        let data = json(raw)?;
        let endpoint = join(&p.url, field(&data["source"])?)?;
        if endpoint.origin() != p.url.origin() {
            return Err(Error::Unsupported);
        }
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in data.as_object().ok_or(Error::Protocol)? {
            if !matches!(k.as_str(), "page" | "per_page") {
                query.append_pair(k, &v.as_str().map_or_else(|| v.to_string(), str::to_owned));
            }
        }
        let body = query
            .append_pair("page", "1")
            .append_pair("per_page", "999999999")
            .finish();
        let mut headers = links::form(&p.url);
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.thingiverse.com"),
        );
        let result = self.request(&endpoint, &headers, Some(body), false)?;
        for raw in values(
            rx!(r#"a href="([^"]+)" class="card-img-holder"#),
            &result.body,
        ) {
            self.push(Entry::new(join(&p.url, raw)?));
        }
        Ok(())
    }

    fn thing_token(&mut self) -> Result<String> {
        let root = url("https://www.thingiverse.com/")?;
        let base = join(&root, "/_next/static/chunks/")?;
        let mut chunks = Vec::new();
        if let Some(home) = self.optional_page(&root)? {
            chunks.extend(
                values(rx!(r#"(/_next/static/chunks/[^"'\\]+?\.js)"#), &home)
                    .filter(|s| !s.contains("/webpack-"))
                    .map(str::to_owned),
            );
            if let Some(path) = first(rx!(r"(/_next/static/chunks/webpack-[a-f0-9]+\.js)"), &home)
                && let Some(map) = self.optional_page(&join(&root, path)?)?
            {
                for cap in rx!(r#"(\d{1,5}):"([a-f0-9]{16})""#).captures_iter(&map) {
                    let (_, [id, hash]) = cap.extract();
                    let name = format!("{id}.{hash}.js");
                    if matches!(id, "4024" | "6331") {
                        chunks.insert(0, name);
                    } else {
                        chunks.push(name);
                    }
                }
            }
        }
        chunks.truncate(self.options.max_pages);
        chunks.push("4024.5c01d92b9d3589f3.js".to_owned());
        let mut seen = HashSet::new();
        for path in chunks {
            let chunk = join(&base, &path)?;
            if seen.insert(chunk.clone())
                && let Some(js) = self.optional_page(&chunk)?
                && let Some(token) = first(rx!(r#"""\.concat\("([a-f0-9]{32})"\)"#), &js)
            {
                return Ok(token.to_owned());
            }
        }
        Err(Error::AccountRequired)
    }

    fn optional_page(&mut self, u: &Url) -> Result<Option<String>> {
        match self.get(u) {
            Ok(p) => Ok(Some(p.body)),
            Err(Error::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub(super) fn tumblr(&mut self, u: &Url) -> Result<()> {
        let user = leaf(u);
        self.title = Some(user.to_owned());
        for page in 0..self.options.max_pages {
            let offset = page.saturating_mul(50);
            let api = url(&format!(
                "https://{user}.tumblr.com/api/read/json?callback=Request.JSONP.request_map.request_{page}&type=audio&start={offset}&num=50&cache_bust={:04}",
                page % 1000
            ))?;
            let p = self.get(&api)?;
            let data = json(required(rx!(r"(\{.+\})\);\s*$"), &p.body)?)?;
            let posts = data["posts"].as_array().ok_or(Error::Protocol)?;
            for post in posts {
                self.post_audio(post, &api)?;
                if self.full() {
                    return Ok(());
                }
            }
            if posts.len() < 50 {
                break;
            }
        }
        Ok(())
    }
    fn post_audio(&mut self, post: &Value, api: &Url) -> Result<()> {
        let player = post["audio-player"]
            .as_str()
            .or_else(|| post["regular-body"].as_str())
            .unwrap_or_default();
        if let Some(raw) = first(rx!(r#"\?audio_file=(http[^<>"]+)""#), player) {
            let artist = post["id3-artist"].as_str();
            let title = post["id3-title"]
                .as_str()
                .or_else(|| post["slug"].as_str())
                .or_else(|| first(rx!(r"audio_file/[\w-]+/(\d+)/"), raw))
                .unwrap_or("audio");
            let name = match (artist, post["id3-album"].as_str()) {
                (Some(a), Some(b)) => format!("{a} - {b} - {title}"),
                (Some(a), None) => format!("{a} - {title} - "),
                _ => title.to_owned(),
            };
            self.push(Entry::new(url(raw)?).with_name(Some(format!("{}.mp3", decode(&name)))));
        } else if let Some(link) = first(
            rx!(r#"(?:<iframe|class="spotify_audio_player") src="(http[^"]+)""#),
            player,
        )
        .or_else(|| first(rx!(r#""(http[^"]+bandcamp\.com/track/[^"]+)"#), player))
        {
            self.add(link)?;
        } else {
            for link in extract_href_urls(player, api)
                .into_iter()
                .chain(extract_plaintext_urls(player, None))
            {
                self.push(Entry::new(link));
            }
        }
        Ok(())
    }
}
