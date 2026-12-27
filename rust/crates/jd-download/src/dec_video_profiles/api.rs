use super::{Crawler, Error, Method, Url, first, join, leaf, rx};
use serde_json::Value;
use std::collections::HashSet;

fn scalar(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|n| n.to_string()))
}

impl Crawler<'_> {
    fn json(&mut self, url: &Url, method: Method) -> Result<Value, Error> {
        let page = self.fetch(url, method)?;
        let value: Value = serde_json::from_str(&page.body).map_err(|_| Error::Protocol)?;
        if let Some(code) = value["statusCode"].as_u64() {
            super::classify(u16::try_from(code).map_err(|_| Error::Protocol)?, "")?;
        }
        Ok(value)
    }

    pub(super) fn xvideos(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        if let Some(fragment) = root.fragment() {
            if let Some(id) = first(rx!(r"^quickies/./(\d+)$"), fragment) {
                self.add(&format!("https://www.xvideos.com/video{id}/x"), None);
                return Ok(());
            }
            if fragment == "_tabRed" {
                return Err(Error::AccountRequired);
            }
        }
        if root.path().starts_with("/account/") {
            return Err(Error::AccountRequired);
        }
        let page = self.fetch(&root, Method::Get)?;
        let user = first(rx!(r"^/(?:[^/]+/)?([\w-]+)"), page.url.path()).ok_or(Error::Protocol)?;
        self.package = Some(user.to_owned());
        let mut ids = HashSet::new();
        if rx!(r#""has_quickies"\s*:\s*true"#).is_match(&page.body)
            && let Some(id) = first(rx!(r"profile-report-form-(\d+)_"), &page.body)
        {
            self.video_pages(
                &format!("/quickies-api/profilevideos/all/none/B/{id}"),
                true,
                &mut ids,
            )?;
        }
        self.video_pages(&format!("/channels/{user}/videos/new"), false, &mut ids)
    }

    fn video_pages(
        &mut self,
        path: &str,
        short: bool,
        ids: &mut HashSet<String>,
    ) -> Result<(), Error> {
        let start = self.items.len();
        for n in 0..self.remaining {
            if self.done() {
                break;
            }
            let (suffix, data) = if short {
                (format!("/{n}"), "")
            } else if n == 0 {
                (String::new(), "is_first=true&main_cats=false")
            } else {
                (format!("/{n}"), "main_cats=false")
            };
            let url = join(&self.root, &format!("{path}{suffix}"))?;
            let value = self.json(&url, Method::Post(data.to_owned()))?;
            let before = self.items.len();
            for v in value["videos"].as_array().into_iter().flatten() {
                let Some(raw) = v["u"].as_str().or_else(|| v["url"].as_str()) else {
                    continue;
                };
                let id = scalar(&v["id"]).unwrap_or_else(|| raw.to_owned());
                if !ids.insert(id.clone()) {
                    continue;
                }
                let title = v["title"]
                    .as_str()
                    .or_else(|| raw.rsplit('/').next())
                    .unwrap_or_default();
                self.add(raw, Some(format!("{id}_{}.mp4", title.replace('_', " "))));
            }
            if self.items.len() == before
                || if short {
                    value["hasMoreVideos"] != true
                } else {
                    value["nb_videos"].as_u64().is_none_or(|total| {
                        self.items.len() - start >= usize::try_from(total).unwrap_or(usize::MAX)
                    })
                }
            {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn manyvids(&mut self) -> Result<(), Error> {
        let root = self.root.clone();
        let mut parts = root.path().trim_matches('/').split('/');
        let kind = parts.next().ok_or(Error::InvalidUrl)?;
        let id = parts.next().ok_or(Error::InvalidUrl)?;
        if kind.eq_ignore_ascii_case("video") {
            return self.many_video(id);
        }
        let slug = parts.next().unwrap_or(id);
        self.package = Some(slug.replace('-', " "));
        let url = join(
            &root,
            &format!("https://www.manyvids.com/Profile/{id}/{slug}/Store/Videos/"),
        )?;
        self.fetch(&url, Method::Get)?;
        let mut n = 1;
        let mut seen = HashSet::new();
        while !self.done() {
            let api = join(&url, &format!("/bff/store/videos/{id}/?page={n}"))?;
            let data = self.json(&api, Method::Get)?;
            let before = self.items.len();
            for v in data["data"].as_array().into_iter().flatten() {
                let Some(key) = scalar(&v["id"]) else {
                    continue;
                };
                if !seen.insert(key.clone()) {
                    continue;
                }
                if v["price"]["free"] == true {
                    let slug = v["slug"].as_str().unwrap_or_default();
                    self.add(&format!("/Video/{key}/{slug}"), None);
                    continue;
                }
                let base = format!(
                    "{}_{}",
                    v["creator"]["slug"].as_str().unwrap_or_default(),
                    v["title"].as_str().unwrap_or_default()
                );
                self.picture(&v["thumbnail"]["url"], &base);
                if let Some(raw) = v["preview"]["url"].as_str() {
                    self.add(raw, Some(format!("{base}_PREVIEW.mp4")));
                }
            }
            let Some(next) = data["pagination"]["nextPage"].as_u64() else {
                break;
            };
            if next <= n || self.items.len() == before {
                break;
            }
            n = next;
        }
        Ok(())
    }

    fn picture(&mut self, value: &Value, base: &str) {
        if let Some(raw) = value.as_str()
            && let Ok(url) = join(&self.root, raw)
        {
            self.add(raw, Some(format!("{base}_{}", leaf(&url))));
        }
    }

    fn many_video(&mut self, id: &str) -> Result<(), Error> {
        let url = join(
            &self.root,
            &format!("https://video-player-bff.estore.kiwi.manyvids.com/vercel/videos/{id}"),
        )?;
        let info = self.json(&url, Method::Get)?;
        let data = &info["data"];
        let title = data["title"].as_str().ok_or(Error::Protocol)?;
        self.package = Some(title.to_owned());
        let base = format!(
            "{}_{title}",
            data["model"]["displayName"].as_str().unwrap_or_default()
        );
        self.picture(&data["thumbnail"], &base);
        self.picture(&data["screenshot"], &base);
        if self.done() {
            return Ok(());
        }
        let access = self.json(&join(&url, &format!("{id}/private"))?, Method::Get)?;
        let files = &access["data"];
        if data["price"]["free"] == true {
            for key in ["filepath", "transcodedFilepath"] {
                if let Some(raw) = files[key].as_str() {
                    self.add(raw, Some(format!("{base}.mp4")));
                }
            }
        } else if let Some(raw) = files["teaser"]["filepath"].as_str() {
            self.add(raw, Some(format!("{base}_PREVIEW.mp4")));
        }
        Ok(())
    }

    pub(super) fn pornbox(&mut self) -> Result<(), Error> {
        let url = join(
            &self.root,
            &format!("https://pornbox.com/contents/{}", leaf(&self.root)),
        )?;
        let data = self.json(&url, Method::Get)?;
        let title = data["scene_name"].as_str().ok_or(Error::Protocol)?;
        self.package = Some(title.to_owned());
        for (pointer, suffix) in [
            ("/thumbnail/large", "thumbnail.jpg"),
            ("/player_poster", "player_poster.jpg"),
            ("/video_preview", "preview.mp4"),
        ] {
            if let Some(raw) = data.pointer(pointer).and_then(Value::as_str) {
                self.add(raw, Some(format!("{title}_{suffix}")));
            }
        }
        if data["is_purchased"] == true {
            for (key, label) in [
                ("image_gallery_zip", "image_gallery"),
                ("image_screenshot_zip", "image_screenshot"),
            ] {
                if let Some(raw) = data[key]["url"].as_str() {
                    let i = self.items.len();
                    self.add(raw, Some(format!("{title}_{label}.zip")));
                    if let Some(entry) = self.items.get_mut(i) {
                        entry.size = data[key]["size"].as_u64();
                    }
                }
            }
        }
        let id = data["medias"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["type"] == "free")
            .filter_map(|v| scalar(&v["media_id"]))
            .next_back();
        if let Some(id) = id
            && !self.done()
            && id.bytes().all(|b| b.is_ascii_digit())
        {
            let streams = self.json(
                &join(&url, &format!("/media/{id}/stream?label_id=29"))?,
                Method::Get,
            )?;
            let best = streams["fallback"]
                .as_object()
                .into_iter()
                .flat_map(serde_json::Map::values)
                .filter_map(Value::as_array)
                .flatten()
                .max_by_key(|q| q["bitrate"].as_u64());
            if let Some(q) = best
                && let Some(raw) = q["src"].as_str()
            {
                let quality = scalar(&q["quality"]).unwrap_or_default();
                self.add(
                    raw,
                    Some(format!(
                        "{title}_trailer_{quality}_bitrate_{}.mp4",
                        q["bitrate"]
                    )),
                );
            }
        }
        Ok(())
    }
}
