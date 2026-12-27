use super::{
    Error, HashSet, List, Page, Result, Value, Web, data, decode, first, get, json, og, param,
    parse, parse_http_url, post, rows, rx, site_host, state,
};
use crate::crawl::extract_href_urls;

pub(super) fn bato(p: &Page, out: &mut List<'_>) -> Result<()> {
    let path = p.url.path();
    let s = &p.body;
    if path.starts_with("/series/") {
        out.matches(
            s,
            rx!(r#"<a[^>]+class\s*=\s*"[^"]*chapt[^"]*"[^>]+href\s*=\s*"([^"]*/chapter/[^"]+)""#),
        );
        return Ok(());
    }
    if path.starts_with("/chapter/") {
        let raw = first(
            rx!(r"(?s)const (?:imgHttpLis|imgHttps)\s*=\s*(\[.*?\])\s*;"),
            s,
        )
        .ok_or(Error::Protocol)?;
        let images = data(raw)?;
        let chapter = og(s).unwrap_or(path);
        let series = first(rx!(r#"<a href="/series/\d+">([^<]+)"#), s);
        let mut name = chapter.to_owned();
        if let (Some(t), Some(n)) = (series, first(rx!(r"Chapter\s*(\d+)"), chapter)) {
            name = format!("{t} - Chapter {n}");
            if name != chapter {
                name.push_str(": ");
                name.push_str(chapter);
            }
        }
        out.title(Some(&name));
        let width = rows(&images).count().to_string().len();
        for (i, v) in rows(&images).enumerate() {
            if let Some(url) = v.as_str() {
                let ext = extension(url).unwrap_or("jpg");
                out.add(url, Some(&format!("{name} - Page {i:0width$}.{ext}")));
            }
        }
        return Ok(());
    }
    for c in rx!(r#"props="([^"]+)""#).captures_iter(s) {
        let Some(props) = c.get(1).and_then(|m| state(&attribute(m.as_str()))) else {
            continue;
        };
        let Some(files) = props.pointer("/imageFiles/1") else {
            continue;
        };
        let images = if let Some(raw) = files.as_str() {
            data(&attribute(raw))?
        } else {
            files.clone()
        };
        out.title(Some(
            og(s)
                .unwrap_or(path)
                .trim_end_matches(" - Read Free Manga Online at Bato"),
        ));
        let width = rows(&images).count().to_string().len();
        for (i, v) in rows(&images).enumerate() {
            let url = v[1].as_str().ok_or(Error::Protocol)?;
            let leaf = url
                .split('?')
                .next()
                .and_then(|p| p.rsplit('/').next())
                .ok_or(Error::Protocol)?;
            out.add(url, Some(&format!("{:0width$}_{leaf}", i + 1)));
        }
        return Ok(());
    }
    let album = first(rx!(r"^/title/(\d+)-"), path).ok_or(Error::Protocol)?;
    for u in extract_href_urls(s, &p.url) {
        if u.path().starts_with(&format!("/title/{album}-"))
            && u.path().contains("ch_")
            && site_host(&u) == Some("bato.to")
        {
            out.add(u.as_str(), None);
        }
    }
    Ok(())
}
fn extension(url: &str) -> Option<&str> {
    url.split('?')
        .next()?
        .rsplit('/')
        .next()?
        .rsplit_once('.')
        .map(|(_, e)| e)
}
fn blog_post(out: &mut List<'_>, v: &Value) -> Result<()> {
    let username = v["blogName"]
        .as_str()
        .ok_or(Error::Protocol)?
        .to_lowercase();
    let id = v["id"].to_string();
    let id = id.trim_matches('"');
    let start = out.items.len();
    for item in rows(&v["mediaRepresentation"]["items"]) {
        let Some(url) = item["original"]["url"].as_str() else {
            continue;
        };
        let index = out.items.len() - start + 1;
        let suffix = if index > 1 {
            format!("_{index}")
        } else {
            String::new()
        };
        let name = first(rx!(r"/uploads/(?:photos|videos)/(\d{4}/\d{2})/"), url).map(|date| {
            format!(
                "{username}_{}_{id}{suffix}.{}",
                date.replace('/', "_"),
                extension(url).unwrap_or("jpg")
            )
        });
        let before = out.items.len();
        out.add(url, name.as_deref());
        if let Some(item) = out.items.get_mut(before)
            && rx!(r"^[a-z0-9_-]+$").is_match(&username)
        {
            item.referer = parse_http_url(&format!("https://{username}.bdsmlr.com/"), None);
        }
    }
    if start == out.items.len()
        && let Some(url) = v["content"]["url"].as_str()
    {
        out.add(url, None);
    }
    Ok(())
}
pub(super) fn blog(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let path = out.source.path();
    if path.starts_with("/uploads/") {
        out.add(out.source.as_str(), None);
        return Ok(());
    }
    let base = "https://api-prod.bdsmlr.com/v2/api";
    if let Some(id) = first(rx!(r"/post/(\d+)"), path) {
        let number = id.parse::<u64>().map_err(|_| Error::InvalidUrl)?;
        let v = post(
            web,
            &format!("{base}/get-post-detail"),
            &json!({"post_id":number}),
        )?;
        let p = &v["post"];
        let user = p["blogName"]
            .as_str()
            .ok_or(Error::NotFound)?
            .to_lowercase();
        out.title(Some(&format!("{user}_{id}")));
        return blog_post(out, p);
    }
    if path.starts_with("/search/") {
        return Err(Error::AccountRequired);
    }
    let name = path
        .strip_prefix("/blog/")
        .or_else(|| out.source.host_str()?.strip_suffix(".bdsmlr.com"))
        .ok_or(Error::InvalidUrl)?;
    let info = post(
        web,
        &format!("{base}/blog-tag-affinity"),
        &json!({"blog_name":name}),
    )?;
    let id = &info["blogId"];
    if id.is_null() {
        return Err(Error::NotFound);
    }
    out.title(info["blogName"].as_str());
    let activity =
        param(out.source, "activity").unwrap_or_else(|| "post,reblog,like,comment".into());
    let kinds = activity.split(',').collect::<Vec<_>>();
    let mut page = json!({"page_size":15});
    let mut seen = HashSet::new();
    for _ in 0..out.options.max_pages {
        let request = json!({"blog_id":id,"sort_field":1,"order":2,"post_types":[1,2,3,4,5,6,7],"activity_kinds":kinds,"page":page,"page_size":15});
        let response = post(web, &format!("{base}/list-blog-activity"), &request)?;
        let items = response["timelineItems"]
            .as_array()
            .ok_or(Error::Protocol)?;
        for item in items {
            if out.full() {
                return Ok(());
            }
            if item["post"].is_object() {
                blog_post(out, &item["post"])?;
            }
        }
        let Some(token) = response["page"]["nextPageToken"].as_str() else {
            break;
        };
        if out.full() || items.is_empty() || token.is_empty() || !seen.insert(token.to_owned()) {
            break;
        }
        page["page_token"] = json!(token);
    }
    Ok(())
}
fn guest(out: &List<'_>) -> Result<()> {
    if out.items.is_empty() {
        Err(Error::AccountRequired)
    } else {
        Ok(())
    }
}
pub(super) fn bang(p: &Page, out: &mut List<'_>) -> Result<()> {
    let s = &p.body;
    out.title(og(s).or_else(|| p.url.path().rsplit('/').next()));
    if p.url.path().starts_with("/dvd/") {
        for url in extract_href_urls(s, &p.url) {
            if site_host(&url) == Some("bang.com") && url.path().starts_with("/video/") {
                out.add(url.as_str(), None);
            }
        }
        return guest(out);
    }
    if let Some(raw) = first(rx!(r#"data-shoot="(\{[^"]+)"#), s) {
        let v = data(&attribute(raw))?;
        out.title(
            first(rx!(r#"class="(?:vdo-hdd1|desTxt-hed)">([^<]+)"#), s)
                .or_else(|| v["title"].as_str()),
        );
        if let Some(url) = v["trailer"].as_str() {
            out.add(url, None);
        }
    }
    for c in
        rx!(r#"(?s)<script[^>]*type="application/ld\+json"[^>]*>(.*?)</script>"#).captures_iter(s)
    {
        let Some(v) = c.get(1).and_then(|v| state(v.as_str())) else {
            continue;
        };
        for video in std::iter::once(&v)
            .chain(rows(&v))
            .chain(rows(&v["@graph"]))
        {
            if video["@type"] != "VideoObject" {
                continue;
            }
            out.title(video["name"].as_str());
            if let Some(url) = video["contentUrl"].as_str() {
                out.add(url, None);
            }
            if let Some(url) = video["thumbnailUrl"].as_str() {
                out.add(&rx!(r"\?p=\d+p$").replace_all(url, ""), None);
            }
        }
    }
    if let Some(raw) = first(rx!(r#"data-videoplayer-video-value="([^"]+)"#), s) {
        let v = data(&attribute(raw))?;
        for file in rows(&v["files"]) {
            if let Some(url) = file["url"].as_str() {
                let name = url
                    .split('?')
                    .next()
                    .and_then(|u| u.rsplit('/').next())
                    .unwrap_or_default();
                out.sized(url, name, file["fileSize"].as_u64());
            }
        }
        if let Some(img) = v["dvd"]["img"].as_str() {
            out.add(img, None);
        }
    }
    out.matches(s, rx!(r#""(https?://photos\.[^/]+/[^"]*\.zip[^"]*)""#));
    guest(out)
}
pub(super) fn empire(web: &mut Web<'_>, out: &mut List<'_>) -> Result<()> {
    let mut scene = String::new();
    let id = if out.source.path().starts_with("/gw/player/") {
        param(out.source, "item_id").ok_or(Error::InvalidUrl)?
    } else {
        scene = get(web, out.source)?.body;
        first(rx!(r"item:\s*'?(\d+)"), &scene)
            .ok_or(Error::NotFound)?
            .to_owned()
    };
    let n = id.parse::<u64>().map_err(|_| Error::InvalidUrl)?;
    let player = get(
        web,
        &parse(&format!(
            "https://www.adultempire.com/gw/player/?type=trailer&item_id={n}"
        ))?,
    )?;
    if let Some(thumb) = first(rx!(r#""thumbnailUrl"\s*:\s*"([^"]+)""#), &player.body) {
        out.add(&thumb.replace("\\/", "/"), None);
    }
    let mut request = json!({"encrypted_customer_id":null,"forcehd":false,"initiate_tracking":false,"item_id":n,"signature":null,"stream_type":"trailer","timestamp":null});
    let v = post(web, "https://player.digiflix.video/verify", &request)?;
    let item = &v["item_detail"];
    out.title(item["title"].as_str());
    for key in ["poster", "back_cover", "front_cover"] {
        if let Some(url) = item[key].as_str().filter(|s| !s.contains("/nophoto_")) {
            out.add(url, None);
        }
    }
    if let Some(url) = v["playlist_url"].as_str() {
        out.add(url, None);
    }
    if let Some(url) = first(rx!(r#""contentUrl"\s*:\s*"([^"]+)""#), &player.body) {
        let name = out
            .title
            .as_ref()
            .map(|t| format!("{t} - trailer_http.mp4"));
        out.add(&url.replace("\\/", "/"), name.as_deref());
    }
    request["stream_type"] = json!("preview");
    for (i, c) in rx!(r"ShowMoreScreens2017\((\d+),(\d+),(\d+),(\d+), '")
        .captures_iter(&scene)
        .take(out.options.max_pages)
        .enumerate()
    {
        if out.full() {
            break;
        }
        let field = |n| c.get(n).map(|v| v.as_str()).ok_or(Error::Protocol);
        let (item, start, end, id) = (field(1)?, field(2)?, field(3)?, field(4)?);
        screenshots(
            web,
            out,
            &scene,
            &format!("item={item}&start={start}&end={end}&sceneID={id}"),
            id,
            i + 1,
        )?;
        if !out.full() && scene.contains(&format!("data-video=\"scenePreview_{id}")) {
            request["scene_id"] = json!(id.parse::<u64>().map_err(|_| Error::Protocol)?);
            let v = post(web, "https://player.digiflix.video/verify", &request)?;
            if let Some(url) = v["playlist_url"].as_str() {
                out.add(url, None);
            }
        }
    }
    guest(out)
}

fn attribute(raw: &str) -> String {
    decode(raw).replace("&quot;", "\"")
}

fn screenshots(
    web: &mut Web<'_>,
    out: &mut List<'_>,
    scene: &str,
    query: &str,
    id: &str,
    number: usize,
) -> Result<()> {
    let mut files = Vec::new();
    for c in rx!(r#"scene_id='(\d+)'><img src="(.*?)class="fancy screen""#).captures_iter(scene) {
        if c.get(1).is_some_and(|v| v.as_str() == id)
            && let Some(url) = c
                .get(2)
                .and_then(|b| first(rx!(r#"href="(https://[^"]+)""#), b.as_str()))
        {
            files.push(url);
        }
    }
    if files.is_empty() {
        return Ok(());
    }
    let url = parse(&format!(
        "https://www.adultempire.com/Item/LoadSceneScreenshots?{query}"
    ))?;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "x-requested-with",
        http::HeaderValue::from_static("XMLHttpRequest"),
    );
    let p = super::checked(web.page_with_headers(super::Method::Get, &url, &headers)?)?;
    files.extend(
        rx!(r#"a rel="(?:scenescreenshots|morescreenshots)"\s*href="(https?://[^"]+)""#)
            .captures_iter(&p.body)
            .filter_map(|c| c.get(1).map(|m| m.as_str())),
    );
    let width = files.len().to_string().len();
    for (i, file) in files.into_iter().enumerate() {
        let name = out
            .title
            .as_ref()
            .zip(extension(file))
            .map(|(title, ext)| format!("{title} - Scene {number}_{:0width$}.{ext}", i + 1));
        out.add(file, name.as_deref());
    }
    Ok(())
}
