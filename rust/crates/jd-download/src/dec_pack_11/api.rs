use super::{
    Crawler, Entry, Error, HeaderMap, HeaderValue, PEER, Result, Url, Value, ajax, field, first,
    header, join, json, leaf, number, referer_headers, required, rows, rx, unbase, url,
};

fn query(u: &Url, k: &str) -> Option<String> {
    u.query_pairs()
        .find(|(name, _)| name == k)
        .map(|(_, value)| value.into_owned())
}
fn course_query(u: &Url) -> Result<(&'static str, String)> {
    let course = query(u, "courseId")
        .or_else(|| first(rx!(r"/video-courses/([a-f0-9-]{4,})"), u.path()).map(String::from));
    let clip = query(u, "clipId")
        .or_else(|| first(rx!(r"/clips?/([a-f0-9-]+)"), u.path()).map(String::from));
    let (key, arg, id) = if let Some(id) = course {
        ("videoCourse", "courseId", id)
    } else if let Some(id) = clip {
        ("videoCourseByClipId", "clipId", id)
    } else {
        (
            "videoCourse",
            "courseId",
            first(rx!(r"^/(?:library/)?courses/([^/]+)"), u.path())
                .ok_or(Error::NotFound)?
                .to_owned(),
        )
    };
    let q = format!(
        "query{{{key}({arg}:{}){{title modules{{title clips{{clipId title duration version type url}}}}}}}}",
        Value::String(id)
    );
    Ok((key, serde_json::json!({"query":q}).to_string()))
}

fn peer_entry(u: &Url, v: &Value) -> Result<Entry> {
    let target = join(
        u,
        v["url"]
            .as_str()
            .or_else(|| v["embedPath"].as_str())
            .ok_or(Error::Protocol)?,
    )?;
    let host = target.host_str().ok_or(Error::Protocol)?;
    let site = if PEER.binary_search(&host).is_ok() {
        host
    } else {
        host.strip_prefix("www.").unwrap_or(host)
    };
    if PEER.binary_search(&site).is_err()
        || !rx!(r"^/(?:videos/(?:watch|embed)|w)/[\w+-]+$").is_match(target.path())
    {
        return Err(Error::Protocol);
    }
    let name = v["name"].as_str().map(|title| {
        let date = v["createdAt"]
            .as_str()
            .and_then(|s| first(rx!(r"(\d{4}-\d{2}-\d{2})"), s))
            .map_or_else(String::new, |d| format!("{d}_"));
        let author = v["account"]["name"]
            .as_str()
            .filter(|a| !a.is_empty())
            .map_or_else(String::new, |a| format!("{a}_"));
        format!("{date}{}_{author}{title}.mp4", site.replace('.', "_"))
    });
    Ok(Entry::new(target).with_name(name))
}

