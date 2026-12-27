use super::{
    Error, HashSet, HeaderMap, HeaderValue, List, Method, Result, Value, Web, body, checked, data,
    field, first, get, header, json, pages, parse, rows, rx,
};
const EPISODE: &str = "query($id:ID!){item(id:$id){id title description duration startDate episodeNumber image{url1X1} show{id title} programSet{id publicationService{organizationName}} audioList{href distributionType audioBitrate audioCodec}}}";
const SHOW: &str = "query($id:ID!,$count:Int!,$after:Cursor){show(id:$id){id title description publicationService{organizationName} items(first:$count after:$after filter:{isPublished:{equalTo:true}}){pageInfo{hasNextPage endCursor} nodes{id url title description duration startDate episodeNumber image{url1X1} audioList{href distributionType audioBitrate audioCodec}}}}}";
pub(super) fn ard(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let path = out.source.path().trim_end_matches('/');
    let id = path.rsplit('/').next().ok_or(Error::InvalidUrl)?;
    let show = if id.starts_with("urn:") {
        id.starts_with("urn:ard:show:")
    } else {
        path.starts_with("/sendung/")
    };
    let mut vars = json!({"id":id});
    if show {
        vars["count"] = json!(24);
    }
    let api = parse("https://api.ardaudiothek.de/graphql")?;
    let mut headers = HeaderMap::new();
    for key in [header::CONTENT_TYPE, header::ACCEPT] {
        headers.insert(key, HeaderValue::from_static("application/json"));
    }
    let mut cursors = HashSet::new();
    for _ in 0..out.options.max_pages {
        let request = json!({"query":if show{SHOW}else{EPISODE},"variables":vars});
        let response = web.page_with_headers(Method::Post(request.to_string()), &api, &headers)?;
        checked(response.status)?;
        let root = data(&response.body)?;
        let item = &root["data"][if show { "show" } else { "item" }];
        if item.is_null() {
            return Err(Error::NotFound);
        }
        if !show {
            out.title(field(item, &["/show/title"]));
            return episode(out, item);
        }
        out.title(field(item, &["/title"]));
        for node in rows(&item["items"]["nodes"]) {
            episode(out, node)?;
            if out.full() {
                break;
            }
        }
        let info = &item["items"]["pageInfo"];
        let Some(cursor) = info["endCursor"].as_str() else {
            break;
        };
        if out.full() || info["hasNextPage"] != true || !cursors.insert(cursor.to_owned()) {
            break;
        }
        vars["after"] = json!(cursor);
    }
    if out.items.is_empty() {
        return Err(Error::NotFound);
    }
    if out.items.len() > 1 {
        let width = out.items.len().to_string().len();
        for (i, e) in out.items.iter_mut().enumerate() {
            if let Some(n) = &mut e.name {
                *n = format!("{:0width$} - {n}", i + 1);
            }
        }
    }
    Ok(())
}
fn episode(out: &mut List<'_>, item: &Value) -> Result<()> {
    let mut best = None;
    for a in rows(&item["audioList"]) {
        let Some(href) = field(a, &["/href"]) else {
            continue;
        };
        let rate = a["audioBitrate"].as_u64();
        let bonus: u64 = if a["distributionType"] == "download" {
            1_000_000
        } else {
            0
        };
        let score = rate.map_or(bonus, |r| r.saturating_add(bonus));
        if best.is_none_or(|(s, _, _)| score > s) {
            best = Some((score, href, rate));
        }
    }
    let (_, href, rate) = best.ok_or(Error::Protocol)?;
    let ext = first(rx!(r"\.([A-Za-z0-9]{2,4})(?:\?.*)?$"), href).map_or("mp3", |s| s);
    let size = item["duration"]
        .as_u64()
        .and_then(|n| n.checked_mul(rate?)?.checked_mul(125));
    out.add(
        href,
        item["title"].as_str().map(|s| format!("{s}.{ext}")),
        size,
    );
    Ok(())
}
pub(super) fn br(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let id = out
        .source
        .path()
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .ok_or(Error::InvalidUrl)?;
    let mut count = 24;
    for page in 1..=out.options.max_pages {
        let root = get(
            web,
            &format!(
                "https://www.br.de/mediathek/podcast/api/podcasts/{id}/episodes?items_per_page={count}&page={page}"
            ),
        )?;
        let result = &root["result"];
        let before = out.items.len();
        for e in rows(&result["episodes"]) {
            out.title(field(e, &["/podcast/title"]));
            let a = &e["enclosure"];
            if let Some(s) = a["url"].as_str() {
                out.add(
                    s,
                    a["filename"].as_str().map(str::to_owned),
                    a["length"].as_u64(),
                );
            }
            if out.full() {
                break;
            }
        }
        let meta = &result["meta"]["episodes"];
        if let Some(n) = meta["items_per_page"].as_u64() {
            count = n;
        }
        if out.full()
            || out.items.len() == before
            || meta["pages"].as_u64().is_none_or(|n| page as u64 >= n)
        {
            break;
        }
    }
    Ok(())
}

