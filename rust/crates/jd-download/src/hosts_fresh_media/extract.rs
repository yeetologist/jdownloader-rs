use super::{
    Api, Error, Link, Method, Page, Session, Url, allowed, decode, first, manifest, players, rx,
    validate,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use http::{HeaderMap, HeaderValue, header};
use serde_json::Value;

pub(super) type Web<'a> = Session<'a, dyn Api + 'a>;

pub(super) struct Source {
    pub name: String,
    pub size: Option<u64>,
    pub url: Option<Url>,
}

pub(super) fn pages(site: &str) -> fn(&str) -> bool {
    match site {
        "servustv.com" | "pm-wissen.com" => |h| h == "api-player.redbull.com",
        "manyvids.com" => |h| h == "video-player-bff.estore.kiwi.manyvids.com",
        "streamcl.click" => |h| h == "streamcl.click",
        "feemoo.com" => |h| h == "www.feemoo.com",
        "hqq.tv" => |h| allowed("hqq.tv", h),
        "upload18.to" => |h| allowed("upload18.to", h),
        "peestream.com" => |h| allowed("peestream.com", h),
        "vixeo.io" => |h| allowed("vixeo.io", h),
        "porn.com" => |h| allowed("porn.com", h),
        "trendyporn.com" => |h| allowed("trendyporn.com", h),
        "wickedsick.tv" => |h| allowed("wickedsick.tv", h),
        "tranny.one" => |h| allowed("tranny.one", h),
        "videosection.com" => |h| allowed("videosection.com", h),
        "hentai.animestigma.com" => |h| allowed("hentai.animestigma.com", h),
        "drpornofilme.com" => |h| allowed("drpornofilme.com", h),
        "filmikiporno.tv" => |h| allowed("filmikiporno.tv", h),
        "heureporno.com" => |h| allowed("heureporno.com", h),
        "muchoporno.xxx" => |h| allowed("muchoporno.xxx", h),
        "pornodoido.com" => |h| allowed("pornodoido.com", h),
        "serviporno.com" => |h| allowed("serviporno.com", h),
        "koloporno.com" => |h| allowed("koloporno.com", h),
        _ => |_| false,
    }
}

pub(super) fn read(web: &mut Web<'_>, url: &Url) -> Result<Page, Error> {
    let page = web.page(Method::Get, url)?;
    validate(&page)?;
    Ok(page)
}

pub(super) fn video(link: &Link, title: &str, raw: Option<&str>) -> Result<Source, Error> {
    let mut name = decode(title).trim().to_owned();
    if name.is_empty() {
        name.clone_from(&link.fid);
    }
    if !name.to_ascii_lowercase().ends_with(".mp4") {
        name.push_str(".mp4");
    }
    let url = raw
        .filter(|v| !manifest(v))
        .map(|v| {
            let v = decode(v).replace(r"\/", "/");
            if !v.starts_with("https://") && !v.starts_with("//") {
                return Err(Error::Invalid);
            }
            link.url.join(&v).map_err(|_| Error::Invalid)
        })
        .transpose()?;
    Ok(Source {
        name,
        size: None,
        url,
    })
}

fn number(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|n| *n > 0)
}

fn api(web: &mut Web<'_>, url: &str, method: Method, xhr: bool) -> Result<Value, Error> {
    let mut headers = HeaderMap::new();
    if xhr {
        headers.insert(
            "x-requested-with",
            HeaderValue::from_static("XMLHttpRequest"),
        );
    }
    let page = web.page_with_headers(
        method,
        &Url::parse(url).map_err(|_| Error::Invalid)?,
        &headers,
    )?;
    validate(&page)?;
    if xhr && !page.body.trim_start().starts_with('{') {
        return Err(Error::Missing);
    }
    serde_json::from_str(&page.body).map_err(|_| Error::Invalid)
}

