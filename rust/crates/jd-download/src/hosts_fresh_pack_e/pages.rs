use super::{
    Error, HeaderMap, HeaderValue, Item, Link, MAX_CHUNKS, Method, Page, Web, decode, first, get,
    header, join, json, rx, size, url_name, validate,
};
use std::fmt::Write;

pub(super) fn read(l: &Link, w: &mut Web<'_>, download: bool) -> Result<Item, Error> {
    let p = get(w, &l.url)?;
    match l.host {
        "fastpic.org" => fast(l, w, p),
        "imagepond.net" => pond(l, &p, download),
        "vimm.net" => vimm(l, &p, download),
        "photos.google.com" => photos(l, w, &p),
        _ => Err(Error::Invalid),
    }
}

fn fast(l: &Link, w: &mut Web<'_>, mut p: Page) -> Result<Item, Error> {
    if let Some(path) = first(
        rx!(r#"href\s*=\s*["']([^"']+)["'][^>]*>\s*Continue to image\s*<"#),
        &p.body,
    ) {
        p = get(w, &join(&p.url, path)?)?;
    }
    let mut it = Item::new(&l.id, None);
    if p.downloadable {
        it.media = Some(p.url);
    } else {
        let src = first(
            rx!(r#"нажмите для увеличения</span>\s*<img src="([^"]+)""#),
            &p.body,
        )
        .or_else(|| first(rx!(r#"["'](https://[^/"']+/big/[^"']+)["']"#), &p.body))
        .ok_or(Error::Invalid)?;
        it.direct(&p.url, src)?;
    }
    if let Some(name) = it
        .media
        .as_ref()
        .and_then(|u| u.path_segments()?.next_back())
        .and_then(url_name)
        .filter(|n| rx!(r"\.(jpg|jpeg|png|gif|webp|avif)$").is_match(n))
    {
        name.trim_start_matches('_').clone_into(&mut it.name);
    } else if !it.name.contains('.') {
        it.name.push_str(".jpg");
    }
    Ok(it)
}

fn pond(l: &Link, p: &Page, download: bool) -> Result<Item, Error> {
    let b = &p.body;
    if rx!(r">\s*Private Content\s*<|This content is private").is_match(b) {
        return Err(Error::Private);
    }
    let ext = if l.url.path().starts_with("/video/") {
        ".mp4"
    } else if l.url.path().starts_with("/image/") {
        ".jpeg"
    } else {
        ""
    };
    let fallback = format!("{}{ext}", l.id);
    let name = first(rx!(r#"property="og:title" content="([^"]+)"#), b).unwrap_or(&fallback);
    let bytes =
        first(rx!(r"[0-9]+×[0-9]+</span>\s*<span>([^<]+)"), b).and_then(|s| size(s, Some(true)));
    let mut it = Item::new(&decode(name), bytes);
    it.id = super::link_id(&p.url);
    if download {
        let src = first(rx!(r"(/i/[a-z0-9_.-]+/download)"), b).ok_or(Error::Invalid)?;
        it.direct(&p.url, src)?;
    }
    Ok(it)
}

fn vimm(l: &Link, p: &Page, download: bool) -> Result<Item, Error> {
    let b = &p.body;
    let mut it = Item::new(&format!("{}.7z", l.id), None);
    it.resume = false;
    if !download {
        return Ok(it);
    }
    let raw = first(
        rx!(r#"["']((?:https:)?//(?:download|dl)[0-9]+\.vimm\.net/[^"']*)"#),
        b,
    )
    .ok_or_else(|| {
        if b.contains("Download unavailable") {
            Error::Missing
        } else {
            Error::Invalid
        }
    })?;
    let media =
        first(rx!(r#"name=["']mediaId["']\s+value=["']([0-9]+)"#), b).ok_or(Error::Invalid)?;
    let mut url = join(&p.url, raw)?;
    url.query_pairs_mut().append_pair("mediaId", media);
    it.media = Some(url);
    it.id = Some(format!("vimm_net://{}/media_id/{media}/format_id/0", l.id));
    Ok(it)
}

fn photos(l: &Link, w: &mut Web<'_>, p: &Page) -> Result<Item, Error> {
    let b = &p.body;
    let mut it = Item::new(&l.id.replace('-', " "), None);
    it.chunks = MAX_CHUNKS;
    let fallback = first(rx!(r#"data-url="(https://[^"]+)""#), b);
    if b.contains("data-isvideo=\"true\"") {
        it.name.push_str(".mp4");
        let original = first(
            rx!(r#"(https://video(?:-downloads)?\.googleusercontent\.com/[a-z0-9_-]+)"#),
            b,
        );
        let video = if let Some(url) = original {
            Some(url.to_owned())
        } else {
            rpc(l, w)?
        };
        if let Some(raw) = video {
            it.direct(&p.url, &raw)?;
            it.resume = false;
            it.chunks = 1;
        } else {
            let encoded = first(
                rx!(r#"u003d(https%3A%2F%2F[^",]+?mp4)[^",]*?(?:hd720|medium|small)"#),
                b,
            )
            .map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy());
            let mut stream = encoded
                .as_deref()
                .or(fallback)
                .ok_or(Error::Invalid)?
                .to_owned();
            if !stream.contains("=m22") {
                stream.push_str("=m22?c=WEB");
            }
            it.direct(&p.url, &stream)?;
        }
    } else {
        it.name.push_str(".jpg");
        if let Some(src) = first(rx!(r#"2\]\s*,\s*"(https://[^"]+)""#), b) {
            it.direct(&p.url, src)?;
        } else if let Some(src) = first(rx!(r#""(https://[^"]+/pw/[^"]+)""#), b) {
            let mut raw = src.to_owned();
            if let (Some(width), Some(height)) = (
                first(rx!(r#"data-width="([0-9]+)"#), b),
                first(rx!(r#"data-height="([0-9]+)"#), b),
            ) {
                let _ = write!(raw, "=w{width}-h{height}-no?authuser=0");
            }
            it.direct(&p.url, &raw)?;
        } else {
            it.direct(&p.url, fallback.ok_or(Error::Invalid)?)?;
        }
    }
    Ok(it)
}

fn rpc(l: &Link, w: &mut Web<'_>) -> Result<Option<String>, Error> {
    let url = join(
        &l.url,
        &format!(
            "/_/PhotosUi/data/batchexecute?rpcids=pLFTfd&source-path={}&f.sid=9080601471117455885&bl=boq_photosuiserver_20261103.05_p0&hl=de&soc-app=165&soc-platform=1&soc-device=1&_reqid=1043544&rt=c",
            l.url.path()
        ),
    )?;
    let key = l
        .url
        .query_pairs()
        .find(|(k, _)| k == "key")
        .ok_or(Error::Invalid)?
        .1;
    let args = json!([[l.id], null, key]).to_string();
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair(
            "f.req",
            &json!([[["pLFTfd", args, null, "generic"]]]).to_string(),
        )
        .finish();
    let mut h = HeaderMap::new();
    h.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://photos.google.com"),
    );
    h.insert(
        header::REFERER,
        HeaderValue::from_static("https://photos.google.com/"),
    );
    let response = validate(w.page_with_headers(Method::Post(form), &url, &h)?)?;
    Ok(first(
        rx!(r#"(https://video-downloads\.googleusercontent\.com/[^"\\\s]+)"#),
        &response.body,
    )
    .map(str::to_owned))
}
