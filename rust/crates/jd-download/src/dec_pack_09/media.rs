use super::{
    Crawler, Entry, Error, HashSet, Page, Pattern, Result, Url, Value, decode, field, first, join,
    json, leaf, number, required, rows, rx, size, title, url, values,
};

impl Crawler<'_> {
    pub(super) fn mass(&mut self, p: &Page) -> Result<()> {
        let s = &p.body;
        self.title = Some(
            first(rx!(r#"href="/mag-cover\.php[^"]*">([^<]+)"#), s)
                .map_or_else(|| leaf(self.source).to_owned(), decode),
        );
        if self.source.path().starts_with("/live/") {
            return self.add(required(
                rx!(r#""(https?://dl\.massengeschmack\.tv/live/[^"]*adaptive\.m3u8)""#),
                s,
            )?);
        }
        for a in values(rx!(r#"(<a\b[^>]*href="[^"]*/dl/.*?</a>)"#), s) {
            let raw = required(rx!(r#"href="([^"]+)"#), a)?;
            let target = join(&p.url, raw)?;
            if self.allowed(&target) {
                let bytes = first(rx!(r"\(([\d,.]+ [MG]iB)\)"), a).and_then(|x| size(x, None));
                self.push(Entry::new(target).with_size(bytes));
            }
        }
        if !self.items.is_empty() {
            return Ok(());
        }
        let media = first(rx!(r"MEDIA\s*=\s*(\[.*?\])"), s)
            .map(json)
            .transpose()?
            .unwrap_or_default();
        let raw = first(rx!(r#"type="application/x-mpegurl" src="([^"]+)"#), s)
            .or_else(|| {
                [".webm", ".mp4"].into_iter().find_map(|ext| {
                    rows(&media)
                        .filter_map(|v| v["src"].as_str())
                        .find(|x| x.contains(ext))
                })
            })
            .or_else(|| first(rx!(r#"type="video/(?:webm|mp4)" src="([^"]+)"#), s))
            .ok_or(Error::AccountRequired)?;
        self.push(Entry::new(join(&p.url, raw)?));
        Ok(())
    }

    pub(super) fn mik(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        if p.url.path() == "/search.php"
            || p.body.contains("class=\"error\"")
            || p.body.contains("Artistilla ei valitettavasti")
        {
            return Err(Error::NotFound);
        }
        if u.query().is_none() {
            return self.song(leaf(u));
        }
        self.title = first(
            rx!(r#"<meta name="(?:og:)?title" content="([^"]+)"#),
            &p.body,
        )
        .map(decode)
        .or_else(|| title(&p.body));
        let re = [
            rx!(r#"id="sharelinks_(\d+)"#),
            rx!(r#"name="song_id" value="(\d+)"#),
            rx!(r#"id="player-(\d+)"#),
            rx!(r"/music/play\.php\?id=(\d+)"),
            rx!(r"displaySomething\('sharelinks_(\d+)"),
        ]
        .into_iter()
        .find(|r| r.is_match(&p.body))
        .ok_or(Error::Protocol)?;
        let mut seen = HashSet::new();
        for id in values(re, &p.body)
            .filter(|id| seen.insert(*id))
            .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            self.song(id)?;
        }
        Ok(())
    }
    fn song(&mut self, id: &str) -> Result<()> {
        let p = self.get(&url(&format!(
            "https://www.mikseri.net/player/songlist.php?newsession=1&type=1&parameter={id}"
        ))?)?;
        let s = &p.body;
        if s.contains("No music to play!") {
            return Err(Error::NotFound);
        }
        let target = join(&p.url, required(rx!(r"<SongUrl>([^<]+)"), s)?)?;
        let name = first(rx!(r"<SongName><!\[CDATA\[(.*?)\]\]>"), s)
            .zip(first(rx!(r"<SongId>([^<]+)"), s))
            .map(|(n, i)| format!("{i}.{n}.mp3"));
        let n = |re: &Pattern| first(re, s)?.parse::<u64>().ok();
        let bytes = n(rx!(r"<Minutes>(\d+)")).and_then(|m| {
            m.checked_mul(60)?
                .checked_add(n(rx!(r"<Seconds>(\d+)"))?)?
                .checked_mul(n(rx!(r"<BitRate>(\d+)"))?)?
                .checked_mul(128)
        });
        self.push(Entry::new(target).with_name(name).with_size(bytes));
        Ok(())
    }
    pub(super) fn mixlr(&mut self, p: &Page) -> Result<()> {
        self.title = title(&p.body).map(|s| {
            s.replace(" | Mixlr", "")
                .replace(" broadcast live on Mixlr.", "")
        });
        let response = json(required(
            rx!(r"var\s+(?:broadcasts|savedBroadcast)\s*=\s*(\[.*?\]|\{.*?\})\s*;"),
            &p.body,
        )?)?;
        for v in response
            .as_array()
            .map_or_else(|| std::slice::from_ref(&response), Vec::as_slice)
        {
            let user = field(&v["username"])?;
            let mut name = field(&v["title"])?.to_owned();
            if let Some(slug) = v["slug"].as_str()
                && slug.split('-').count() == name.replace('-', " ").split_whitespace().count() + 1
                && let Some((_, suffix)) = slug.rsplit_once('-')
            {
                name.push(' ');
                name.push_str(suffix);
            }
            let date = field(&v["started_at"])
                .or_else(|_| field(&v["saved_at"]))?
                .get(..10)
                .ok_or(Error::Protocol)?;
            let target = url(field(&v["streams"]["http"]["url"])?)?;
            self.push(Entry::new(target).with_name(Some(format!("{user} - {date} {name}.mp3"))));
        }
        Ok(())
    }
    pub(super) fn mixotic(&mut self, p: &Page) -> Result<()> {
        let id = leaf(self.source);
        let mix = required(rx!(r"<h2>(.*?)</h2>"), &p.body)?;
        let date = rx!(r">(\d{4})[- /.](\d\d)[- /.](\d\d)<")
            .captures(&p.body)
            .ok_or(Error::Protocol)?;
        let name = format!(
            "{id} - {mix} (Mixotic Mix {id}) ({}-{}-{})",
            &date[3], &date[2], &date[1]
        );
        self.title = Some("Mixotic Mix".into());
        let path = self
            .source
            .path()
            .replace("dj-sets", "dj-set-download")
            .replace("dj-mixes", "dj-mix-download");
        let files = self.get(&join(&p.url, &path)?)?;
        for raw in values(rx!(r#"<a href="/?files/([^"]+)"#), &files.body) {
            let target = url(&format!("https://mixotic.net/files/{raw}"))?;
            let filename = leaf(&target)
                .rsplit_once('.')
                .map(|(_, ext)| format!("{name}.{ext}"));
            self.push(Entry::new(target).with_name(filename));
        }
        Ok(())
    }

    pub(super) fn music(&mut self, u: &Url) -> Result<()> {
        let id = u
            .query()
            .and_then(|q| q.split_once('='))
            .ok_or(Error::InvalidUrl)?
            .1;
        let path = match u.path() {
            "/artist/album" => {
                format!("/api/artist/albums/{id}?id={id}&offset=0&total=true&limit=1000")
            }
            "/playlist" => format!("/api/playlist/detail?id={id}"),
            _ => format!("/api/album/{id}/"),
        };
        let response = json(
            &self
                .get(&url(&format!("https://music.163.com{path}"))?)?
                .body,
        )?;
        if response["msg"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("no resource"))
        {
            return Err(Error::NotFound);
        }
        if u.path() == "/artist/album" {
            for album in rows(&response["hotAlbums"]) {
                let fid = number(&album["id"]).ok_or(Error::Protocol)?;
                self.add(&format!("https://music.163.com/album?id={fid}"))?;
            }
            return Ok(());
        }
        let (record, key, creator) = if u.path() == "/playlist" {
            (
                &response["result"],
                "tracks",
                &response["result"]["creator"]["signature"],
            )
        } else {
            (
                &response["album"],
                "songs",
                &response["album"]["artist"]["name"],
            )
        };
        let name = field(&record["name"])?;
        let date = record["publishTime"]
            .as_i64()
            .filter(|&t| t > 0)
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|d| d.format("%Y-%m-%d").to_string());
        let prefix = date.as_ref().map(|d| format!("{d} - ")).unwrap_or_default();
        self.title = Some(format!(
            "{prefix}{} - {name}",
            creator.as_str().unwrap_or("-")
        ));
        let album = if key == "songs" { name } else { "-" };
        let tracks = record[key].as_array().ok_or(Error::Protocol)?;
        let width = if tracks.len() < 100 { 2 } else { 3 };
        for (i, v) in tracks.iter().enumerate() {
            let q = ["hMusic", "mMusic", "lMusic", "bMusic"]
                .iter()
                .find_map(|k| v[*k].as_object())
                .ok_or(Error::Protocol)?;
            let fid = number(&v["id"]).ok_or(Error::Protocol)?;
            let artist = field(&v["artists"][0]["name"])?;
            let song = field(&v["name"])?;
            let ext = q
                .get("extension")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?;
            let filename = format!(
                "{:0width$}.{}_{artist} - {album} - {song}.{ext}",
                i + 1,
                date.as_deref().unwrap_or("-")
            );
            self.push(
                Entry::new(url(&format!("https://music.163.com/song?id={fid}"))?)
                    .with_name(Some(filename))
                    .with_size(q.get("size").and_then(number)),
            );
        }
        Ok(())
    }

    pub(super) fn spass(&mut self, u: &Url) -> Result<()> {
        if u.path() == "/details" {
            let (_, id) = u
                .query_pairs()
                .find(|(k, _)| k == "videoId")
                .ok_or(Error::NotFound)?;
            return self.player(&id);
        }
        if let Some(id) = first(
            rx!(
                r"/(?:(?:myspass/)?shows/(?:tv|web)shows/(?:[a-z0-9_-]+/[^/]+/|.+video\.php\?id=)|channels/[^/]+/\d+/)(\d+)/?$"
            ),
            u.as_str(),
        ) {
            return self.player(id);
        }
        let p = self.get(u)?;
        self.title = first(
            rx!(r"itemprop='name'>([^<]+?) - (?:im kostenlosen|Ganze Folgen|Der gratis)"),
            &p.body,
        )
        .map(decode)
        .or_else(|| {
            first(rx!(r"/shows/[^/]+/([^/]+)"), u.path()).map(|name| name.replace('-', " "))
        });
        if p.body.contains("channel_playlist") {
            return self.episodes(&p.body);
        }
        for season in values(
            rx!(r#"(<option data-remote-args="[^"]+category=full_episode.*?</option>)"#),
            &p.body,
        )
        .take(self.options.max_pages)
        {
            if self.full() {
                break;
            }
            let sid = required(rx!(r"seasonId=(\d+)"), season)?;
            let fid = required(rx!(r"formatId=(\d+)"), season)?;
            let endpoint = url(&format!(
                "https://www.myspass.de/frontend/php/ajax.php?query=bob&formatId={fid}&seasonId={sid}&category=full_episode&sortBy=episode_desc"
            ))?;
            let episodes = self.get(&endpoint)?;
            self.episodes(&episodes.body)?;
        }
        if self.items.is_empty()
            && let Some(id) = first(rx!(r#"data-videoid="(\d+)"#), &p.body)
        {
            self.player(id)?;
        }
        Ok(())
    }
    fn episodes(&mut self, s: &str) -> Result<()> {
        for id in values(rx!(r#"href="/(?:shows|channels)/[^"]+?/(\d+)/""#), s) {
            self.player(id)?;
        }
        Ok(())
    }
    fn player(&mut self, id: &str) -> Result<()> {
        let mut target = url("https://www.myspass.de/player")?;
        target.query_pairs_mut().append_pair("video", id);
        self.push(Entry::new(target));
        Ok(())
    }
}