impl Crawler<'_> {
    fn data(&mut self, u: &Url, h: &HeaderMap, post: Option<String>) -> Result<Value> {
        let page = self.request(u, h, post, true)?;
        if page.location.is_some() {
            return Err(Error::Unsupported);
        }
        if page.body.contains("\"Track not found") || page.body.contains("\"Playlist not found") {
            return Err(Error::NotFound);
        }
        json(&page.body)
    }
    pub(super) fn course(&mut self, u: &Url) -> Result<()> {
        let (key, body) = course_query(u)?;
        let mut h = HeaderMap::new();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let api = url("https://app.pluralsight.com/ilx/course-builder/api/graphql")?;
        let v = self.data(&api, &h, Some(body))?;
        let course = &v["data"][key];
        if course.is_null() {
            return Err(Error::NotFound);
        }
        self.title = Some(field(&course["title"])?.to_owned());
        for (i, m) in rows(&course["modules"]).enumerate() {
            let module = field(&m["title"])?.trim();
            for (j, c) in rows(&m["clips"]).enumerate() {
                if self.full() {
                    return Ok(());
                }
                match field(&c["type"])?.to_ascii_lowercase().as_str() {
                    "link" => self.add(field(&c["url"])?)?,
                    "clip" => {
                        let mut target = join(&api, "/course-player")?;
                        target
                            .query_pairs_mut()
                            .append_pair("clipId", field(&c["clipId"])?);
                        let name = format!(
                            "{:02}-{:02} - {module} -- {}.mp4",
                            i + 1,
                            j + 1,
                            field(&c["title"])?
                        );
                        self.push(Entry::new(target).with_name(Some(name)));
                    }
                    _ => return Err(Error::Protocol),
                }
            }
        }
        Ok(())
    }
    pub(super) fn peer(&mut self, u: &Url) -> Result<()> {
        let channel = required(rx!(r"^/./([^/]+)/videos"), u.path())?;
        let mut h = referer_headers(&join(u, &format!("/c/{channel}/videos?s=1"))?);
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        let base = format!("/api/v1/video-channels/{channel}");
        self.data(&join(u, &base)?, &h, None)?;
        let info = self.data(
            &join(
                u,
                &format!("{base}/videos?start=0&count=0&sort=-publishedAt"),
            )?,
            &h,
            None,
        )?;
        let total = number(&info["total"]).ok_or(Error::Protocol)?;
        if total == 0 {
            return Err(Error::Empty);
        }
        self.title = Some(channel.to_owned());
        let mut start = 0;
        for _ in 0..self.options.max_pages {
            let path = format!(
                "{base}/videos?start={start}&count=25&sort=-publishedAt&skipCount=true&nsfw=both"
            );
            let v = self.data(&join(u, &path)?, &h, None)?;
            let batch = v["data"].as_array().ok_or(Error::Protocol)?;
            for video in batch {
                let e = peer_entry(u, video)?;
                if self.seen.contains(&e.url) {
                    return Ok(());
                }
                self.push(e);
                if self.full() || self.items.len() as u64 >= total {
                    return Ok(());
                }
            }
            if batch.len() < 25 {
                break;
            }
            start += batch.len();
        }
        Ok(())
    }
    pub(super) fn piet(&mut self, u: &Url) -> Result<()> {
        let p = self.get(u)?;
        let token = unbase(required(rx!(r#""v"\s*:\s*"([^"]+)""#), &p.body)?)?;
        let mut h = ajax(u);
        h.insert(
            "x-origin-integrity",
            HeaderValue::from_str(&token).map_err(|_| Error::Protocol)?,
        );
        let id = leaf(u);
        let api = url("https://www.pietsmiet.de/api/v1/")?;
        let info = self.data(
            &join(&api, &format!("videos/{id}?include[]=playlist"))?,
            &h,
            None,
        )?;
        self.title = Some(format!(
            "{id}-{}",
            info["video"]["slug"].as_str().unwrap_or_default()
        ));
        let v = self.data(
            &join(&api, &format!("utility/player?video={id}&preset=quality"))?,
            &h,
            None,
        )?;
        for track in rows(&v["options"]["tracks"]) {
            if let Some(src) = track["sources"]["hls"]["src"].as_str() {
                self.push(
                    Entry::new(join(u, src)?)
                        .with_name(track["full_title"].as_str().map(|s| format!("{s}.mp4")))
                        .with_referer(Some(u.clone())),
                );
            }
        }
        Ok(())
    }
    pub(super) fn playeur(&mut self, u: &Url) -> Result<()> {
        let api = url(&format!("https://api.playeur.com/v1/videos/{}", leaf(u)))?;
        let v = self.data(&api, &HeaderMap::new(), None)?;
        if !field(&v["object"])?.eq_ignore_ascii_case("video")
            || !field(&v["video_status"])?.eq_ignore_ascii_case("done")
        {
            return Err(Error::NotFound);
        }
        self.title = Some(field(&v["title"])?.to_owned());
        for k in ["cover_image_url", "preview_image_url"] {
            if let Some(raw) = v[k].as_str() {
                self.add(raw)?;
            }
        }
        for k in ["videos", "audio"] {
            if let Some(map) = v[k].as_object() {
                for raw in map.values() {
                    self.add(field(raw)?)?;
                }
            }
        }
        if self.items.is_empty() && (!v["tier"].is_null() || !v["rental"].is_null()) {
            return Err(Error::AccountRequired);
        }
        Ok(())
    }
    fn song(&mut self, v: &Value, track: bool) -> Result<()> {
        let name = field(&v["title"])?;
        if track {
            self.push(
                Entry::new(url(field(&v["streams"]["mp3"])?)?)
                    .with_name(Some(format!("{name}.mp3"))),
            );
        }
        if let Some(raw) = v["covers"]["original"].as_str() {
            let cover = url(raw)?;
            let ext = leaf(&cover).rsplit_once('.').map_or("jpg", |(_, e)| e);
            let filename = format!("{name}_cover.{ext}");
            self.push(Entry::new(cover).with_name(Some(filename)));
        }
        Ok(())
    }
    pub(super) fn pony(&mut self, u: &Url) -> Result<()> {
        let id = required(rx!(r"/(\d+)"), u.path())?;
        let (path, key) = if u.path().starts_with("/tracks/") {
            (format!("tracks/{id}?log=true"), "track")
        } else if u.path().starts_with("/albums/") {
            (format!("albums/{id}"), "album")
        } else {
            (format!("playlists/{id}"), "")
        };
        let mut h = HeaderMap::new();
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        let data = self.data(&url(&format!("https://pony.fm/api/web/{path}"))?, &h, None)?;
        let v = if key.is_empty() { &data } else { &data[key] };
        if number(&v["track_count"]) == Some(0) {
            return Err(Error::NotFound);
        }
        self.title = Some(field(&v["title"])?.to_owned());
        for t in rows(&v["tracks"]) {
            if self.full() {
                return Ok(());
            }
            self.song(t, true)?;
        }
        self.song(v, key == "track")
    }
}
