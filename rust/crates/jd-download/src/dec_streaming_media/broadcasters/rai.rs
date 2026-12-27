use super::{
    Error, List, Result, Value, Web, api, data, first, get, on_domain, parse_http_url, rows, rx,
    trailers,
};
pub(in crate::dec_streaming_media) fn crawl(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let url = out.source;
    if let Some(day) = first(rx!(r"day=([0-9]{4}-[0-9]{2}-[0-9]{2})"), url.as_str()) {
        return schedule(web, out, day);
    }
    if rx!(r"^/relinker/relinkerServlet\.htm$").is_match(url.path()) {
        return relinker(web, out, url.as_str());
    }
    let html = get(web, url)?;
    if rx!(r"\.json$").is_match(url.path()) {
        return video(web, out, &data(&html)?);
    }
    out.html_title(&html);
    if let Some(show) = first(rx!(r"^/programmi/([^/]+)"), url.path()) {
        let block =
            first(rx!(r#"block="(PublishingBlock-[a-f0-9-]+)"#), &html).ok_or(Error::Protocol)?;
        let set = first(
            rx!(r#"(?:set=|"id"\s*:\s*)"(ContentSet-[a-f0-9-]+)"#),
            &html,
        )
        .ok_or(Error::Protocol)?;
        let page = url
            .join(&format!("/programmi/{show}/{block}/{set}/episodes.json"))
            .map_err(|_| Error::Protocol)?;
        let root = api(web, page.as_str())?;
        for card in rows(&root["seasons"])
            .flat_map(|s| rows(&s["episodes"]))
            .flat_map(|e| rows(&e["cards"]))
        {
            if card["is_live"] != true
                && card["type"]
                    .as_str()
                    .is_some_and(|t| t.eq_ignore_ascii_case("RaiPlay Video Item"))
                && let Some(link) = card["weblink"].as_str()
            {
                out.add(link, None, None);
                if out.full() {
                    break;
                }
            }
        }
        return Ok(());
    }
    if let Some(src) = first(rx!(r#"var\s+videoURL\s*=\s*"([^"]+)""#), &html) {
        return relinker(web, out, src);
    }
    let path = url.path().replace(".html", ".json");
    if let Some(link) = first(rx!(r#"data-video-json="(/[^"]+\.json)"#), &html)
        .or_else(|| (rx!(r"\.json$").is_match(&path) && html.contains(&path)).then_some(&path))
    {
        let page = url.join(link).map_err(|_| Error::Protocol)?;
        let root = api(web, page.as_str())?;
        return video(web, out, &root);
    }
    trailers::brightcove(web, out, &html)
}
fn schedule(web: &mut Web<'_>, out: &mut List<'_>, day: &str) -> Result<()> {
    let ch = first(rx!(r"ch=([0-9]+)"), out.source.as_str()).map_or("1", |s| s);
    let root = api(
        web,
        &format!(
            "https://www.rai.it/dl/palinsesti/Page-e120a813-1b92-4057-a214-15943d95aa68-json.html?canale=Rai{ch}&giorno={day}"
        ),
    )?;
    out.title(Some(&day.replace('-', "_")));
    let date = day.split('-').rev().collect::<Vec<_>>().join("-");
    let key = format!("Rai {ch}");
    let entry = rows(&root[&key])
        .find(|e| e["giorno"] == date)
        .ok_or(Error::NotFound)?;
    for item in rows(&entry["palinsesto"]).flat_map(|p| rows(&p["programmi"])) {
        if item["hasVideo"] == true
            && let Some(path) = item["webLink"].as_str().filter(|s| s.starts_with('/'))
        {
            if let Some((_, tail)) = path.split_once("raiplay/video/") {
                out.add(&format!("https://www.raiplay.it/video/{tail}"), None, None);
            } else {
                out.add(&format!("https://www.rai.it{path}"), None, None);
            }
            if out.full() {
                break;
            }
        }
    }
    Ok(())
}
fn video(web: &mut Web<'_>, out: &mut List<'_>, root: &Value) -> Result<()> {
    out.title(root["name"].as_str());
    let src = root["video"]["content_url"]
        .as_str()
        .or_else(|| root["audio"]["url"].as_str())
        .ok_or(Error::NotFound)?;
    relinker(web, out, src)
}
fn relinker(web: &mut Web<'_>, out: &mut List<'_>, raw: &str) -> Result<()> {
    let mut u = parse_http_url(raw, Some(out.source)).ok_or(Error::Protocol)?;
    if !rx!(r"/relinkerServlet\.htm$").is_match(u.path()) {
        out.add(u.as_str(), None, None);
        return Ok(());
    }
    let cont = u
        .query_pairs()
        .find(|(k, _)| k == "cont")
        .ok_or(Error::Protocol)?
        .1
        .into_owned();
    if !u.host_str().is_some_and(|h| {
        on_domain(h, "rai.it") || on_domain(h, "rai.tv") || on_domain(h, "raiplay.it")
    }) {
        return Err(Error::Protocol);
    }
    u.set_scheme("https").map_err(|()| Error::Protocol)?;
    u.set_query(None);
    u.query_pairs_mut()
        .append_pair("cont", &cont)
        .append_pair("output", "56");
    let xml = get(web, &u)?;
    if xml.contains("video_no_available.mp4") {
        return Err(Error::Restricted);
    }
    let src = first(
        rx!(r#"<url type="content"><!\[CDATA\[(https?://[^\]]+)\]\]>"#),
        &xml,
    )
    .ok_or(Error::Protocol)?;
    out.add(src, None, None);
    Ok(())
}
