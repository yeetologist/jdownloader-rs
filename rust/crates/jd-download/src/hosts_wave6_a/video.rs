use super::{Error, Url, Visit, first, parse_json, rx, string};

pub(super) fn mp4(title: &str) -> String {
    let title = title.trim();
    if title.to_ascii_lowercase().ends_with(".mp4") {
        title.to_owned()
    } else {
        format!("{title}.mp4")
    }
}

fn adaptive(src: &str) -> bool {
    rx!(r"\.(?:mpd|m3u8|f4m)(?:[?#\x22'\s<]|$)").is_match(src)
}

fn sources(html: &str, hex: bool) -> Result<Option<String>, Error> {
    let raw = if hex {
        first(rx!(r"videoSources\s*=\s*(\[[^\]]+\])"), html)
    } else {
        first(rx!(r#""?sources"?\s*:\s*(\[[^\]]+\])"#), html)
            .or_else(|| first(rx!(r":\s*(\[[^\]]+[a-z0-9]{60}/v\.mp4[^\]]+\])"), html))
    };
    let Some(raw) = raw else { return Ok(None) };
    let data = parse_json(raw)?;
    let mut best = None;
    let mut height = None;
    let mut stream = false;
    for item in data.as_array().ok_or(Error::Protocol)? {
        let Some(src) = item
            .as_str()
            .or_else(|| item["file"].as_str())
            .or_else(|| item["src"].as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if adaptive(src) {
            stream = true;
            continue;
        }
        let quality = ["label", "res"]
            .into_iter()
            .find_map(|k| {
                item[k]
                    .as_u64()
                    .or_else(|| first(rx!(r"(\d+)p?$"), item[k].as_str()?)?.parse().ok())
            })
            .unwrap_or(0);
        if height.is_some_and(|n| n >= quality) {
            continue;
        }
        let mut src = src.to_owned();
        if hex && let Ok(key) = string(&item["key"]) {
            let mut url = Url::parse(&src).map_err(|_| Error::Protocol)?;
            url.query_pairs_mut().append_pair("h", key);
            src = url.into();
        }
        best = Some(src);
        height = Some(quality);
    }
    if best.is_none() && stream {
        return Err(Error::Unsupported);
    }
    Ok(best)
}

impl Visit<'_> {
    pub(super) fn video(&mut self, html: &str) -> Result<Option<Url>, Error> {
        let fid = &self.link.fid;
        let site = self.link.site;
        let src = match site {
            "porrfilmer.biz" => {
                let slug = self
                    .link
                    .url
                    .path()
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .ok_or(Error::Protocol)?;
                self.info.name = mp4(&slug.replace('-', " "));
                let src = first(
                    rx!(r#"<source\s+src=["']([^"']+)["'][^>]*type=["']video/mp4"#),
                    html,
                );
                if src.is_none() && !html.contains(&format!("/video/{fid}")) && !adaptive(html) {
                    return Err(Error::NotFound);
                }
                src.map(str::to_owned)
            }
            "pornhex.com" | "nonktube.com" => {
                let hex = site == "pornhex.com";
                let title = if hex && self.link.url.path().starts_with("/video/embed/") {
                    first(
                        rx!(r#"clickUrl\s*=\s*['"]https?://[^/]+/video/([\w-]+)"#),
                        html,
                    )
                    .unwrap_or(fid)
                } else {
                    fid
                };
                self.info.name = mp4(&title.replace('-', " "));
                sources(html, hex)?
            }
            "luscious.net" => return self.luscious(html),
            _ => {
                let title = first(rx!(r"<title>([^<]+)</title>"), html)
                    .unwrap_or(fid)
                    .trim();
                let title = title
                    .rsplit_once(' ')
                    .filter(|(_, suffix)| suffix.eq_ignore_ascii_case(site))
                    .map_or(title, |(name, _)| name);
                self.info.name = mp4(title);
                first(
                    rx!(r#""contentUrl"\s*:\s*"([^"]+\.mp4(?:\?[^"]*)?)""#),
                    html,
                )
                .map(|s| s.replace("\\/", "/"))
            }
        };
        if let Some(s) = src {
            return self.target(&s);
        }
        if adaptive(html) {
            return Err(Error::Unsupported);
        }
        Ok(None)
    }

    fn luscious(&mut self, html: &str) -> Result<Option<Url>, Error> {
        let title = rx!(r"_\d+$")
            .replace_all(&self.link.fid, "")
            .replace(['-', '_'], " ");
        let best = rx!(r#"<source[^>]*\bsrc=["']([^"']+)"#)
            .captures_iter(html)
            .filter_map(|c| c.get(1).map(|m| m.as_str()))
            .filter(|s| !adaptive(s))
            .enumerate()
            .max_by_key(|(idx, s)| {
                (
                    first(rx!(r"(\d+)\.mp4(?:[?#]|$)"), s)
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(0),
                    std::cmp::Reverse(*idx),
                )
            })
            .map(|(_, s)| s)
            .or_else(|| first(rx!(r#"<source[^>]*srcset=["']([^"'\s]+)"#), html));
        let ext = best
            .and_then(|s| first(rx!(r"(\.(?:mp4|webm|jpe?g|png|webp|gif))(?:[?#]|$)"), s))
            .unwrap_or(".mp4");
        self.info.name = format!("{}{ext}", title.trim().trim_end_matches(ext));
        match best {
            Some(s) => self.target(s),
            None if adaptive(html) => Err(Error::Unsupported),
            None => Ok(None),
        }
    }
}
