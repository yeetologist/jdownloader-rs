use super::{
    Error, HashSet, HeaderMap, HeaderValue, List, Result, Value, Web, body, checked, data, decode,
    field, first, get, json, pages, parse, rows, rx,
};

fn api(web: &Web<'_>, path: &str, token: Option<&str>, query: Option<&Value>) -> Result<Value> {
    let mut headers = HeaderMap::new();
    if let Some(t) = token {
        headers.insert(
            "api-auth",
            HeaderValue::from_str(&format!("Bearer {t}")).map_err(|_| Error::Protocol)?,
        );
    }
    let u = parse(&format!("https://api.zdf.de{path}"))?;
    web.check()?;
    let response = if let Some(q) = query {
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("origin", HeaderValue::from_static("https://www.zdf.de"));
        headers.insert(
            "zdf-app-id",
            HeaderValue::from_static("ffw-mt-web-05d9aa4f"),
        );
        web.api.post(&u, &headers, q.to_string(), None)
    } else {
        web.api.get(&u, &headers, None)
    }
    .map_err(|_| Error::Network)?;
    checked(response.status().as_u16())?;
    data(&crate::hostweb::read_text(response)?)
}

fn template(raw: &str) -> Option<&str> {
    first(
        rx!(
            r#""(?:ptmdTemplate|http://zdf.de/rels/streams/ptmd-template)"\s*:\s*"(?:https://api.zdf.de)?(/tmd/[^"]+)""#
        ),
        raw,
    )
}
fn streams(web: &Web<'_>, out: &mut List<'_>, path: &str, token: Option<&str>) -> Result<()> {
    let player = api(
        web,
        &path.replace("{playerId}", "android_native_5"),
        token,
        None,
    )?;
    pages::media(out, &player);
    if !out.full()
        && player["attributes"]["downloadAllowed"]["value"] == true
        && path.contains("{playerId}")
    {
        pages::media(
            out,
            &api(
                web,
                &path.replace("{playerId}", "zdf_pd_download_1"),
                token,
                None,
            )?,
        );
    }
    Ok(())
}
fn document(web: &Web<'_>, out: &mut List<'_>, doc: &str, token: Option<&str>) -> Result<()> {
    let v = api(web, doc, token, None)?;
    out.title(field(&v, &["/title"]));
    let text = v.to_string();
    streams(web, out, template(&text).ok_or(Error::NotFound)?, token)
}
fn series(
    web: &Web<'_>,
    out: &mut List<'_>,
    slug: &str,
    season: &str,
    token: Option<&str>,
) -> Result<()> {
    let mut query = json!({
    "operationName":"seasonByCanonical",
    "variables":{"seasonIndex":0,"episodesPageSize":24,"canonical":slug,"seasonFilterBy":{"idIn":[season]},"episodesSortBy":[{"field":"EPISODE_NUMBER","direction":"ASC"}]},
    "extensions":{"persistedQuery":{"version":1,"sha256Hash":"81237cafa2f0176d351b21bff20cdcb5e5755092a0bd42d7271018c5440a4493"}}
    });
    let mut ids = HashSet::new();
    let mut cursors = HashSet::new();
    for _ in 0..out.options.max_pages {
        let root = api(web, "/graphql", token, Some(&query))?;
        let collection = &root["data"]["smartCollectionByCanonical"];
        out.title(field(collection, &["/title"]));
        let mut next = None;
        for node in rows(&collection["seasons"]["nodes"]) {
            let episodes = &node["episodes"];
            for e in rows(&episodes["nodes"]) {
                let Some(id) = field(e, &["/tracking/piano/video/av_content_id", "/canonical"])
                else {
                    continue;
                };
                if !rx!("^[a-z0-9_-]+$").is_match(id) || !ids.insert(id.to_owned()) {
                    continue;
                }
                document(
                    web,
                    out,
                    &format!("/content/documents/{id}.json?profile=player-3"),
                    token,
                )?;
                if out.full() {
                    return Ok(());
                }
            }
            let info = &episodes["pageInfo"];
            if info["hasNextPage"] == true {
                next = info["endCursor"].as_str();
            }
        }
        let Some(cursor) = next else { break };
        if !cursors.insert(cursor.to_owned()) {
            break;
        }
        query["variables"]["episodesAfter"] = json!(cursor);
    }
    Ok(())
}
pub(super) fn crawl(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let p = out.source.path();
    if out
        .source
        .host_str()
        .is_some_and(|h| h.ends_with("phoenix.de"))
        && let Some(id) = first(rx!(r"-(\d+)\.html"), p)
    {
        return phoenix(web, out, id);
    }
    let html = decode(&body(web, out.source)?)
        .replace(r#"\""#, "\"")
        .replace(r"\/", "/");
    if p.ends_with("/rss.xml") {
        out.title(pages::title(&html));
        for item in rx!(r"<item>(.*?)</item>").captures_iter(&html) {
            if let Some(url) = first(rx!(r#"<enclosure[^>]*url=["']([^"']+)"#), &item[1])
                .or_else(|| first(rx!(r"<guid>(https?://[^<]+)"), &item[1]))
            {
                let name = pages::title(&item[1]).map(|s| format!("{s}.mp4"));
                let size = first(rx!(r#"length=["'](\d+)"#), &item[1]).and_then(|s| s.parse().ok());
                out.add(url, name, size);
            }
            if out.full() {
                break;
            }
        }
        return Ok(());
    }
    let token = first(rx!(r#"apiToken["']?\s*:\s*["']([^"']+)"#), &html);
    if let (Some(slug), Some(season)) = (
        first(rx!(r"^/[\w-]+/([\w-]+)"), p),
        first(rx!(r#""initialSeasonId"\s*:\s*"([^"]+)""#), &html),
    ) {
        return series(web, out, slug, season, token);
    }
    let doc = first(
        rx!(r#""content"\s*:\s*"(?:https://api.zdf.de)?(/content/documents/[^"]+)""#),
        &html,
    )
    .map(str::to_owned)
    .or_else(|| {
        let id = first(rx!(r"/(?:play|video)/[\w-]+/[\w-]+/([\w-]+)"), p)?;
        Some(format!("/content/documents/{id}.json?profile=player-3"))
    });
    if let Some(doc) = doc {
        match document(web, out, &doc, token) {
            Err(Error::NotFound) if template(&html).is_some() => {}
            status => return status,
        }
    }
    out.title(pages::title(&html).or_else(|| first(rx!(r#""title"\s*:\s*"([^"]+)""#), &html)));
    if let Some(path) = template(&html) {
        return streams(web, out, path, token);
    }
    pages::embedded(out, &html);
    Ok(())
}

fn phoenix(web: &mut Web<'_>, out: &mut List<'_>, id: &str) -> Result<()> {
    let base = "https://www.phoenix.de";
    let v = get(web, &format!("{base}/response/id/{id}"))?;
    out.title(field(&v, &["/title"]));
    for item in rows(&v["absaetze"]).take(out.options.max_pages) {
        match item["typ"].as_str() {
            Some("video-youtube") => {
                let id = item["id"].as_str().ok_or(Error::Protocol)?;
                out.add(&format!("https://www.youtube.com/watch?v={id}"), None, None);
            }
            Some("video-smubl") => {
                let id = item["content"]
                    .as_str()
                    .map_or_else(|| item["content"].to_string(), str::to_owned);
                let doc = get(
                    web,
                    &format!(
                        "{base}/php/mediaplayer/data/beitrags_details.php?id={id}&profile=player2"
                    ),
                )?;
                out.title(field(&doc, &["/title"]));
                streams(
                    web,
                    out,
                    template(&doc.to_string()).ok_or(Error::NotFound)?,
                    None,
                )?;
            }
            _ => {}
        }
        if out.full() {
            break;
        }
    }
    Ok(())
}
