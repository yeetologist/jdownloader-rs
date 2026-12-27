use super::{Error, HashSet, List, Result, Web, body, field, first, get, pages, parse, rows, rx};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

pub(super) fn ard(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let url = out.source;
    if let Some(id) = first(rx!(r"(?i)[?&]documentId=(\d+)"), url.as_str()) {
        let v = get(
            web,
            &format!(
                "https://page.ardmediathek.de/page-gateway/mediacollection/{id}?devicetype=pc"
            ),
        )?;
        out.title(Some(id));
        pages::media(out, &v);
        return Ok(());
    }
    if let Some(id) = first(rx!(r"/tv-programm/([a-f0-9]+)"), url.path()) {
        let v = get(
            web,
            &format!("https://programm-api.ard.de/program/api/detail?teaserId={id}"),
        )?;
        let s = field(
            &v,
            &["/teaser/video/webUrl", "/teaser/video/groupingWebUrl"],
        )
        .ok_or(Error::NotFound)?;
        out.title(field(&v, &["/teaser/title"]));
        out.add(s, None, None);
        return Ok(());
    }
    let raw = first(rx!(r"/player/([^/]+)"), url.path())
        .or_else(|| url.path().trim_end_matches('/').rsplit('/').next())
        .ok_or(Error::InvalidUrl)?;
    let decoded = percent_decode_str(raw)
        .decode_utf8()
        .map_err(|_| Error::InvalidUrl)?;
    let id = utf8_percent_encode(&decoded, NON_ALPHANUMERIC);
    let api = "https://api.ardmediathek.de/page-gateway";
    let v = get(
        web,
        &format!("{api}/widgets/ard/asset/{id}?single=true&embedded=false&mcV6=true"),
    )?;
    if v["type"] == "gridlist" {
        out.title(field(&v, &["/title"]));
        for t in rows(&v["teasers"]) {
            let title = t["longTitle"]
                .as_str()
                .ok_or(Error::Protocol)?
                .to_lowercase()
                .replace('ü', "u")
                .replace('ä', "a")
                .replace('ö', "o");
            let slug = rx!("[^a-z0-9]+").replace_all(&title, "-");
            let slug = slug.trim_matches('-');
            let partner = field(t, &["/publicationService/partner"]).ok_or(Error::Protocol)?;
            let video = t["id"].as_str().ok_or(Error::Protocol)?;
            out.add(
                &format!("https://www.ardmediathek.de/video/{slug}/{slug}/{partner}/{video}"),
                None,
                None,
            );
            if out.full() {
                break;
            }
        }
        return Ok(());
    }
    if v.get("widgets").is_some() || v.get("mediaCollection").is_some() {
        pages::media(out, &v);
    } else {
        let item = get(
            web,
            &format!("{api}/pages/ard/item/{id}?embedded=false&mcV6=true"),
        )?;
        if item["widgets"][0]["blockedByFsk"] == true {
            return Err(Error::Restricted);
        }
        pages::media(out, &item);
    }
    Ok(())
}

const ARTE: &str = "https://api.arte.tv/api";
pub(super) fn arte(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let c = rx!(r"^/(?:embeds/)?([a-z]{2})/(?:videos/)?([A-Z0-9-]+)")
        .captures(out.source.path())
        .ok_or(Error::InvalidUrl)?;
    let (lang, id) = (&c[1], &c[2]);
    if id.starts_with("RC-") {
        return seasons(web, out, lang, id);
    }
    let opa = get(web, &format!("{ARTE}/opa/v3/programs/{lang}/{id}"))?;
    if opa["errors"].is_array() && rows(&opa["errors"]).next().is_some() {
        return Err(Error::NotFound);
    }
    let mut available = false;
    for program in rows(&opa["programs"]).take(out.options.max_pages) {
        let v = &program["mainVideo"];
        if program["availability"]["hasVideoStreams"] == false || v["kind"] == "LIVE" {
            continue;
        }
        available = true;
        out.title(field(v, &["/title"]));
        if let Some(api) = field(v, &["/links/videoStreams/web/href"]) {
            if parse(api)?.host_str() != Some("api.arte.tv") {
                return Err(Error::Protocol);
            }
            pages::media(out, &get(web, api)?);
        }
        if out.full() {
            break;
        }
        let language = v["language"].as_str().map_or(lang, |s| s);
        let pid = v["programId"].as_str().map_or(id, |s| s);
        pages::media(
            out,
            &get(web, &format!("{ARTE}/player/v2/config/{language}/{pid}"))?,
        );
        if out.full() {
            break;
        }
    }
    if !available {
        return Err(Error::NotFound);
    }
    Ok(())
}
fn seasons(web: &mut Web<'_>, out: &mut List<'_>, lang: &str, id: &str) -> Result<()> {
    let collection = get(web, &format!("{ARTE}/emac/v3/{lang}/web/collections/{id}/"))?;
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for z in rows(&collection["zones"]) {
        if z["name"] == "collection_subcollection"
            && let Some(s) = z["id"]
                .as_str()
                .and_then(|i| first(rx!("_(RC-[0-9]+)$"), i))
            && seen.insert(s)
        {
            ids.push(s);
        }
    }
    if ids.is_empty() {
        ids.push(id);
    }
    let mut providers = HashSet::new();
    for season in ids.into_iter().take(out.options.max_pages) {
        let root = get(web, &format!("{ARTE}/player/v2/playlist/{lang}/{season}"))?;
        let a = &root["data"]["attributes"];
        out.title(field(a, &["/metadata/title"]).or_else(|| field(&collection, &["/title"])));
        for item in rows(&a["items"]) {
            if let Some(s) = field(item, &["/link/url"])
                && providers.insert(item["providerId"].as_str().map_or(s, |p| p).to_owned())
            {
                out.add(s, None, None);
            }
            if out.full() {
                return Ok(());
            }
        }
    }
    Ok(())
}
pub(super) fn kika(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let slug = first(rx!(r"videos/(?:filme/)?([a-z0-9-]+)/?$"), out.source.path())
        .ok_or(Error::NotFound)?;
    let api = format!("https://www.kika.de/_next-api/proxy/v1/videos/{slug}");
    let meta = get(web, &api)?;
    let html = body(web, out.source)?;
    if let Some(t) = pages::title(&html).or_else(|| field(&meta, &["/title"])) {
        out.title(Some(
            &rx!(r"(?i)\s*\(Hörfassung\)\s*|\s*\| KiKA|^\s*Filme:\s*").replace_all(t, ""),
        ));
    }
    let assets = get(web, &format!("{api}/assets"))?;
    if let Some(vtt) = assets["webvttUrl"].as_str() {
        out.add(vtt, out.title.as_ref().map(|s| format!("{s}.vtt")), None);
    }
    let external = meta["externalId"]
        .as_str()
        .and_then(|s| first(rx!("([a-f0-9]{8}-[a-f0-9-]+)"), s));
    for asset in rows(&assets["assets"]) {
        if asset["type"] != "progressive" {
            continue;
        }
        let name = asset["fileName"].as_str().map(|n| {
            if let Some(title) = &out.title
                && external.is_some_and(|id| n.contains(id))
            {
                let height = asset["frameHeight"]
                    .as_u64()
                    .map_or_else(String::new, |h| format!("-{h}p"));
                format!("{title}{height}.mp4")
            } else {
                n.to_owned()
            }
        });
        out.add(
            asset["url"].as_str().ok_or(Error::Protocol)?,
            name,
            asset["fileSize"].as_u64(),
        );
        if out.full() {
            break;
        }
    }
    Ok(())
}
