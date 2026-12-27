use super::{
    Error, State, Url, decode, first, json, on_domain, parse, parse_http_url, query, rx, site_host,
    title, url_name,
};
use scraper::{Html, Selector};

pub(super) fn photos(state: &mut State<'_>, url: &Url) -> Result<(), Error> {
    let page = state.get(url)?;
    if site_host(&page.url) != Some("photos.google.com") {
        return Err(Error::Protocol);
    }
    let album = page.url.path().trim_end_matches('/');
    let key = query(&page.url, "key").ok_or(Error::Protocol)?;
    state.package = first(
        rx!(r"<title>[^<]* – ([^<]+?)\s*-\s*Google (?:Ph|F)otos</title>"),
        &page.body,
    )
    .map(decode)
    .or_else(|| title(&page.body))
    .or_else(|| album.strip_prefix("/share/").map(str::to_owned));
    for cap in rx!(r#"\[\s*"([a-z0-9_-]{22,})"\s*,\s*\[\s*"https"#).captures_iter(&page.body) {
        let id = &cap[1];
        let file = parse(&format!(
            "https://photos.google.com{album}/photo/{id}?key={key}"
        ))?;
        state.add(file, Some(id.to_owned()), state.package.clone());
        if state.items.len() >= state.options.max_items {
            break;
        }
    }
    Ok(())
}

fn publication(state: &mut State<'_>, url: &Url) -> Result<(String, String), Error> {
    if let Some((_, id)) = url.fragment().and_then(|f| f.split_once('/')) {
        let config = json(&state.get(&parse(&format!("https://e.issuu.com/config/{id}.json"))?)?)?;
        let field = |key: &str| {
            config[key]
                .as_str()
                .filter(|s| rx!(r"^[\w.-]+$").is_match(s) && !matches!(*s, "." | ".."))
                .map(str::to_owned)
                .ok_or(Error::Protocol)
        };
        return Ok((field("ownerUsername")?, field("documentURI")?));
    }
    let (owner, slug) = url
        .path()
        .trim_matches('/')
        .split_once("/docs/")
        .ok_or(Error::InvalidUrl)?;
    Ok((owner.to_owned(), slug.to_owned()))
}