const AUDIO: &str = "https://audioapi.orf.at";
pub(super) fn orf(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let p = out.source.path();
    let broadcast = rx!(
        r"^https://(?:([a-z0-9]+)\.orf\.at/(?:player|programm)|radiothek\.orf\.at/([a-z0-9]+))/(\d+)/([a-z0-9]+)"
    );
    if let Some(c) = broadcast.captures(out.source.as_str()) {
        let channel = c.get(1).or_else(|| c.get(2)).ok_or(Error::InvalidUrl)?;
        return radio(web, out, channel.as_str(), &c[3], &c[4]);
    }
    if let Some(id) = first(rx!(r"/(?:collection|podcast/highlights)/(\d+)"), p) {
        return collection(web, out, id);
    }
    if let Some(c) = rx!(r"^/podcasts?/([a-z0-9]+)/([\w-]+)(?:/([\w-]+))?").captures(p) {
        let root = get(
            web,
            &format!(
                "{AUDIO}/radiothek/api/2.0/podcast/{}/{}?episodes&_o=sound.orf.at",
                &c[1], &c[2]
            ),
        )?;
        return podcast(out, &root["payload"], c.get(3).map(|s| s.as_str()));
    }
    if let Some(c) = rx!(r"/radio/([a-z0-9]+)/sendung/(\d+)").captures(p) {
        let root = get(
            web,
            &format!(
                "{AUDIO}/{}/api/json/5.0/broadcast/{}?_o=sound.orf.at",
                &c[1], &c[2]
            ),
        )?;
        pages::media(out, &root["payload"]);
        return Ok(());
    }
    let html = body(web, out.source)?;
    if p.starts_with("/artikel/") {
        out.title(pages::title(&html));
        let audio = rx!(r#"class="oon-audio"[^>]*data-url\s*=\s*"(https?://[^"]+)""#);
        for c in audio.captures_iter(&html) {
            let name = c[1]
                .rsplit('/')
                .next()
                .zip(out.title.as_ref())
                .map(|(n, t)| format!("{t}-{n}"));
            out.add(&c[1], name, None);
            if out.full() {
                break;
            }
        }
        return Ok(());
    }
    if p.starts_with("/program/") && html.contains("data-ppid=") {
        let mut ids = HashSet::new();
        for c in rx!(r#"data-ppid="([a-f0-9-]+)""#)
            .captures_iter(&html)
            .take(out.options.max_pages)
        {
            if !ids.insert(c[1].to_owned()) {
                continue;
            }
            let root = get(
                web,
                &format!(
                    "https://api-tvthek.orf.at/api/v4.2/public/content-by-dds-programplanguid/{}",
                    &c[1]
                ),
            )?;
            if let Some(id) = root["episode"]["encrypted_id"].as_str() {
                encrypted(web, out, id)?;
            } else {
                pages::media(out, &root["episode"]);
            }
            if out.full() {
                break;
            }
        }
        return Ok(());
    }
    let nuxt = first(
        rx!(r#"(?s)id="__NUXT_DATA__"[^>]*>(\[.*?\])</script>"#),
        &html,
    )
    .and_then(|s| serde_json::from_str::<Value>(s).ok());
    let index =
        first(rx!(r#""encrypted_id"\s*:\s*(\d+)"#), &html).and_then(|s| s.parse::<usize>().ok());
    let id = nuxt
        .as_ref()
        .and_then(|n| n.get(index?)?.as_str())
        .or_else(|| first(rx!(r#""encrypted_id"\s*:\s*"([^"]+)""#), &html))
        .or_else(|| first(rx!(r#""([a-zA-Z0-9]{36})""#), &html));
    if let Some(id) = id {
        encrypted(web, out, id)?;
    } else {
        pages::embedded(out, &html);
    }
    Ok(())
}
fn podcast(out: &mut List<'_>, v: &Value, slug: Option<&str>) -> Result<()> {
    let author = v["author"].as_str().map_or("", |s| s);
    if let Some(t) = v["title"].as_str() {
        out.title(Some(&format!("{author} - {t}")));
    }
    let selected = slug.and_then(|s| rows(&v["episodes"]).find(|e| e["slug"] == s));
    for e in rows(&v["episodes"]).filter(|e| selected.is_none_or(|s| s == *e)) {
        let a = rows(&e["enclosures"])
            .find(|a| a["type"] == "audio/mpeg")
            .ok_or(Error::Unsupported)?;
        let date = e["published"].as_str().and_then(|d| d.get(..10));
        let name = date
            .zip(e["title"].as_str())
            .map(|(d, t)| format!("{d}_{author} - {t}.mp3"));
        out.add(
            a["url"].as_str().ok_or(Error::Protocol)?,
            name,
            e["duration"].as_u64().and_then(audio_size),
        );
        if out.full() {
            break;
        }
    }
    if out.items.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}
fn collection(web: &mut Web<'_>, out: &mut List<'_>, id: &str) -> Result<()> {
    let root = get(
        web,
        &format!("https://collector.orf.at/api/frontend/collections/{id}?_o=sound.orf.at"),
    )?;
    let content = &root["payload"]["content"];
    out.title(field(content, &["/title"]));
    for item in rows(&content["items"])
        .filter(|i| i["target"]["isGone"] != true)
        .take(out.options.max_pages)
    {
        let params = &item["target"]["params"];
        let key = params["id"]
            .as_str()
            .map_or_else(|| params["id"].to_string(), str::to_owned);
        let path = match item["target"]["type"].as_str() {
            Some("podcast-episode") => format!(
                "radiothek/api/2.0/episode/{}",
                params["guid"].as_str().ok_or(Error::Protocol)?
            ),
            Some("upload") => format!("radiothek/api/2.0/upload/{key}"),
            Some(kind @ ("broadcast" | "broadcastitem")) => format!(
                "{}/api/json/5.0/{kind}/{key}",
                item["content"]["station"].as_str().ok_or(Error::Protocol)?
            ),
            _ => continue,
        };
        let v = get(web, &format!("{AUDIO}/{path}?_o=sound.orf.at"))?;
        pages::media(out, &v["payload"]);
        if out.full() {
            break;
        }
    }
    Ok(())
}

fn encrypted(web: &mut Web<'_>, out: &mut List<'_>, id: &str) -> Result<()> {
    let mut url = parse("https://api-tvthek.orf.at/api/v4.3/public/episode/encrypted/")?;
    url.path_segments_mut()
        .map_err(|()| Error::InvalidUrl)?
        .pop_if_empty()
        .push(id);
    let v = get(web, url.as_str())?;
    if let (Some(date), Some(t)) = (
        v["date"].as_str().and_then(|d| d.get(..10)),
        v["title"].as_str(),
    ) {
        out.title(Some(&format!("{date} - {t}")));
    }
    pages::media(out, &v);
    Ok(())
}

fn audio_size(ms: u64) -> Option<u64> {
    (ms / 1000).checked_mul(24576)
}

fn radio(web: &mut Web<'_>, out: &mut List<'_>, channel: &str, day: &str, id: &str) -> Result<()> {
    let channel = channel.get(..3).ok_or(Error::InvalidUrl)?;
    let js = body(
        web,
        &parse("https://assets.orf.at/vue-storyserver/radiothek-item-player/js/app.js")?,
    )?;
    let station =
        rx!(r#"["']?([a-z0-9]{3})["']?\s*:\s*\{[^{}]*?["']?loopstream["']?\s*:\s*\{([^}]+)\}"#)
            .captures_iter(&js)
            .find(|c| &c[1] == channel)
            .ok_or(Error::NotFound)?;
    let host = first(rx!(r#"host["']?\s*:\s*["']([a-z0-9.-]+)["']"#), &station[2])
        .ok_or(Error::Protocol)?;
    let stream =
        first(rx!(r#"channel["']?\s*:\s*["']([^"']+)["']"#), &station[2]).ok_or(Error::Protocol)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| Error::Io)?
        .as_millis();
    let v = get(
        web,
        &format!("{AUDIO}/{channel}/api/json/current/broadcast/{id}/{day}?_s={now}"),
    )?;
    if v["message"] == "Broadcast is no longer available" {
        return Err(Error::NotFound);
    }
    let title = ["station", "programTitle", "title"]
        .into_iter()
        .filter_map(|k| v[k].as_str().filter(|s| !s.is_empty()))
        .collect::<Vec<_>>()
        .join(" - ");
    let date = v["startISO"]
        .as_str()
        .and_then(|d| d.get(..10))
        .map_or(day, |s| s);
    out.title(Some(&format!("{date}_{title}")));
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Io)?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    let uid = format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    );
    let count = rows(&v["streams"]).count();
    for (i, s) in rows(&v["streams"]).enumerate() {
        let Some(key) = s["loopStreamId"].as_str() else {
            continue;
        };
        let duration = s["end"]
            .as_u64()
            .and_then(|n| n.checked_sub(s["start"].as_u64()?))
            .ok_or(Error::Protocol)?;
        let offset = s["startOffset"]
            .as_i64()
            .and_then(|n| n.checked_sub(s["endOffset"].as_i64()?))
            .ok_or(Error::Protocol)?;
        let mut url = parse(&format!("https://{host}/"))?;
        url.query_pairs_mut()
            .append_pair("channel", stream)
            .append_pair("shoutcast", "0")
            .append_pair("player", &format!("{channel}_v1"))
            .append_pair("referer", &format!("{channel}.orf.at"))
            .append_pair("_", &now.to_string())
            .append_pair("userid", &uid)
            .append_pair("id", key)
            .append_pair("offset", &offset.to_string())
            .append_pair("offsetende", &duration.to_string());
        let part = if count > 1 {
            format!("_{:0width$}", i + 1, width = count.to_string().len())
        } else {
            String::new()
        };
        out.add(
            url.as_str(),
            Some(format!("{date}_{title}{part}.mp3")),
            audio_size(duration),
        );
        if out.full() {
            break;
        }
    }
    Ok(())
}
