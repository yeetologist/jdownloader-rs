use super::{
    Api, Error, Link, Method, Page, Session, Url, audio, decode, first, manifest, on_domain, rx,
    validate,
};
use crate::hostweb::text::{size, url_name};
use scraper::{Html, Selector};
use serde_json::Value;

pub(super) struct Source {
    pub name: String,
    pub url: Url,
    pub size: Option<u64>,
    pub id: Option<String>,
}

pub(super) type Web<'a> = Session<'a, dyn Api + 'a>;

pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "imgbb.com" => |h| on_domain(h, "ibb.co") || on_domain(h, "imgbb.com"),
        "imagevenue.com" => |h| on_domain(h, "imagevenue.com"),
        "danbooru.donmai.us" => |h| on_domain(h, "danbooru.donmai.us"),
        "gelbooru.com" => |h| on_domain(h, "gelbooru.com"),
        "rule34.us" => |h| on_domain(h, "rule34.us"),
        "yande.re" => |h| on_domain(h, "yande.re"),
        "booru.org" => |h| on_domain(h, "booru.org"),
        "tbib.org" => |h| on_domain(h, "tbib.org"),
        "safebooru.org" => |h| on_domain(h, "safebooru.org"),
        "bandcamp.com" => |h| on_domain(h, "bandcamp.com"),
        "audiomack.com" => |h| {
            matches!(
                h,
                "audiomack.com" | "www.audiomack.com" | "api.audiomack.com"
            )
        },
        "newgrounds.com" => |h| on_domain(h, "newgrounds.com"),
        "clyp.it" => |h| h == "api.clyp.it",
        _ => |_| false,
    }
}

pub(super) fn read(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    let page = web.page(Method::Get, url)?;
    validate(&page)?;
    Ok(page)
}

pub(super) fn attr<'a>(doc: &'a Html, selector: &str, key: &str) -> Option<&'a str> {
    doc.select(&Selector::parse(selector).ok()?)
        .find_map(|el| el.attr(key).filter(|s| !s.is_empty()))
}

pub(super) fn json(raw: &str) -> Result<Value, Error> {
    serde_json::from_str(raw).map_err(|_| Error::Invalid)
}

pub(super) fn value<'a>(data: &'a Value, key: &str) -> Option<&'a str> {
    data.pointer(key)?.as_str().filter(|s| !s.is_empty())
}

pub(super) fn number(data: &Value) -> Option<u64> {
    data.as_u64().or_else(|| data.as_str()?.parse().ok())
}

pub(super) fn source(base: &Url, raw: &str, name: &str, default: &str) -> Result<Source, Error> {
    let url = base.join(raw).map_err(|_| Error::Invalid)?;
    let ext = first(rx!(r"\.([a-z0-9]{2,5})$"), url.path())
        .filter(|e| !matches!(*e, "php" | "html"))
        .unwrap_or(default);
    let mut name = name.trim().to_owned();
    if !name
        .to_ascii_lowercase()
        .ends_with(&format!(".{}", ext.to_ascii_lowercase()))
    {
        name.push('.');
        name.push_str(ext);
    }
    Ok(Source {
        name,
        url,
        size: None,
        id: None,
    })
}

pub(super) fn resolve(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    let url = &link.url;
    let id = &link.fid;
    match link.host {
        "vocaroo.com" => {
            return source(
                url,
                &format!("https://media1.vocaroo.com/mp3/{id}"),
                id,
                "mp3",
            );
        }
        "clyp.it" => return audio::clyp(link, web),
        "gelbooru.com" | "rule34.us" => web.seed_domain(link.host, "fringeBenefits", "yup"),
        "artstation.com" | "mixcloud.com" => return direct(link),
        "imgbb.com" if matches!(url.host_str(), Some("i.ibb.co" | "www.i.ibb.co")) => {
            return direct(link);
        }
        _ => {}
    }
    let mut page = read(web, url)?;
    if link.host == "imagevenue.com"
        && rx!(r"continue to (?:your image|imagevenue)").is_match(&page.body)
    {
        page = read(web, url)?;
    }
    let doc = Html::parse_document(&page.body);
    let result = match link.host {
        "bandcamp.com" => audio::bandcamp(&page, &doc),
        "audiomack.com" => audio::audiomack(&page, &doc, web),
        "newgrounds.com" => audio::newgrounds(link, &page, &doc, web),
        "danbooru.donmai.us" => danbooru(link, &page, &doc, web),
        "yande.re" => yande(link, &page, &doc),
        _ => image(link, &page, &doc),
    };
    match result {
        Err(Error::Invalid | Error::Private) if rx!(r"\.(m3u8|mpd)\b").is_match(&page.body) => {
            Err(Error::Unsupported)
        }
        _ => result,
    }
}

fn direct(link: &Link) -> Result<Source, Error> {
    let url = &link.url;
    let name =
        url_name(url.path().rsplit('/').next().ok_or(Error::Invalid)?).ok_or(Error::Invalid)?;
    let default =
        if link.host == "mixcloud.com" && url.host_str() != Some("thumbnailer.mixcloud.com") {
            "m4a"
        } else {
            "jpg"
        };
    source(url, url.as_str(), &name, default)
}

fn title(page: &Page) -> Option<String> {
    first(rx!(r"<title[^>]*>\s*([^<]+?)\s*</title>"), &page.body).map(decode)
}

