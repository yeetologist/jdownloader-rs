use super::{Error, Item, Link, Method, Page, Url, Value, Web, decode, first, hostweb, images, rx};
use base64::{Engine as _, engine::general_purpose::URL_SAFE};
use scraper::{Html, Selector};

pub(super) fn parse(raw: &str) -> Result<Url, Error> {
    Url::parse(raw).map_err(|_| Error::Invalid)
}

pub(super) fn validate(page: &Page) -> Result<(), Error> {
    let b = &page.body;
    match page.status {
        404 | 410 => Err(Error::Missing),
        _ if rx!(
            r"cf-chl-|cf-turnstile|g-recaptcha|h-captcha|challenge-platform|/captcha\.php"
        )
        .is_match(b) =>
        {
            Err(Error::Captcha)
        }
        401 | 403 => Err(Error::Private),
        429 | 503 => Err(Error::Unavailable(300)),
        200..=299 => Ok(()),
        _ => Err(Error::Request),
    }
}

pub(super) fn get(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    let page = web.page(Method::Get, url)?;
    validate(&page)?;
    Ok(page)
}

fn errors(link: &Link, b: &str) -> Result<(), Error> {
    if rx!(r#"download-member-only|You lack the access rights|Nothing is visible to you here|has limited the viewing|intended for mature audiences|login required to (?:view|download)|please log in to (?:view|download)|members only"#).is_match(b) {
        return Err(Error::Private);
    }
    let missing = match link.host {
        "imgur.com" => {
            b.contains("Unable to find an image with the id")
        },
        "flickr.com" => {
            rx!(r#"Four04Case|This member is no longer active on Flickr|class="Problem""#).is_match(b)
        },
        "deviantart.com" => {
            b.contains("error-title-oops.png")
        },
        "imagefap.com" => {
            rx!(r#"The image you are trying to access does not exist|vid_duration">00:00"#).is_match(b)
        },
        "8muses.com" => {
            b.contains("<b>Notice</b>:")
        },
        "crazyshit.com" => {
            rx!(r#"top-meme">\s*</div>"#).is_match(b)
        },
        "livemixtapes.com" => {
            rx!(r">Not Found</|The page you requested could not be found|This mixtape is no longer available").is_match(b)
        },
        "sxyprn.com" => {
            b.contains("Post Not Found")
        },
        "rec-tube.com" => {
            rx!(r#"http-equiv=["']refresh"#).is_match(b)
        },
        _ => false,
    };
    if missing {
        return Err(Error::Missing);
    }
    Ok(())
}

pub(super) fn attr(doc: &Html, selector: &str, key: &str) -> Option<String> {
    doc.select(&Selector::parse(selector).ok()?)
        .find_map(|e| e.attr(key).filter(|s| !s.is_empty()).map(str::to_owned))
}

pub(super) fn remote(
    base: &Url,
    raw: &str,
    title: &str,
    default: &str,
    size: Option<u64>,
) -> Result<Item, Error> {
    if raw.trim().is_empty() {
        return Err(Error::Invalid);
    }
    let media = base.join(raw.trim()).map_err(|_| Error::Invalid)?;
    let ext = first(
        rx!(r"\.(jpg|jpeg|png|webp|gif|mp4|webm|mov|flv|mp3|zip|pdf|avif|m4a|mkv|rar)$"),
        media.path(),
    )
    .unwrap_or(default);
    let mut name = title.trim().to_owned();
    if !ext.is_empty()
        && !name
            .to_ascii_lowercase()
            .ends_with(&format!(".{}", ext.to_ascii_lowercase()))
    {
        name.push('.');
        name.push_str(ext);
    }
    Ok(Item {
        name,
        size,
        media,
        local: None,
    })
}

fn title(doc: &Html, link: &Link, b: &str) -> String {
    if link.host == "dirtyship.com" {
        return link.id.replace('-', " ");
    }
    if matches!(link.host, "8muses.com" | "pichost.biz") {
        return link.id.clone();
    }
    let raw = attr(
        doc,
        "meta[property='og:title'],meta[name='og:title'],meta[itemprop=name],meta[name=title]",
        "content",
    )
    .or_else(|| attr(doc, "[gp-title]", "gp-title"))
    .or_else(|| {
        first(
            rx!(r#"<h1[^>]*class=["']title(?:-block)?["'][^>]*>\s*([^<]+)"#),
            b,
        )
        .map(decode)
    })
    .or_else(|| first(rx!(r"<title[^>]*>\s*([^<]+)"), b).map(decode))
    .unwrap_or_else(|| link.id.clone());
    raw.trim()
        .trim_start_matches("CrazyShit.com | ")
        .trim_end_matches(" on SexyPorn")
        .trim_end_matches(" | Flickr")
        .trim_end_matches(" - Imgur")
        .to_owned()
}

pub(super) fn read(link: &Link, web: &mut Web<'_>) -> Result<Item, Error> {
    let path = link.url.path();
    let id = &link.id;
    match link.host {
        "pixiv.net" => return images::pixiv(link, web),
        "sankakucomplex.com" if !rx!(r"^[0-9a-f]{32}$").is_match(id) => {
            return images::sankaku(link, web);
        }
        "8muses.com" if path.starts_with("/forum/") => {
            return remote(
                &link.url,
                link.url.as_str(),
                &rx!(r"-([a-z0-9]+)\.[0-9]+$").replace_all(
                    id.trim_end_matches('/')
                        .rsplit('/')
                        .next()
                        .ok_or(Error::Invalid)?,
                    ".$1",
                ),
                "",
                None,
            );
        }
        "livemixtapes.com"
            if path.starts_with("/play/")
                && link.url.host_str() == Some("club.livemixtapes.com") =>
        {
            return remote(&link.url, link.url.as_str(), id, "mp3", None);
        }
        _ => {}
    }
    let start = match link.host {
        "imgur.com" => parse(&format!("https://imgur.com/{id}"))?,
        "crazyshit.com" => parse(&link.url.as_str().replace("/shitshow/", "/memes/"))?,
        _ => link.url.clone(),
    };
    let page = get(web, &start)?;
    let b = &page.body;
    errors(link, b)?;
    let doc = Html::parse_document(b);
    let title = title(&doc, link, b);
    if matches!(
        link.host,
        "imgur.com" | "flickr.com" | "deviantart.com" | "8muses.com" | "sankakucomplex.com"
    ) {
        return images::read(link, &page, &doc, &title, web);
    }
    let raw = match link.host {
        "pichost.biz" => first(rx!(r#"["'](/img/[^<>"']+)"#), b).map(decode),
        "sxyprn.com" => Some(sxy(link, &page, &doc, web)?),
        "rec-tube.com" => Some(rec(link, web)?),
        "livemixtapes.com" => Some(mix(b, web)?),
        "imagefap.com" => Some(fap(link, &page, web)?),
        "dirtyship.com" => first(
            rx!(r#"(https?://[^\s<>"']+?\.mp4(?:\?[^\s<>"']*)?)"#),
            &b.replace("\\/", "/"),
        )
        .map(decode),
        "crazyshit.com" => attr(&doc, "[data-meme-gallery]", "data-meme-gallery")
            .or_else(|| attr(&doc, ".main_image", "src"))
            .or_else(|| progressive(&doc)),
        _ => progressive(&doc),
    };
    let raw = raw.ok_or_else(|| absent(link, b))?;
    let ext = match link.host {
        "pichost.biz" => "",
        "livemixtapes.com"
            if path.starts_with("/mixtape/")
                || path.starts_with("/download/") && !path.starts_with("/download/mp3/") =>
        {
            "zip"
        }
        "livemixtapes.com" => "mp3",
        "imagefap.com" if path.starts_with("/photo/") => "jpg",
        _ => "mp4",
    };
    remote(&page.url, &raw, &title, ext, None)
}

pub(super) fn absent(link: &Link, b: &str) -> Error {
    if rx!(r"\.m3u8|\.mpd|mpegurl").is_match(b) {
        Error::Unsupported
    } else if rx!(r"log in to download|login required|sign in to|private (?:video|photo)")
        .is_match(b)
    {
        Error::Private
    } else if matches!(
        link.host,
        "dirtyship.com" | "gotporn.com" | "imgur.com" | "pichost.biz"
    ) {
        Error::Missing
    } else {
        Error::Invalid
    }
}

pub(super) fn progressive(doc: &Html) -> Option<String> {
    let sel = Selector::parse("source[src],video[src],audio[src]").ok()?;
    doc.select(&sel)
        .filter_map(|e| e.attr("src"))
        .find(|s| !rx!(r"\.(m3u8|mpd)(?:$|\?)").is_match(s))
        .map(str::to_owned)
        .or_else(|| {
            attr(
                doc,
                "meta[property='og:video'],meta[property='og:video:url']",
                "content",
            )
        })
}

fn sxy(link: &Link, page: &Page, doc: &Html, web: &mut Web<'_>) -> Result<String, Error> {
    let json = attr(doc, "[data-vnfo]", "data-vnfo").ok_or_else(|| absent(link, &page.body))?;
    if json.len() <= 10 {
        return Err(Error::Unavailable(300));
    }
    let entries: Value = serde_json::from_str(&json).map_err(|_| Error::Invalid)?;
    let raw = entries
        .get(&link.id)
        .or_else(|| entries.as_object()?.values().next())
        .and_then(Value::as_str)
        .ok_or(Error::Invalid)?;
    let mut parts: Vec<_> = raw.split('/').map(str::to_owned).collect();
    if parts.len() < 8 {
        return Err(Error::Invalid);
    }
    let mut num = 8;
    if let Some(js) = attr(doc, "script[src^='/js/main']", "src") {
        let script = get(web, &page.url.join(&js).map_err(|_| Error::Invalid)?)?;
        num = first(
            rx!(r#"tmp\[1\]\s*\+\s*=\s*["']([0-9]+)["']\s*\+\s*["']/"#),
            &script.body,
        )
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(8);
    }
    let sum = |s: &str| {
        s.bytes()
            .filter(u8::is_ascii_digit)
            .map(|d| i64::from(d - b'0'))
            .sum::<i64>()
    };
    let (a, b) = (sum(&parts[6]), sum(&parts[7]));
    let token = URL_SAFE
        .encode(format!("{a}-sxyprn.com-{b}"))
        .replace('=', ".");
    parts[1] = format!("{}{num}/{token}", parts[1]);
    parts[5] = parts[5]
        .parse::<i64>()
        .ok()
        .and_then(|v| v.checked_sub(a + b))
        .ok_or(Error::Invalid)?
        .to_string();
    Ok(format!("/{}", parts.join("/")))
}

fn rec(link: &Link, web: &mut Web<'_>) -> Result<String, Error> {
    let page = get(
        web,
        &link
            .url
            .join(&format!("/embed/{}/", link.id))
            .map_err(|_| Error::Invalid)?,
    )?;
    if page.body.contains("You have reached your daily view limit") {
        return Err(Error::Unavailable(86400));
    }
    let id = first(rx!(r#"var id\s*=\s*["']([0-9]+)"#), &page.body)
        .ok_or_else(|| absent(link, &page.body))?;
    Ok(format!("https://rec-tube.com/file/{id}/"))
}

fn mix(b: &str, web: &mut Web<'_>) -> Result<String, Error> {
    let id = first(rx!(r"/images/share/([0-9]+)"), b).ok_or(Error::Invalid)?;
    let api = parse(&format!(
        "https://api.livemixtapes.com/v3/mixtapes/{id}/download"
    ))?;
    let page = web.page(Method::Post(String::new()), &api)?;
    validate(&page)?;
    let data: Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
    if data["message"] == "Unauthorized" {
        return Err(Error::Private);
    }
    data["download_url"]
        .as_str()
        .map(str::to_owned)
        .ok_or(Error::Invalid)
}

fn fap(link: &Link, page: &Page, web: &mut Web<'_>) -> Result<String, Error> {
    let b = &page.body;
    if link.url.path().starts_with("/photo/") {
        return rx!(r#"https?://[^/\s"']+/images/full/[^\s"'<>]+"#)
            .find_iter(b)
            .map(|m| m.as_str())
            .find(|s| rx!(r"[0-9]+").find_iter(s).any(|m| m.as_str() == link.id))
            .map(decode)
            .ok_or(Error::Missing);
    }
    let config = first(
        rx!(r#"(?:flashvars\.config\s*=\s*escape\(|url\s*:\s*)["']([^"']+)"#),
        b,
    )
    .ok_or_else(|| absent(link, b))?;
    let url = page.url.join(&decode(config)).map_err(|_| Error::Invalid)?;
    super::check_media(link.host, &url)?;
    let response = web.get_headers(&url, &http::HeaderMap::new())?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => return Err(Error::Private),
        404 => return Err(Error::Missing),
        _ => return Err(Error::Request),
    }
    let xml = hostweb::read_text(response)?;
    rx!(r"<videoLink>([^<]+)</videoLink>")
        .captures_iter(&xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .filter(|s| !s.contains(".m3u8"))
        .max_by_key(|s| {
            first(rx!(r"-([0-9]+)p\."), s)
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(0)
        })
        .map(decode)
        .ok_or_else(|| absent(link, &xml))
}
