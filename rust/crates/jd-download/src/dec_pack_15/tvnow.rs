use super::{
    Crawler, Entry, Error, Result, Url, Value, field, first, json, number, required, rx, url,
};

impl Crawler<'_> {
    pub(super) fn tvnow(&mut self, u: &Url) -> Result<()> {
        if u.host_str() == Some("link.tvnow.de") {
            return Err(Error::Unsupported);
        }
        let redirected;
        let input = if u.path().starts_with("/rtlplus/") {
            redirected = self.get(u)?.url;
            &redirected
        } else {
            u
        };
        let mut parts = input.path().trim_matches('/').split('/');
        let station = parts.next().ok_or(Error::InvalidUrl)?;
        let premium = first(
            rx!(r"formatname=([^&/]+)"),
            input.query().unwrap_or_default(),
        );
        let slug = premium.or_else(|| parts.next()).ok_or(Error::Unsupported)?;
        let modern =
            matches!(station, "serien" | "shows" | "specials" | "filme") || premium.is_some();
        let last = parts.next_back();
        if last.is_some_and(|s| !rx!(r"^(?:staffel-\d+|\d{4}-\d{2})$").is_match(s)) {
            return Err(Error::Unsupported);
        }
        let movie = station == "filme" || (!modern && last.is_none());
        let show = rx!(r"-\d+$").replace_all(slug, "");
        let format = if let Some(id) = first(rx!(r"-(\d+)$"), slug) {
            id.parse().map_err(|_| Error::Protocol)?
        } else if modern {
            return Err(Error::Unsupported);
        } else {
            let mut api = url(
                "https://api.tvnow.de/v3/formats/seo?fields=id,title,hasFreeEpisodes,isGeoblocked",
            )?;
            api.query_pairs_mut()
                .append_pair("name", &format!("{show}.php"))
                .append_pair("station", station);
            let data = json(&self.get(&api)?.body)?;
            self.title = data["title"].as_str().map(str::to_owned);
            number(&data["id"])
                .filter(|n| *n > 0)
                .ok_or(Error::NotFound)?
        };
        self.title.get_or_insert_with(|| show.to_string());
        let mut seen = 0;
        for page in 1..=self.options.max_pages {
            let api = url(&format!(
                "https://api.tvnow.de/v3/movies?fields=*&filter=%7B%22FormatId%22:{format}%7D&maxPerPage=100&order=BroadcastStartDate+desc&page={page}"
            ))?;
            let data = json(&self.get(&api)?.body)?;
            let items = data["items"].as_array().ok_or(Error::Protocol)?;
            for item in items {
                let link = episode(item, &show, format, movie)?;
                if &link == u {
                    return Err(Error::Unsupported);
                }
                self.push(Entry::new(link));
                if self.full() {
                    return Ok(());
                }
            }
            seen += items.len() as u64;
            if items.len() < 100 || seen >= number(&data["total"]).unwrap_or_default() {
                break;
            }
        }
        Ok(())
    }
}

fn episode(item: &Value, show: &str, format: u64, movie: bool) -> Result<Url> {
    let id = number(&item["id"]).ok_or(Error::Protocol)?;
    let seo = field(&item["seoUrl"])?;
    if movie {
        return url(&format!("https://www.tvnow.de/filme/{seo}-{id}"));
    }
    let season = number(&item["season"]).ok_or(Error::Unsupported)?;
    let ep = number(&item["episode"]).ok_or(Error::Unsupported)?;
    let group = if (1000..=9999).contains(&season) {
        required(rx!(r"^(\d{4}-\d{2})"), field(&item["broadcastStartDate"])?)?.to_owned()
    } else {
        format!("staffel-{season}")
    };
    url(&format!(
        "https://www.tvnow.de/serien/{show}-{format}/{group}/episode-{ep}-{seo}-{id}"
    ))
}