fn image(link: &Link, page: &Page, doc: &Html) -> Result<Source, Error> {
    let id = &link.fid;
    let mut name = id.clone();
    let mut length = None;
    let raw = match link.host {
        "imgbb.com" => {
            if let Some(filename) = attr(doc, "a[download]", "download") {
                filename.clone_into(&mut name);
            }
            length = attr(doc, "a[download]", "title")
                .and_then(|s| s.rsplit_once(" - "))
                .and_then(|(_, s)| size(s, Some(true)));
            attr(doc, "a[download]", "href")
                .or_else(|| attr(doc, "meta[property='og:image']", "content"))
        }
        "imagevenue.com" => {
            if let Some(t) = title(page) {
                t.trim_start_matches("ImageVenue.com")
                    .trim_start_matches([' ', '-'])
                    .clone_into(&mut name);
            }
            if name.is_empty() || name == *id {
                attr(doc, "img[alt]", "alt")
                    .unwrap_or(id)
                    .clone_into(&mut name);
            }
            attr(doc, "[data-toggle=full] img", "src")
                .or_else(|| attr(doc, "img#main-image", "src"))
        }
        _ => {
            if !page
                .url
                .query_pairs()
                .any(|(k, v)| k == "id" && v == id.as_str())
            {
                return Err(Error::Missing);
            }
            if matches!(link.host, "booru.org" | "tbib.org" | "safebooru.org")
                && let Some(t) = title(page)
            {
                name = format!("{id}_{t}");
            }
            booru(page, doc)
        }
    };
    let raw = raw.ok_or_else(|| {
        if page.body.len() <= 100 && matches!(link.host, "booru.org" | "tbib.org" | "safebooru.org")
            || link.host == "imgbb.com" && !page.body.contains(id)
        {
            Error::Missing
        } else {
            Error::Invalid
        }
    })?;
    let mut result = source(
        &page.url,
        raw,
        &name,
        if link.host == "rule34.us" {
            "png"
        } else {
            "jpg"
        },
    )?;
    result.size = length;
    Ok(result)
}

fn booru<'a>(page: &'a Page, doc: &'a Html) -> Option<&'a str> {
    let anchors = Selector::parse("a[href]").ok()?;
    doc.select(&anchors)
        .find(|a| {
            a.text()
                .any(|t| t.trim().eq_ignore_ascii_case("original image"))
        })
        .and_then(|a| a.attr("href"))
        .or_else(|| attr(doc, "a:has(li.character-tag)", "href"))
        .or_else(|| attr(doc, "#image", "src"))
        .or_else(|| {
            first(
                rx!(r#"['"](https?://(?:img[0-9]*\.[^/]+|gelbooru\.com)/+images/[^'"]+)['"]"#),
                &page.body,
            )
        })
        .or_else(|| {
            doc.select(&Selector::parse("source[src]").ok()?)
                .filter_map(|s| s.attr("src"))
                .find(|s| !manifest(s))
        })
}

fn danbooru(link: &Link, page: &Page, doc: &Html, web: &mut Web<'_>) -> Result<Source, Error> {
    let mut name = link.fid.clone();
    if let Some(t) = title(page)
        .and_then(|s| {
            s.strip_suffix("Danbooru")
                .map(|v| v.trim_end_matches([' ', '|', '-']).to_owned())
        })
        .filter(|s| !s.is_empty())
    {
        name = format!("{name}_{t}");
    }
    let mut raw = first(
        rx!(r#"href=['"]([^'"]+)['"][^>]*>\s*view original"#),
        &page.body,
    )
    .map(decode);
    let mut base = page.url.clone();
    if let Some(original) = &raw
        && original.contains("?original=1")
    {
        let second = read(web, &base.join(original).map_err(|_| Error::Invalid)?)?;
        base = second.url;
        raw = first(
            rx!(r#"href=['"]([^'"]+)['"][^>]*>\s*save as"#),
            &second.body,
        )
        .map(decode);
    }
    let raw = raw
        .or_else(|| first(rx!(r#"Size:\s*<a [^>]*href=['"]([^'"]+)"#), &page.body).map(decode))
        .or_else(|| attr(doc, "meta[property='og:image']", "content").map(str::to_owned))
        .ok_or(Error::Invalid)?;
    let mut result = source(&base, &raw, &name, "jpg")?;
    result.size =
        first(rx!(r"Size:\s*<a [^>]*>([^<]+)"), &page.body).and_then(|s| size(s, Some(true)));
    Ok(result)
}

fn yande(link: &Link, page: &Page, doc: &Html) -> Result<Source, Error> {
    let data =
        json(first(rx!(r"Post\.register_resp\((.*?)\);"), &page.body).ok_or(Error::Invalid)?)?;
    let post = data.pointer("/posts/0").ok_or(Error::Missing)?;
    let (raw, length) = if let Some(raw) = value(post, "/file_url") {
        (raw, "file_size")
    } else {
        (
            value(post, "/jpeg_url").ok_or(Error::Invalid)?,
            "jpeg_file_size",
        )
    };
    let mut name = link.fid.clone();
    if let Some((tags, _)) =
        attr(doc, "meta[property='og:title']", "content").and_then(|s| s.split_once(" | #"))
    {
        name = format!("{name}_{tags}");
    }
    let mut result = source(&page.url, raw, &name, "png")?;
    result.size = number(&post[length]).filter(|n| *n > 0);
    Ok(result)
}
