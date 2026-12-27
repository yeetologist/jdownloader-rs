use super::{Error, State, Url, decode, extract, first, parse_http_url, rx, site_host};
use crate::hostweb::Page;

pub(super) fn crawl(state: &mut State<'_>, mut page: Page) -> Result<(), Error> {
    if let Some(url) = first(
        rx!(r#"onclick=["']window\.location\.href=['"](/[^"']+)"#),
        &page.body,
    )
    .and_then(|v| parse_http_url(v, Some(&page.url)))
    {
        page = state.get(&url)?;
    }
    if site_host(&page.url) != Some("sex.com") {
        return Err(Error::NotFound);
    }
    if page.url.path().starts_with("/user/") {
        return user(state, page);
    }
    if let Some(path) = first(
        rx!(r"/shorts/(?:creator/)?([\w-]+/video/[\w-]+)"),
        page.url.path(),
    ) {
        return shorts(state, &page.url, path);
    }
    state.package = title(&page);
    let base = page.url.clone();
    if base.path().starts_with("/video/") || rx!(r"<h1>\s*Video\s*.*?Pin").is_match(&page.body) {
        extract::links(state, &base, &page.body);
        if !state.items.is_empty() {
            return Ok(());
        }
        if let Some(url) = first(rx!(r#"["'](/video/embed[^"'<>]+)"#), &page.body)
            .and_then(|v| parse_http_url(v, Some(&base)))
        {
            page = state.get(&url)?;
            state.package = title(&page).or_else(|| state.package.take());
            extract::links(state, &page.url, &page.body);
            if !state.items.is_empty() {
                return Ok(());
            }
        }
        if let Some(url) = first(
            rx!(r#"["'](/link/out\?id=\d+)["']\s+data-hostname"#),
            &page.body,
        )
        .or_else(|| {
            first(
                rx!(r#"href=["']([^"']+)["']\s+data-rel=["']source"#),
                &page.body,
            )
        })
        .and_then(|v| parse_http_url(v, Some(&page.url)))
        {
            state.add(url, &base, None);
        }
        return Ok(());
    }
    if let Some(url) = first(
        rx!(r#"class=["']from["']>From <a[^>]+href=["']([^"']+)"#),
        &page.body,
    )
    .and_then(|s| parse_http_url(s, None))
    {
        state.add(url, &base, None);
        return Ok(());
    }
    let image = first(
        rx!(r#"rel=["']image_src["']\s+href=["']([^"']+)"#),
        &page.body,
    )
    .or_else(|| {
        first(
            rx!(r#"=["']pin-carousel-image["']\s+src=["']([^"']+)"#),
            &page.body,
        )
    })
    .or_else(|| {
        first(
            rx!(r#"rel=["']preload["']\s+as=["']image["']\s+href=["']([^"']+\.gif)"#),
            &page.body,
        )
    })
    .or_else(|| {
        first(
            rx!(r#"class=["']image_frame["'][^>]*>\s*(?:<a[^>]*>)?\s*<img[^>]+src=["']([^"']+)"#),
            &page.body,
        )
    })
    .and_then(|s| parse_http_url(s, Some(&base)))
    .ok_or(Error::Empty)?;
    let ext = first(rx!(r"\.(jpg|jpeg|png|gif|webp|avif)$"), image.path()).unwrap_or("webp");
    let name = state.package.as_ref().map(|t| format!("{t}.{ext}"));
    state.add(image, &base, name);
    Ok(())
}

fn title(page: &Page) -> Option<String> {
    let b = &page.body;
    let raw = first(rx!(r#"itemprop\s*=\s*["']name["']\s*>\s*([^<]+)"#), b)
        .or_else(|| first(rx!(r"<title>\s*([^<]+?)\s*</title>"), b).filter(|t| t.len() > 2))
        .or_else(|| first(rx!(r#"addthis:title=["']([^"']+)"#), b))
        .or_else(|| {
            first(
                rx!(r#"property=["']og:title["']\s+content=["']([^"']+)"#),
                b,
            )
        })
        .or_else(|| first(rx!(r"<h1>([^<]+)"), b))
        .or_else(|| first(rx!(r"/(\d+)/?$"), page.url.path()))?;
    let text = rx!(r"\s*(?:-\s*Pin #\d+|\|?\s*(?:Sex Videos and Pictures|Gif))?\s*\|\s*Sex\.com$")
        .replace_all(raw, "");
    Some(decode(text.trim()).replace('#', ""))
}

fn user(state: &mut State<'_>, mut page: Page) -> Result<(), Error> {
    let mut seen = std::collections::HashSet::new();
    loop {
        let before = state.items.len();
        for url in crate::crawl::extract_href_urls(&page.body, &page.url) {
            if site_host(&url) == Some("sex.com") && !url.path().starts_with("/user/") {
                state.add(url, &page.url, None);
            }
        }
        if state.items.len() == before
            || state.items.len() >= state.options.max_items
            || state.pages >= state.options.max_pages
        {
            break;
        }
        let Some(next) = first(
            rx!(r#"rel\s*=\s*["']next["']\s+href\s*=\s*["']([^"']*page=\d+)"#),
            &page.body,
        )
        .and_then(|v| parse_http_url(v, Some(&page.url))) else {
            break;
        };
        if next.origin() != page.url.origin() || !seen.insert(next.clone()) {
            break;
        }
        page = state.get(&next)?;
    }
    Ok(())
}

fn shorts(state: &mut State<'_>, base: &Url, path: &str) -> Result<(), Error> {
    let mut api =
        Url::parse("https://shorts.sex.com/api/media/getMedia").map_err(|_| Error::InvalidUrl)?;
    api.query_pairs_mut().append_pair("relativeUrl", path);
    let page = state.get(&api)?;
    let data: serde_json::Value = serde_json::from_str(&page.body).map_err(|_| Error::Protocol)?;
    let media = &data["media"];
    if media["subscriptionRequired"] == true || media["mediaPurchaseRequired"] == true {
        return Err(Error::AccountRequired);
    }
    let sources = media["sources"].as_array().ok_or(Error::Protocol)?;
    let title = path
        .rsplit_once('/')
        .ok_or(Error::Protocol)?
        .1
        .replace('-', " ");
    state.package = Some(path.to_owned());
    for blurred in [false, true] {
        for source in sources {
            if let Some(url) = source["fullPath"]
                .as_str()
                .and_then(|s| parse_http_url(s, None))
                && url.as_str().to_ascii_lowercase().contains("blurred") == blurred
            {
                let suffix = if blurred { "_blurred" } else { "" };
                state.add(url, base, Some(format!("{title}{suffix}.mp4")));
            }
        }
        if !state.items.is_empty() {
            break;
        }
    }
    Ok(())
}