fn servus(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    let data = api(
        web,
        &format!(
            "https://api-player.redbull.com/tv?videoId={}&deviceGroup=group_5&locale=at&tenant=stv&playerMode=modal",
            link.fid
        ),
        Method::Get,
        false,
    )?;
    let title = data["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(&link.fid);
    let group = data["labelGroup"]
        .as_str()
        .or_else(|| data["label"].as_str())
        .unwrap_or("ServusTV");
    let mut name = format!("{group}_{title}");
    if let Some(n) = first(rx!(r"episode-([0-9]+)"), link.url.path())
        .or_else(|| first(rx!(r"episode ([0-9]+)"), data["chapter"].as_str()?))
        && !title.contains(n)
    {
        name.push('_');
        name.push_str(n);
    }
    if let Some(error) = data["playabilityErrors"][0].as_str() {
        return Err(match error {
            "NOT_YET_AVAILABLE" => Error::Unavailable(3600),
            "DATE_RANGE_UNKNOWN" => Error::Missing,
            "FSK_BLOCKED" => Error::Private,
            e if e.ends_with("GEO_BLOCKED") => Error::GeoBlocked,
            _ => Error::Unsupported,
        });
    }
    let mime = data["videoMediaType"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if mime.contains("dash") || mime.contains("mpegurl") || data["assetType"] == "live" {
        return video(link, &name, None);
    }
    video(
        link,
        &name,
        Some(data["videoUrl"].as_str().ok_or(Error::Invalid)?),
    )
}

fn manyvids(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    let base = format!(
        "https://video-player-bff.estore.kiwi.manyvids.com/vercel/videos/{}",
        link.fid
    );
    let public = api(web, &base, Method::Get, false)?;
    if public["statusCode"] != 200 {
        return Err(Error::Missing);
    }
    let data = &public["data"];
    if data["price"]["free"] != true {
        return Err(Error::Private);
    }
    let name = format!(
        "{}_{}",
        data["model"]["displayName"]
            .as_str()
            .ok_or(Error::Invalid)?,
        data["title"].as_str().ok_or(Error::Invalid)?
    );
    let private = api(web, &format!("{base}/private"), Method::Get, false)?;
    let paths = &private["data"];
    let transcoded = paths["transcodedFilepath"]
        .as_str()
        .filter(|s| !s.is_empty());
    let raw = transcoded
        .or_else(|| paths["filepath"].as_str())
        .filter(|s| !s.is_empty())
        .ok_or(Error::Private)?;
    let mut source = video(link, &name, Some(raw))?;
    if transcoded.is_none() {
        source.size = data["size"]
            .as_str()
            .and_then(|s| crate::hostweb::text::size(s, None));
    }
    Ok(source)
}

fn vixeo(link: &Link, body: &str) -> Result<Source, Error> {
    if !body.contains("streamsonic-player-root") {
        return Err(Error::Missing);
    }
    let config = first(
        rx!(r#"id=["']streamsonic-player-root["'][^>]*data-config=["']([a-z0-9+/=]+)"#),
        body,
    )
    .ok_or(Error::Invalid)?;
    let bytes = STANDARD.decode(config).map_err(|_| Error::Invalid)?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)?;
    let mut source = video(link, data["title"].as_str().unwrap_or(&link.fid), None)?;
    source.size = number(&data["size"]);
    if data["isMp4"] == true {
        let hex = data["source"]
            .as_str()
            .ok_or(Error::Invalid)?
            .replace('|', "");
        if !hex.len().is_multiple_of(2) || !hex.is_ascii() {
            return Err(Error::Invalid);
        }
        let raw = (0..hex.len())
            .step_by(2)
            .rev()
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map(char::from))
            .collect::<Result<String, _>>()
            .map_err(|_| Error::Invalid)?;
        source.url = Some(Url::parse(&raw).map_err(|_| Error::Invalid)?);
    }
    Ok(source)
}

fn upload(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    let mut headers = HeaderMap::new();
    headers.insert("sec-fetch-dest", HeaderValue::from_static("iframe"));
    headers.insert(
        header::REFERER,
        HeaderValue::from_static("https://upload18.to/"),
    );
    let page = web.page_with_headers(Method::Get, &link.url, &headers)?;
    validate(&page)?;
    let frame = first(
        rx!(r#"<iframe[^>]*id=["']u18f["'][^>]*src=["']([^"']+)"#),
        &page.body,
    )
    .ok_or(Error::Invalid)?;
    let player = page.url.join(&decode(frame)).map_err(|_| Error::Invalid)?;
    let page = web.page_with_headers(Method::Get, &player, &headers)?;
    validate(&page)?;
    let config = first(
        rx!(r"window\.PLAYER_CONFIG\s*=\s*(\{[^\r\n]*?\})\s*;"),
        &page.body,
    )
    .ok_or(Error::Invalid)?;
    let data: Value = serde_json::from_str(config).map_err(|_| Error::Invalid)?;
    if !data["m3u8"].is_string() {
        return Err(Error::Invalid);
    }
    video(
        link,
        first(rx!(r"<title>([^<]+)"), &page.body).unwrap_or(&link.fid),
        None,
    )
}

pub(super) fn resolve(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    if matches!(
        link.host,
        "streamcl.click" | "servustv.com" | "pm-wissen.com" | "manyvids.com"
    ) {
        web.set_last_url(Some(link.url.clone()));
    }
    match link.host {
        "servustv.com" | "pm-wissen.com" => servus(link, web),
        "manyvids.com" => manyvids(link, web),
        "upload18.to" => upload(link, web),
        "vixeo.io" => vixeo(link, &read(web, &link.url)?.body),
        "streamcl.click" => {
            let data = api(
                web,
                "https://streamcl.click/stream/play",
                Method::Post(format!("slug={}", link.fid)),
                true,
            )?;
            if !data["data"].is_string() {
                return Err(Error::Invalid);
            }
            video(link, data["name"].as_str().unwrap_or(&link.fid), None)
        }
        "feemoo.com" => {
            let json = api(
                web,
                "https://www.feemoo.com/index.php/down/new_detailv2",
                Method::Post(format!("code={}", link.fid)),
                false,
            )?;
            if json["status"] != 1 {
                return Err(Error::Missing);
            }
            let data = &json["data"];
            Ok(Source {
                name: data["file_name"].as_str().unwrap_or(&link.fid).to_owned(),
                size: number(&data["file_origin_size"]),
                url: None,
            })
        }
        "youku.com" => video(
            link,
            &link.fid,
            (!link.url.path().contains("m3u8")).then_some(link.url.as_str()),
        ),
        _ => players::resolve(link, web),
    }
}
