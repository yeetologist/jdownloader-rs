use super::{
    Error, Item, Link, Method, Page, Value, Web, decode, first,
    pages::{absent, attr, get, parse, progressive, remote, validate},
    rx,
};
use scraper::Html;

fn json(raw: &str) -> Result<Value, Error> {
    serde_json::from_str(raw).map_err(|_| Error::Invalid)
}
fn embedded(raw: &str) -> Option<Value> {
    let decoded: String = serde_json::from_str(raw).ok()?;
    json(&decoded).ok()
}

pub(super) fn pixiv(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let id = &link.id;
    let novel = link.url.path() == "/novel/show.php";
    let meta = link.url.path().ends_with("/ugoira_meta");
    let url = if novel {
        parse(&format!("https://www.pixiv.net/ajax/novel/{id}?lang=en"))?
    } else if meta {
        link.url.clone()
    } else {
        parse(&format!("https://www.pixiv.net/ajax/illust/{id}"))?
    };
    let page = get(web, &url)?;
    let data = json(&page.body)?;
    if data["error"] == true {
        return Err(
            if rx!(r"login|log in|private|permission|restricted").is_match(&page.body) {
                Error::Private
            } else {
                Error::Missing
            },
        );
    }
    let body = &data["body"];
    let title = body["title"].as_str().unwrap_or(id);
    if novel || meta {
        let (text, ext) = if novel {
            (body["content"].as_str().ok_or(Error::Private)?, "txt")
        } else {
            (page.body.as_str(), "json")
        };
        return Ok(Item {
            name: match (
                novel,
                body["createDate"].as_str().and_then(|s| s.get(..10)),
                body["userName"].as_str(),
            ) {
                (true, Some(created), Some(user)) => format!("{created}_ {user} - {title}.txt"),
                (false, _, _) => format!("{id}.json"),
                _ => format!("{title}.{ext}"),
            },
            size: Some(text.len() as u64),
            media: url,
            local: Some(text.as_bytes().into()),
        });
    }
    let urls = &body["urls"];
    let raw = urls["original"]
        .as_str()
        .or_else(|| urls["regular"].as_str())
        .ok_or(Error::Private)?;
    remote(&url, raw, title, "jpg", None)
}

pub(super) fn sankaku(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let api = parse(&format!(
        "https://sankakuapi.com/v2/posts?lang=en&page=1&limit=1&tags=id_range:{}",
        link.id
    ))?;
    let page = web.page(Method::Get, &api)?;
    if page.status == 400 {
        return Err(Error::Missing);
    }
    validate(&page)?;
    let data = json(&page.body)?;
    if data["code"] == "snackbar__content-belongs-to-premium-client" {
        return Err(Error::Private);
    }
    let item = data.get(0).ok_or(Error::Missing)?;
    if item["id"] != link.id && item["id"].as_u64().is_none_or(|n| n.to_string() != link.id) {
        return Err(Error::Missing);
    }
    let raw = item["file_url"].as_str().ok_or(Error::Private)?;
    remote(
        &link.url,
        raw,
        &link.id,
        item["file_ext"].as_str().unwrap_or("png"),
        item["file_size"].as_u64(),
    )
}

