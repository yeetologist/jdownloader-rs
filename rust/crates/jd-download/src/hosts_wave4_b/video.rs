use super::{
    Error, HeaderMap, HeaderValue, Item, Link, Method, Page, Value, Web, decode, first, join,
    pages::{attr, checked, json},
    rx,
};

pub(super) fn extract(link: &Link, web: &mut Web<'_>, page: &Page) -> Result<Item, Error> {
    let b = &page.body;
    let (title, direct) = match link.site {
        "ok.ru" => ok(link, web, page)?,
        "vids.myspace.com" => {
            let direct = first(rx!(r#""mp4StreamUrl"\s*:\s*"([^"]+)"#), b);
            if direct.is_none() && rx!(r#""isExplicit"\s*:\s*false"#).is_match(b) {
                return Err(Error::AccountRequired);
            }
            let title = first(
                rx!(r#"property=["']og:title["']\s+content=["']([^"']+) Video by"#),
                b,
            )
            .unwrap_or(&link.fid);
            (title.to_owned(), direct.map(str::to_owned))
        }
        "hog.tv" | "sexu.com" => {
            let (title, direct) = if link.site == "hog.tv" {
                let slug = link.url.path().split_once('_').ok_or(Error::InvalidUrl)?.1;
                (slug.replace('_', " "), hog(b))
            } else {
                (
                    first(rx!(r"<title>\s*([^<]+)"), b)
                        .unwrap_or(&link.fid)
                        .to_owned(),
                    sexu(b),
                )
            };
            let direct = match direct {
                Some(s) => Some(s),
                None if adaptive(b) => return Err(Error::Unsupported),
                None => {
                    let mut headers = HeaderMap::new();
                    headers.insert(
                        "x-requested-with",
                        HeaderValue::from_static("XMLHttpRequest"),
                    );
                    let page = web.page_with_headers(
                        Method::Post(format!("videoId={}", link.fid)),
                        &join(&page.url, "/api/video-info")?,
                        &headers,
                    )?;
                    let data = json(&checked(link.site, page)?.body)?;
                    Some(attr(&data, "downloadUrl")?.to_owned())
                }
            };
            (title, direct)
        }
        _ => (link.fid.replace('-', " "), source(b).map(str::to_owned)),
    };
    if direct.is_none() && adaptive(b) {
        return Err(Error::Unsupported);
    }
    Ok(Item {
        name: format!("{}.mp4", title.trim().trim_end_matches(".mp4")),
        direct,
        ..Item::default()
    })
}

pub(super) fn source(b: &str) -> Option<&str> {
    first(
        rx!(r#"<source\s+src=["']([^"']+)["'][^>]*type=["'](?:video/)?(?:mp4|flv)["']"#),
        b,
    )
}

fn adaptive(b: &str) -> bool {
    rx!(r"\.m3u8|\.mpd|ondemandHls|hlsManifestUrl|hlsStreamUrl").is_match(b)
}

fn best<'a>(sources: &'a Value, field: &str, rank: impl Fn(&Value) -> u64) -> Option<&'a str> {
    sources
        .as_array()?
        .iter()
        .filter_map(|v| {
            let url = attr(v, field).ok()?;
            (!adaptive(url)).then(|| (rank(v), url))
        })
        .max_by_key(|(q, _)| *q)
        .map(|(_, url)| url)
}

fn ok(link: &Link, web: &mut Web<'_>, page: &Page) -> Result<(String, Option<String>), Error> {
    if page.url.path().starts_with("/main/st.redirect/") {
        return Err(Error::Restricted);
    }
    let raw = first(
        rx!(r#"data-module="OKVideo"[^>]*data-options="([^"]+)""#),
        &page.body,
    )
    .or_else(|| {
        first(
            rx!(r#"data-module='OKVideo'[^>]*data-options='([^']+)'"#),
            &page.body,
        )
    })
    .ok_or(Error::Protocol)?;
    let data = json(&decode(&raw.replace("&quot;", "\"")))?;
    let vars = &data["flashvars"];
    let metadata = match &vars["metadata"] {
        Value::String(s) if !s.is_empty() => json(s)?,
        v if v.is_object() => v.clone(),
        _ => {
            let target = join(&page.url, attr(vars, "metadataUrl")?)?;
            let result = web.page(
                Method::Post(
                    "st.location=AutoplayLayerMovieRBlock%2FanonymVideo%2Fanonym".to_owned(),
                ),
                &target,
            )?;
            json(&checked(link.site, result)?.body)?
        }
    };
    if !metadata["paymentInfo"].is_null() {
        return Err(Error::AccountRequired);
    }
    let title = attr(&metadata["movie"], "title").unwrap_or(&link.fid);
    let direct = best(&metadata["videos"], "url", |v| match v["name"].as_str() {
        Some("full") => 6,
        Some("hd") => 5,
        Some("sd") => 4,
        Some("low") => 3,
        Some("lowest") => 2,
        Some("mobile") => 1,
        _ => 0,
    });
    if direct.is_none() && adaptive(&metadata.to_string()) {
        return Err(Error::Unsupported);
    }
    Ok((title.to_owned(), direct.map(str::to_owned)))
}

fn height(v: &Value) -> u64 {
    v.as_u64()
        .or_else(|| first(rx!(r"([0-9]+)p"), v.as_str()?)?.parse().ok())
        .unwrap_or_default()
}

fn hog(b: &str) -> Option<String> {
    let data = first(rx!(r#"sources"?\s*:\s*(\[.*?\])"#), b).and_then(|s| json(s).ok());
    data.as_ref()
        .and_then(|list| best(list, "file", |v| height(&v["label"])))
        .or_else(|| {
            first(
                rx!(r#"['"]?(?:file|video|url)['"]?\s*:\s*['"](https?[^'"]+)"#),
                b,
            )
        })
        .or_else(|| source(b))
        .or_else(|| {
            first(
                rx!(r#"property=["']og:video(?::url)?["']\s+content=["']([^"']+)"#),
                b,
            )
        })
        .map(str::to_owned)
}

fn sexu(b: &str) -> Option<String> {
    let settings = json(first(rx!(r"var\s+playerSettings\s*=\s*(\{.*?\})\s*;"), b)?).ok()?;
    let clip = &settings["clip"];
    attr(clip, "downloadUrl")
        .ok()
        .or_else(|| {
            first(
                rx!(r#"property=["']og:video:url["']\s+content=["']([^"']+)"#),
                b,
            )
        })
        .or_else(|| best(&clip["sources"], "src", |v| height(&v["quality"])))
        .map(str::to_owned)
}
