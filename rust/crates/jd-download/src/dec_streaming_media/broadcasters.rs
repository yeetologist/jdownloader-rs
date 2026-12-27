use super::{
    Error, HashSet, HeaderValue, List, Method, Result, Value, Web, api, data, decode, first, get,
    header, leaf, on_domain, parse, parse_http_url, request, rows, rx, site_host, trailers,
};

mod rai;
pub(super) use rai::crawl as rai;

pub(super) fn bbc(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let html = get(web, out.source)?;
    if html.contains("This programme is not currently available on BBC iPlayer") {
        return Err(Error::NotFound);
    }
    out.html_title(&html);
    if out.source.path().contains("/av-embeds/") {
        out.title(first(rx!(r#"title:\s*"([^"]+)""#), &html));
        if let Some(pid) = first(rx!(r#"versionID:\s*"([a-z0-9]+)""#), &html) {
            bbc_video(out, pid);
            return Ok(());
        }
    }
    if let Some(raw) = first(
        rx!(r#"<script[^>]*id="__NEXT_DATA__"[^>]*>(.*?)</script>"#),
        &html,
    ) && let Ok(root) = data(raw)
    {
        sounds(out, &root);
    }

    let body = decode(&html).replace("&quot;", "\"").replace("\\\"", "\"");
    let ids = rx!(
        r#"["'](?:vpid|versionPid|versionId|video)["']\s*:\s*["']([a-z][a-z0-9]{7})["']|["'](?:versions|items)["']\s*:\s*\[\s*\{[^{}]*?["']id["']\s*:\s*["']([a-z][a-z0-9]{7})["']"#
    );
    for cap in ids.captures_iter(&body) {
        if let Some(pid) = cap.get(1).or_else(|| cap.get(2)) {
            bbc_video(out, pid.as_str());
        }
        if out.full() {
            return Ok(());
        }
    }
    if out.items.is_empty()
        && let Some(pid) = first(rx!(r"^/programmes/([a-z0-9]+)/?$"), out.source.path())
    {
        let root = api(
            web,
            &format!("https://www.bbc.co.uk/programmes/{pid}/playlist.json"),
        )?;
        for version in rows(&root["allAvailableVersions"]) {
            let config = &version["smpConfig"];
            out.title(config["title"].as_str());
            for item in rows(&config["items"]) {
                if matches!(item["kind"].as_str(), Some("programme" | "radioProgramme"))
                    && let Some(vpid) = item["vpid"].as_str()
                {
                    bbc_video(out, vpid);
                }
            }
        }
        if out.items.is_empty()
            && let Some(cover) = root["holdingImage"].as_str()
        {
            out.add(cover, None, None);
        }
        if out.items.is_empty() {
            return Err(Error::NotFound);
        }
    }
    if out.items.is_empty() {
        for path in rx!(r"/iplayer/episode/[a-z0-9]+").find_iter(&body) {
            if !out.source.path().starts_with(path.as_str()) {
                out.add(path.as_str(), None, None);
            }
        }
    }
    if out.items.is_empty() {
        trailers::brightcove(web, out, &html)?;
    }
    Ok(())
}
fn sounds(out: &mut List<'_>, node: &Value) {
    if out.full() {
        return;
    }
    if node["type"] == "playable_item" {
        if let Some(pid) = node["id"]
            .as_str()
            .filter(|s| rx!(r"^[a-z][a-z0-9]{7}$").is_match(s))
        {
            let size = node["download"]["quality_variants"]
                .as_object()
                .into_iter()
                .flat_map(serde_json::Map::values)
                .filter_map(|v| v["file_size"].as_u64())
                .max();
            let date = node["release"]["date"]
                .as_str()
                .and_then(|d| d.get(..10))
                .map_or_else(String::new, |d| format!("{d}_"));
            let name = node["titles"]["entity_title"]
                .as_str()
                .map(|t| format!("{date}bbc_{t}.mp4"));
            out.add(&format!("https://bbc.iplayer/video/{pid}"), name, size);
        }
    } else if let Some(obj) = node.as_object() {
        for v in obj.values() {
            sounds(out, v);
        }
    } else {
        for v in rows(node) {
            sounds(out, v);
        }
    }
}
fn bbc_video(out: &mut List<'_>, pid: &str) {
    if rx!(r"^[a-z][a-z0-9]{7}$").is_match(pid) {
        out.add(
            &format!("https://bbc.iplayer/video/{pid}"),
            Some(format!("{pid}.mp4")),
            None,
        );
    }
}
pub(super) fn iplayer(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let pid = leaf(out.source)?;
    let selector = |set: &str| {
        format!(
            "https://open.live.bbc.co.uk/mediaselector/6/select/version/2.0/mediaset/{set}/vpid/{pid}/format/json"
        )
    };
    let page = web.page(Method::Get, &parse(&selector("iptv-all"))?)?;
    let root = match page.status {
        404 if rx!("selectionunavailable").is_match(&page.body) => api(web, &selector("pc"))?,
        404 | 410 => return Err(Error::NotFound),
        403 | 451 => return Err(Error::Restricted),
        200 => data(&page.body)?,
        _ => return Err(Error::Protocol),
    };
    if matches!(root["result"].as_str(), Some("geolocation" | "notukerror")) {
        return Err(Error::Restricted);
    }
    out.title(Some(pid));
    for media in rows(&root["media"]) {
        for c in rows(&media["connection"]) {
            let Some(src) = c["href"].as_str() else {
                continue;
            };
            if media["kind"] == "captions" {
                out.add(src, Some(format!("{pid}.ttml")), None);
            } else if c["transferFormat"] == "hls"
                && c["protocol"] != "http"
                && src.starts_with("https://")
            {
                out.add(src, Some(format!("{pid}.mp4")), None);
            }
        }
    }
    Ok(())
}

pub(super) fn swiss(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let html = get(web, out.source)?;
    out.html_title(&html);
    let mut seen = HashSet::new();
    let body = format!("{} {}", decode(&html), out.source);
    for urn in rx!(r"urn:(?:srf|rts|rsi|rtr|swi):(?:audio|video):[a-f0-9-]+")
        .find_iter(&body)
        .map(|m| m.as_str())
        .filter(|s| seen.insert(*s))
        .take(out.options.max_pages)
    {
        let root = api(
            web,
            &format!(
                "https://il.srgssr.ch/integrationlayer/2.0/mediaComposition/byUrn/{urn}.json?onlyChapters=false&vector=portalplay"
            ),
        )?;
        for chapter in rows(&root["chapterList"]) {
            if chapter["blockReason"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
            {
                return Err(Error::Restricted);
            }
            if chapter["drm"] == true {
                return Err(Error::Unsupported);
            }
            if let (Some(date), Some(vendor), Some(name)) = (
                chapter["date"].as_str().and_then(|s| s.get(..10)),
                chapter["vendor"].as_str(),
                chapter["title"].as_str(),
            ) {
                out.title(Some(&format!("{date}_{vendor}_{name}")));
            } else {
                out.title(chapter["title"].as_str());
            }
            for key in ["podcastSdUrl", "podcastHdUrl"] {
                if let Some(src) = chapter[key].as_str() {
                    out.add(src, None, None);
                }
            }
            for resource in rows(&chapter["resourceList"]) {
                if let Some(src) = resource["url"].as_str()
                    && matches!(
                        resource["protocol"].as_str(),
                        Some("HLS" | "HTTP" | "HTTPS")
                    )
                {
                    out.add(src, None, None);
                }
            }
            if let Some(src) = chapter["imageUrl"].as_str() {
                out.add(src, None, None);
            }
            if out.full() {
                return Ok(());
            }
        }
    }
    if seen.is_empty() {
        for raw in rx!(r#"<script[^>]*type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
            .captures_iter(&html)
        {
            if let Ok(root) = data(&raw[1])
                && let Some(src) = root["video"]["contentUrl"]
                    .as_str()
                    .or_else(|| root["contentUrl"].as_str())
            {
                out.title(root["name"].as_str());
                if let Some(thumb) = root["thumbnailUrl"].as_str() {
                    out.add(thumb, None, None);
                }
                out.add(src, None, None);
            }
        }
    }
    Ok(())
}

pub(super) fn rtbf(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let html = get(web, out.source)?;
    if html.contains("Ce contenu n'est plus disponible")
        || web.last_url().is_some_and(|u| u.path() == "/auvio/")
    {
        return Err(Error::NotFound);
    }
    if html.contains("visible uniquement en Belgique") {
        return Err(Error::Restricted);
    }
    out.html_title(&html);
    let category = rx!(r"categorie/|/archives");
    if category.is_match(out.source.path()) {
        for link in rx!(r#"https?://(?:www\.)?rtbf\.be/auvio/[^"']+?\?id=[0-9]+"#).find_iter(&html)
        {
            if !category.is_match(link.as_str()) {
                out.add(link.as_str(), None, None);
            }
        }
        return Ok(());
    }
    let fid = first(rx!(r"/embed/media\?id=([0-9]+)"), &html)
        .or_else(|| first(rx!(r"([0-9]+)$"), out.source.as_str()))
        .ok_or(Error::NotFound)?;
    let page = out
        .source
        .join(&format!("/auvio/embed/media?id={fid}&autoplay=1"))
        .map_err(|_| Error::Protocol)?;
    let embed = get(web, &page)?;
    if embed.contains("visible uniquement en Belgique") {
        return Err(Error::Restricted);
    }
    let raw = first(rx!(r#"data-(?:video|media)="([^"]+)""#), &embed)
        .or_else(|| first(rx!("data-(?:video|media)='([^']+)'"), &embed))
        .ok_or(Error::Protocol)?;
    let root = data(&decode(raw).replace("&quot;", "\""))?;
    if root["drm"] == true {
        return Err(Error::Unsupported);
    }
    if let Some(t) = root["title"].as_str() {
        let title = root["subtitle"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map_or_else(|| t.to_owned(), |s| format!("{t}-{s}"));
        out.title(Some(&title));
    }
    if let Some(timestamp) = root["liveFrom"]
        .as_i64()
        .or_else(|| root["liveFrom"].as_str()?.parse().ok())
        && let Some(date) = chrono::DateTime::from_timestamp(timestamp, 0)
        && let Some(title) = &out.title
    {
        out.title(Some(&format!("{}_{title}", date.format("%d-%m-%Y"))));
    }
    for key in ["mobile", "web", "high", "urlHls"] {
        let Some(src) = root[key].as_str().or_else(|| root["sources"][key].as_str()) else {
            continue;
        };
        if key == "urlHls" {
            out.add(src, None, None);
        } else if let Some(height) = first(rx!(r"([0-9]+)p\.mp4"), src) {
            out.add(
                src,
                out.title
                    .as_ref()
                    .map(|t| format!("{t}_http_{height}p.mp4")),
                None,
            );
        }
    }
    Ok(())
}

pub(super) fn france(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    if site_host(out.source) == Some("zouzous.fr")
        && let Some(fid) = first(rx!(r"^/videos/([0-9]+)$"), out.source.path())
    {
        return legacy(web, out, fid, "Zouzous_web");
    }
    if site_host(out.source) == Some("pluzz.francetv.fr")
        && let Some(fid) = first(rx!(r"^/videos/[\w-]+,([0-9]+)\.html$"), out.source.path())
    {
        return legacy(web, out, fid, "Pluzz");
    }
    let html = get(web, out.source)?.replace("\\\"", "\"");
    out.html_title(&html);
    for cap in rx!(r#"<iframe[^>]*data-src=["']([^"']+)"#).captures_iter(&html) {
        out.add(&cap[1], None, None);
    }
    if !out.items.is_empty() {
        return Ok(());
    }
    if let Some(fid) = first(
        rx!(r#""(?:video_factory_id|playerReplayId)"\s*:\s*"([a-f0-9-]+)""#),
        &html,
    ) {
        let mut headers = crate::crawl::referer_headers(out.source);
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://www.france.tv"),
        );
        let url = parse(&format!(
            "https://k7.ftven.fr/videos/{fid}?country_code=FR&domain=www.france.tv&device_type=mobile&browser=safari&video_product_id=7051124&capabilities=drm2"
        ))?;
        let root = data(&request(web, &url, Method::Get, &headers)?)?;
        return if root["code"] == 2009 {
            Err(Error::Restricted)
        } else {
            Err(Error::Unsupported)
        };
    }
    let mut seen = HashSet::new();
    let patterns = rx!(
        r#"(?:data-main-video=|videoId["']?\s*:\s*)["']([a-z0-9_-]+)|(?:videos\.francetv\.fr/video/)?((?:NI_)?[0-9]+@[a-z0-9_-]+)|(?:data-id|figure id)=["']([a-f0-9-]{36})"#
    );
    for fid in patterns
        .captures_iter(&html)
        .filter_map(|c| c.iter().skip(1).flatten().next().map(|m| m.as_str()))
        .filter(|s| seen.insert(*s))
        .take(out.options.max_pages)
    {
        let (key, catalogue) = match fid.split_once('@') {
            Some(pair) => pair,
            None => (fid, "null"),
        };
        legacy(web, out, key, catalogue)?;
        if out.full() {
            break;
        }
    }
    if seen.is_empty() {
        trailers::brightcove(web, out, &html)?;
    }
    Ok(())
}
fn legacy(web: &mut Web<'_>, out: &mut List<'_>, key: &str, catalogue: &str) -> Result<()> {
    let root = api(
        web,
        &format!(
            "https://k7.ftven.fr/videos/{key}?country_code=FR&catalogue={catalogue}&device_type=desktop&browser=chrome"
        ),
    )?;
    match root["code"].as_u64() {
        Some(2009) => return Err(Error::Restricted),
        Some(2015 | 2017) => return Err(Error::Unsupported),
        _ => {}
    }
    out.title(root["meta"]["title"].as_str());
    if root["video"]["drm"] == true {
        return Err(Error::Unsupported);
    }
    if let Some(src) = root["video"]["url"].as_str() {
        out.add(src, None, None);
    }
    Ok(())
}
