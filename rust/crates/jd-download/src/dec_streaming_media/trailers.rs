use super::{
    Error, HeaderMap, HeaderValue, List, Method, Result, Session, Value, Web, api, data, first,
    get, header, on_domain, parse, request, rows, rx,
};

fn dimensions(size: &Value) -> (Option<u64>, Option<u64>) {
    (size["width"].as_u64(), size["height"].as_u64())
}
pub(super) fn apple(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut html = get(web, out.source)?;
    if let Some(link) = first(
        rx!(r#"Click\s*<a href="(https://[^"]+)">\s*here\s*</a>\s*to load the page manually"#),
        &html,
    ) {
        let target = parse(link)?;
        if !target.host_str().is_some_and(|h| on_domain(h, "apple.com")) {
            return Err(Error::Protocol);
        }
        html = get(web, &target)?;
    }
    out.html_title(&html);
    if let Some(film) = first(rx!(r#"var\s+FilmId\s*=\s*['"]?([0-9]+)"#), &html) {
        let feed = out
            .source
            .join(&format!("/trailers/feeds/data/{film}.json"))
            .map_err(|_| Error::Protocol)?;
        let root = api(web, feed.as_str())?;
        let movie = root["page"]["movie_title"]
            .as_str()
            .map(|s| rx!(r"\s*:\s*").replace_all(s, "-").into_owned());
        for clip in rows(&root["clips"]) {
            out.title(movie.as_deref().or_else(|| clip["title"].as_str()));
            let sizes = clip["versions"]["enus"]["sizes"]
                .as_object()
                .ok_or(Error::Protocol)?;
            if let Some(src) = sizes
                .values()
                .max_by_key(|s| dimensions(s))
                .and_then(|s| s["src"].as_str())
            {
                out.add(src, None, None);
            }
            if out.full() {
                break;
            }
        }
    } else if out.source.path().contains("/movie/") {
        let mut u = out.source.clone();
        u.query_pairs_mut()
            .append_pair("isWebExpV2", "true")
            .append_pair("dataOnly", "true");
        let root = api(web, u.as_str())?;
        let item = root["storePlatformData"]["product-dv"]["results"]
            .as_object()
            .and_then(|r| r.values().next())
            .ok_or(Error::Protocol)?;
        out.title(item["nameSortValue"].as_str());
        for clip in rows(&item["movieClips"]) {
            if let Some(src) = rows(&clip["clipAssets"])
                .max_by_key(|s| dimensions(s))
                .and_then(|s| s["url"].as_str())
            {
                out.add(src, None, None);
            }
        }
    } else {
        let mut content = html;
        if !content.contains(".mov") && content.contains("trailerTitle") {
            let page = out
                .source
                .join("includes/playlists/web.inc")
                .map_err(|_| Error::Protocol)?;
            content = get(web, &page)?;
        }
        for cap in rx!(r#"["']((?:https?://|/)[^"'<>\s]+\.mov)["']"#).captures_iter(&content) {
            out.add(&cap[1], None, None);
        }
        if out.items.is_empty() {
            brightcove(web, out, &content)?;
        }
    }
    Ok(())
}

pub(super) fn brightcove(web: &mut Web<'_>, out: &mut List<'_>, html: &str) -> Result<()> {
    if let Some(raw) = first(rx!(r"var\s+experienceJSON\s*=\s*(\{.*?\})\s*;"), html) {
        let root = data(raw)?;
        let dto = &root["data"]["programmedContent"]["videoPlayer"]["mediaDTO"];
        out.title(dto["displayName"].as_str());
        for item in rows(&dto["renditions"]) {
            if let Some(src) = item["defaultURL"].as_str() {
                out.add(src, None, item["size"].as_u64());
            }
        }
        return Ok(());
    }
    let Some(account) = first(rx!(r#"data-account\s*=\s*["']([0-9]+)"#), html) else {
        return Ok(());
    };
    let video = first(rx!(r#"data-video-id\s*=\s*["']([\w:-]+)"#), html).ok_or(Error::Protocol)?;
    let player = first(rx!(r#"data-player=["']([\w-]+)"#), html).map_or("default", |p| p);
    let mut player_web = Session::new(web.api, Some(out.cancel), |h| h == "players.brightcove.net");
    let script = get(
        &mut player_web,
        &parse(&format!(
            "https://players.brightcove.net/{account}/{player}_default/index.min.js"
        ))?,
    )?;
    let key = first(rx!(r#"policyKey["']?\s*:\s*["']([^"']+)"#), &script).ok_or(Error::Protocol)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT,
        HeaderValue::from_str(&format!("application/json;pk={key}"))
            .map_err(|_| Error::Protocol)?,
    );
    let url = parse(&format!(
        "https://edge.api.brightcove.com/playback/v1/accounts/{account}/videos/{video}"
    ))?;
    let mut playback = Session::new(web.api, Some(out.cancel), |h| {
        h == "edge.api.brightcove.com"
    });
    web.check()?;
    let root = data(&request(&mut playback, &url, Method::Get, &headers)?)?;
    out.title(root["name"].as_str());
    let mut protected = false;
    for source in rows(&root["sources"]) {
        if !source["key_systems"].is_null() || source["drm"] == true {
            protected = true;
            continue;
        }
        if let Some(src) = source["src"].as_str() {
            out.add(src, None, source["size"].as_u64());
        }
    }
    if protected && out.items.is_empty() {
        return Err(Error::Unsupported);
    }
    Ok(())
}