pub(super) fn issuu(state: &mut State<'_>, url: &Url) -> Result<(), Error> {
    let (owner, slug) = publication(state, url)?;
    let mut endpoint = parse("https://issuu.com/api/content-service/public.reader.dynamic")?;
    endpoint.query_pairs_mut().append_pair(
        "input",
        &format!(r#"{{"json":{{"type":"user","username":"{owner}","documentName":"{slug}"}}}}"#),
    );
    let metadata = json(&state.get(&endpoint)?)?;
    let info = &metadata["result"]["data"]["json"]["metadata"];
    let name = info["title"].as_str().ok_or(Error::Protocol)?;
    let reader = parse(&format!(
        "https://reader3.isu.pub/{owner}/{slug}/reader3_4.json"
    ))?;
    let data = json(&state.get(&reader)?)?;
    let pages = data["document"]["pages"]
        .as_array()
        .ok_or(Error::Protocol)?;
    state.package = Some(format!(
        "{name} by {owner} [{name}] ({} pages)",
        pages.len()
    ));
    for (i, page) in pages.iter().take(state.options.max_items).enumerate() {
        if page["isPagePaywalled"] == true {
            return Err(Error::Restricted);
        }
        let uri = page["imageUri"].as_str().ok_or(Error::Protocol)?;
        let raw = format!(
            "https://{}",
            uri.trim_start_matches("https://").trim_start_matches("//")
        );
        let file = parse_http_url(&raw, None).ok_or(Error::Protocol)?;
        state.add(
            file,
            Some(format!("{name}_page_{:04}.jpg", i + 1)),
            state.package.clone(),
        );
    }
    Ok(())
}

pub(super) fn listing(state: &mut State<'_>, mut url: Url, site: &str) -> Result<(), Error> {
    let slides = site == "slideshare.net";
    let collection = url.path().starts_with("/collections/");
    let id = url
        .path()
        .split('/')
        .nth(2)
        .ok_or(Error::InvalidUrl)?
        .to_owned();
    let mut number = usize::from(!collection);
    while state.more() && !state.pages.contains(&url) {
        let page = state.get(&url)?;
        let initial = state.pages.len() == 1;
        if initial {
            let slug = url
                .path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .and_then(url_name)
                .ok_or(Error::InvalidUrl)?;
            state.package = if slides {
                title(&page.body).or(Some(slug))
            } else if collection {
                Some(format!("scribd.com collection - {slug}"))
            } else {
                Some(format!("scribd.com uploads of user {slug}"))
            };
        }
        let before = state.items.len();
        let html = page
            .body
            .replace(r"\u003c", "<")
            .replace(r"\u003e", ">")
            .replace(r"\u0022", "\"")
            .replace(r#"\""#, "\"")
            .replace(r"\/", "/");
        let next = links(state, &page.url, &html, slides)?;
        if let Some(link) = next.filter(|v| v.origin() == page.url.origin()) {
            url = link;
        } else if slides {
            if state.items.is_empty()
                && let Some(name) = state.package.clone()
            {
                state.add(page.url, Some(format!("{name}.pdf")), None);
            }
            break;
        } else {
            if (!initial
                && (state.items.len() == before
                    || !rx!(r#""has_more"\s*:\s*true"#).is_match(&page.body)))
                || (initial && !state.items.is_empty())
            {
                break;
            }
            url = if collection {
                parse(&format!(
                    "https://www.scribd.com/collections/{id}/get_collection_documents?page={number}"
                ))?
            } else {
                parse(&format!(
                    "https://de.scribd.com/profiles/content.json?content_key=all_documents&id={id}&page={number}"
                ))?
            };
            number += 1;
        }
    }
    Ok(())
}

fn links(
    state: &mut State<'_>,
    base: &Url,
    html: &str,
    slides: bool,
) -> Result<Option<Url>, Error> {
    let doc = Html::parse_document(html);
    let selector = Selector::parse("a[href], link[rel=next], [data-testid=vertical-slide-image]")
        .map_err(|_| Error::Protocol)?;
    let mut next = None;
    for node in doc.select(&selector) {
        if state.items.len() >= state.options.max_items {
            break;
        }
        if slides && node.attr("data-testid") == Some("vertical-slide-image") {
            let raw = node
                .attr("srcset")
                .and_then(|list| {
                    list.split(',')
                        .filter_map(|item| {
                            let mut parts = item.split_whitespace();
                            let url = parts.next()?;
                            Some((
                                parts.next()?.trim_end_matches('w').parse::<u32>().ok()?,
                                url,
                            ))
                        })
                        .max_by_key(|v| v.0)
                        .map(|v| v.1)
                })
                .or_else(|| node.attr("src"));
            if let Some(url) = raw.and_then(|v| parse_http_url(v, Some(base))) {
                state.add(url, None, state.package.clone());
            }
            continue;
        }
        let Some(url) = node
            .attr("href")
            .and_then(|v| parse_http_url(v, Some(base)))
        else {
            continue;
        };
        if node.attr("rel") == Some("next") {
            next = Some(url);
        } else if slides
            && node.value().classes().any(|v| v == "notranslate")
            && site_host(&url) == Some("slideshare.net")
        {
            state.add(url, None, None);
        } else if !slides
            && url.host_str().is_some_and(|h| on_domain(h, "scribd.com"))
            && rx!(r"^/(?:doc|document)/\d+").is_match(url.path())
        {
            let label = node.text().collect::<String>();
            let name = (!label.trim().is_empty()).then(|| format!("{}.pdf", label.trim()));
            state.add(url, name, state.package.clone());
        }
    }
    Ok(next)
}