pub(super) fn read(
    link: &Link,
    page: &Page,
    doc: &Html,
    title: &str,
    web: &mut Web<'_>,
) -> Result<Item, Error> {
    let b = &page.body;
    let og = || {
        attr(
            doc,
            "meta[property='og:image'],meta[name='og:image']",
            "content",
        )
    };
    let raw = match link.host {
        "imgur.com" => {
            if let Some(data) = first(
                rx!(r#"window\.postDataJSON\s*=\s*(".*?")\s*;?\s*</script>"#),
                b,
            )
            .and_then(embedded)
                && let Some([entry]) = data["media"].as_array().map(Vec::as_slice)
                && let Some(url) = entry["url"].as_str()
            {
                return remote(
                    &page.url,
                    url,
                    entry["metadata"]["title"].as_str().unwrap_or(title),
                    "jpg",
                    entry["size"].as_u64(),
                );
            }
            if b.contains(&format!("i.imgur.com/{}.gifv", link.id)) {
                Some(format!("https://i.imgur.com/{}.mp4", link.id))
            } else {
                og().map(|s| s.split('?').next().unwrap_or_default().to_owned())
            }
        }
        "flickr.com" => return flickr(link, page, doc, title, web),
        "deviantart.com" => {
            if rx!(r"/journal/|/status(?:-update)?/").is_match(link.url.path()) {
                return Err(Error::Unsupported);
            }
            let raw = attr(doc, "[data-hook=download_button]", "href")
                .or_else(|| deviant(link, b))
                .or_else(|| progressive(doc))
                .or_else(og);
            if raw.as_ref().is_some_and(|s| s.contains("blur_")) {
                return Err(Error::Private);
            }
            raw
        }
        "8muses.com" => Some(muses(doc, b)?),
        "sankakucomplex.com" => first(
            rx!(r#"Original:\s*(?:</span>\s*)?<a[^>]*href=["']([^"']+)"#),
            b,
        )
        .or_else(|| first(rx!(r#"<a href=["']([^"']+)["']>\s*Save this file"#), b))
        .map(decode)
        .or_else(|| {
            rx!(r"Post\.prepare_download\(&#39;([^&]+)&#39;")
                .captures_iter(b)
                .last()?
                .get(1)
                .map(|v| decode(v.as_str()))
        })
        .or_else(og),
        _ => None,
    }
    .ok_or_else(|| absent(link, b))?;
    remote(&page.url, &raw, title, "jpg", None)
}

fn flickr(
    link: &Link,
    page: &Page,
    doc: &Html,
    title: &str,
    web: &mut Web<'_>,
) -> Result<Item, Error> {
    let data = first(
        rx!(r#""main"\s*:\s*(\{"photo-models".*?\})\s*,\s*auth:"#),
        &page.body,
    )
    .and_then(|s| json(s).ok())
    .unwrap_or_default();
    let model = &data["photo-models"][0];
    let title = model["title"].as_str().unwrap_or(title);
    if let Some(raw) = progressive(doc) {
        return remote(&page.url, &raw, title, "mp4", None);
    }
    if model["mediaType"] == "video" || page.body.contains("videoplayer main-photo") {
        return flickr_video(link, page, model, title, web);
    }
    if let Some(sizes) = model["sizes"].as_object()
        && let Some((_, url)) = sizes
            .values()
            .filter_map(|s| {
                Some((
                    s["width"]
                        .as_u64()
                        .or_else(|| s["width"].as_str()?.parse().ok())
                        .unwrap_or(0),
                    s["url"].as_str()?,
                ))
            })
            .max_by_key(|(width, _)| *width)
    {
        return remote(&page.url, url, title, "jpg", None);
    }
    let raw = if let Some(raw) = attr(doc, "meta[property='og:image']", "content") {
        raw
    } else {
        let path = link
            .url
            .path()
            .split("/in/")
            .next()
            .ok_or(Error::Invalid)?
            .trim_end_matches('/');
        let sizes = get(
            web,
            &link
                .url
                .join(&format!("{path}/sizes/o"))
                .map_err(|_| Error::Invalid)?,
        )?;
        first(rx!(r#"<a href=["']([^"']+)["']>\s*(?:Dieses Foto im Originalformat|Download the Original)"#),&sizes.body).map(decode)
.or_else(||attr(&Html::parse_document(&sizes.body),"#allsizes-photo img","src")).ok_or(Error::Private)?
    };
    remote(&page.url, &raw, title, "jpg", None)
}

fn deviant(link: &Link, b: &str) -> Option<String> {
    let state = embedded(first(
        rx!(r#"window\.__INITIAL_STATE__\s*=\s*JSON\.parse\(("(?:\\.|[^"\\])*")\)"#),
        b,
    )?)?;
    let entries = state["@@entities"]["deviation"].as_object()?;
    let art = entries.get(&link.id).or_else(|| {
        entries.values().find(|v| {
            v["deviationId"]
                .as_u64()
                .is_some_and(|n| n.to_string() == link.id)
        })
    })?;
    let media = &art["media"];
    let types = media["types"].as_array()?;
    if let Some(video) = types
        .iter()
        .filter(|t| t["t"] == "video")
        .max_by_key(|t| t["h"].as_u64())
    {
        return video["b"].as_str().map(str::to_owned);
    }
    if let Some(pdf) = types.iter().find(|t| t["t"] == "pdf") {
        return pdf["s"].as_str().map(str::to_owned);
    }
    let view = types.iter().find(|t| t["t"] == "fullview")?;
    let path = rx!(r",q_[0-9]+(?:,strp)?")
        .replace_all(view["c"].as_str().unwrap_or_default(), "")
        .replace(
            "<prettyName>",
            media["prettyName"].as_str().unwrap_or_default(),
        );
    Some(format!(
        "{}{path}?token={}",
        media["baseUri"].as_str()?,
        media["token"][0].as_str()?
    ))
}

fn muses(doc: &Html, b: &str) -> Result<String, Error> {
    if let Some(name) = attr(doc, "#imageName,[name=imageName]", "value") {
        if let Some(dir) = attr(doc, "#imageDir,[name=imageDir]", "value") {
            return Ok(format!("{dir}{name}"));
        }
        let host = attr(doc, "#imageHost,[name=imageHost]", "value").unwrap_or_default();
        return Ok(format!("{host}/image/fl/{name}"));
    }
    let raw = first(
        rx!(r#"<script[^>]*id=["']ractive-public["'][^>]*>\s*([^<]+)"#),
        b,
    )
    .ok_or(Error::Invalid)?
    .trim();
    let text = if let Some(encoded) = raw.strip_prefix('!') {
        decode(encoded)
            .chars()
            .map(|c| {
                if c.is_ascii_graphic() {
                    char::from(33 + (c as u8 + 14) % 94)
                } else {
                    c
                }
            })
            .collect()
    } else {
        raw.to_owned()
    };
    let data = json(&text)?;
    if data["pictures"].as_array().is_some_and(Vec::is_empty) {
        return Err(Error::Missing);
    }
    let image = data["picture"]
        .as_object()
        .and_then(|p| p.iter().find(|(k, _)| k.starts_with("public")))
        .and_then(|(_, v)| v.as_str())
        .ok_or(Error::Invalid)?;
    Ok(format!("/image/fl/{image}.jpg"))
}

fn flickr_video(
    link: &Link,
    page: &Page,
    model: &Value,
    title: &str,
    web: &mut Web<'_>,
) -> Result<Item, Error> {
    let key = first(
        rx!(r#"(?:root\.YUI_config\.flickr\.api\.site_key\s*=|"api_key"\s*:)\s*"([^"]+)""#),
        &page.body,
    )
    .ok_or(Error::Unsupported)?;
    let secret = model["secret"].as_str().ok_or(Error::Private)?;
    let mut api = parse("https://api.flickr.com/services/rest")?;
    api.query_pairs_mut().extend_pairs([
        ("photo_id", link.id.as_str()),
        ("secret", secret),
        ("method", "flickr.video.getStreamInfo"),
        ("csrf", ""),
        ("api_key", key),
        ("format", "json"),
        ("hermes", "1"),
        ("hermesClient", "1"),
        ("nojsoncallback", "1"),
    ]);
    let result = get(web, &api)?;
    let data = json(&result.body)?;
    if data["stat"] == "fail" {
        return Err(Error::Missing);
    }
    let url = data["streams"]["stream"]
        .as_array()
        .ok_or(Error::Invalid)?
        .iter()
        .filter(|s| s["type"] != "iphone_wifi")
        .filter_map(|s| s["_content"].as_str())
        .find(|s| !s.is_empty() && !rx!(r"\.(?:m3u8|mpd)(?:\?|$)").is_match(s))
        .ok_or(Error::Unsupported)?;
    remote(&page.url, url, title, "mp4", None)
}
