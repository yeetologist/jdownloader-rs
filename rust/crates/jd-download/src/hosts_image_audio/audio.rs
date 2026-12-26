use super::{
    Error, HeaderMap, HeaderValue, Link, Method, Page, Url, decode,
    extract::{Source, Web, attr, json, number, read, source, value},
    first, manifest, rx, validate,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use scraper::Html;
use serde_json::Value;
use sha1_smol::Sha1;
use std::fmt::Write as _;

pub(super) fn clyp(link: &Link, web: &mut Web<'_>) -> Result<Source, Error> {
    let id = &link.fid;
    let url =
        Url::parse(&format!("https://api.clyp.it/{id}/playlist")).map_err(|_| Error::Invalid)?;
    let data = json(&read(web, &url)?.body)?;
    let file = data.pointer("/AudioFiles/0").ok_or(Error::Missing)?;
    let fallback = format!("https://a.clyp.it/{id}.mp3");
    let raw = progressive(file, &["/SecureMp3Url", "/Mp3Url"])?.unwrap_or(&fallback);
    source(
        &url,
        &decode(raw),
        &decode(value(file, "/Title").unwrap_or(id)),
        "mp3",
    )
}

fn progressive<'a>(data: &'a Value, keys: &[&str]) -> Result<Option<&'a str>, Error> {
    let mut stream = false;
    for raw in keys.iter().filter_map(|key| value(data, key)) {
        if !manifest(raw) {
            return Ok(Some(raw));
        }
        stream = true;
    }
    if stream {
        Err(Error::Unsupported)
    } else {
        Ok(None)
    }
}

pub(super) fn bandcamp(page: &Page, doc: &Html) -> Result<Source, Error> {
    let data = json(attr(doc, "[data-tralbum]", "data-tralbum").ok_or(Error::Invalid)?)?;
    let tracks = data["trackinfo"].as_array().ok_or(Error::Invalid)?;
    let id = first(rx!(r"<!--\s*track id ([0-9]+)\s*-->"), &page.body)
        .and_then(|s| s.parse().ok())
        .or_else(|| number(&data["current"]["id"]));
    let track = tracks
        .iter()
        .find(|t| id.is_some() && number(&t["id"]).or_else(|| number(&t["track_id"])) == id)
        .or_else(|| tracks.first().filter(|_| tracks.len() == 1 || id.is_none()))
        .ok_or(Error::Missing)?;
    let artist = decode(
        value(track, "/artist")
            .or_else(|| value(&data, "/artist"))
            .unwrap_or_default(),
    );
    let title = decode(value(track, "/title").ok_or(Error::Invalid)?);
    let title = title
        .strip_prefix(&format!("{artist} - "))
        .unwrap_or(&title);
    let index = number(&track["track_num"]).unwrap_or(1);
    let name = format!("{index:02}.{artist} - {title}");
    let mut result = source(
        &page.url,
        value(track, "/file/mp3-128").ok_or(Error::Private)?,
        &name,
        "mp3",
    )?;
    result.id = number(&track["id"])
        .or_else(|| number(&track["track_id"]))
        .map(|id| format!("bandcamp://track/{id}"));
    Ok(result)
}

pub(super) fn newgrounds(
    link: &Link,
    page: &Page,
    doc: &Html,
    web: &mut Web<'_>,
) -> Result<Source, Error> {
    let id = &link.fid;
    let mut title = attr(doc, "meta[property='og:title']", "content")
        .unwrap_or(id)
        .to_owned();
    if let Some(artist) = first(
        rx!(r"<h4[^>]*>\s*<a[^>]*>([^<]*)</a>[^~]*?<em>(?:Artist|Author|Programming)"),
        &page.body,
    ) {
        title = format!("{title} by {}", decode(artist));
    }
    if link.url.path().starts_with("/audio/") {
        return source(
            &page.url,
            &format!("https://www.newgrounds.com/audio/download/{id}"),
            &format!("{title}_{id}"),
            "mp3",
        );
    }
    if let Some(raw) = first(
        rx!(r#"embedController\s*\(\s*\[\s*\{\s*"url"\s*:\s*"([^"]+)""#),
        &page.body,
    )
    .filter(|s| !manifest(s))
    {
        return source(&page.url, &raw.replace(r"\/", "/"), &title, "mp4");
    }
    let endpoint = page
        .url
        .join(&format!("/portal/video/{id}"))
        .map_err(|_| Error::Invalid)?;
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    let video = web.page_with_headers(Method::Get, &endpoint, &headers)?;
    validate(&video)?;
    let data = json(&video.body)?;
    let mut best = None;
    let mut streams = false;
    for (quality, items) in data["sources"].as_object().ok_or(Error::Invalid)? {
        for raw in items
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| value(v, "/src"))
        {
            if manifest(raw) {
                streams = true;
                continue;
            }
            let height = match quality.as_str() {
                "4k" => 2160,
                "2k" => 1440,
                _ => quality
                    .strip_suffix('p')
                    .or_else(|| first(rx!(r"([0-9]{3,4})p\.mp4"), raw))
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0),
            };
            if best.is_none_or(|(h, _)| height > h) {
                best = Some((height, raw));
            }
        }
    }
    let (_, raw) = best.ok_or(if streams {
        Error::Unsupported
    } else {
        Error::Invalid
    })?;
    let title = value(&data, "/title").unwrap_or(&title);
    source(&page.url, raw, &format!("{title}_{id}"), "mp4")
}

pub(super) fn audiomack(page: &Page, doc: &Html, web: &mut Web<'_>) -> Result<Source, Error> {
    let data = if page.body.trim_start().starts_with('{') {
        json(&page.body)?
    } else {
        let canonical = page
            .url
            .join(attr(doc, "meta[property='og:url']", "content").ok_or(Error::Missing)?)
            .map_err(|_| Error::Invalid)?;
        if super::site_host(&canonical) != Some("audiomack.com") {
            return Err(Error::Invalid);
        }
        let (artist, slug) = canonical
            .path()
            .trim_matches('/')
            .split_once("/song/")
            .ok_or(Error::Missing)?;
        let endpoint = signed(&format!("song/{artist}/{slug}"), None)?;
        json(&read(web, &endpoint)?.body)?
    };
    let track = data.get("results").ok_or(Error::Missing)?;
    if value(track, "/status") == Some("suspended") {
        return Err(Error::Missing);
    }
    let id = number(&track["id"]).ok_or(Error::Invalid)?;
    let album = number(&track["album_details"]["id"]);
    let mut name = format!(
        "{} - {}",
        value(track, "/artist").ok_or(Error::Invalid)?,
        value(track, "/title").ok_or(Error::Invalid)?
    );
    if let Some(feat) = value(track, "/featuring") {
        let feat = feat
            .rsplit_once(", ")
            .map_or_else(|| feat.to_owned(), |(a, b)| format!("{a} & {b}"));
        name = format!("{name} (feat. {feat})");
    }
    let play;
    let raw = if let Some(raw) = progressive(track, &["/download_url", "/streaming_url"])? {
        raw
    } else {
        if value(track, "/premium_user_only").is_some_and(|s| s.eq_ignore_ascii_case("yes"))
            || track["premium_user_only"] == true
        {
            return Err(Error::Private);
        }
        play = json(&read(web, &signed(&format!("play/{id}"), album)?)?.body)?;
        value(&play, "/signedUrl").ok_or(Error::Request)?
    };
    let mut result = source(&page.url, raw, &name, "m4a")?;
    result.id = Some(format!(
        "audiomack://track{id}/album/{}",
        album.map_or_else(|| "null".to_owned(), |a| a.to_string())
    ));
    Ok(result)
}

fn encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
        .replace("%7E", "~")
}

fn signature(secret: &str, seed: &str) -> String {
    let mut key = [0u8; 64];
    let bytes = format!("{secret}&");
    if bytes.len() > 64 {
        key[..20].copy_from_slice(&Sha1::from(bytes.as_bytes()).digest().bytes());
    } else {
        key[..bytes.len()].copy_from_slice(bytes.as_bytes());
    }
    let mut inner = Sha1::from(key.map(|b| b ^ 0x36));
    inner.update(seed.as_bytes());
    let mut outer = Sha1::from(key.map(|b| b ^ 0x5c));
    outer.update(&inner.digest().bytes());
    STANDARD.encode(outer.digest().bytes())
}

fn signed(path: &str, album: Option<u64>) -> Result<Url, Error> {
    let secret = std::env::var("JD_AUDIOMACK_CONSUMER_SECRET")
        .ok()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Private)?;
    let key =
        std::env::var("JD_AUDIOMACK_CONSUMER_KEY").unwrap_or_else(|_| "audiomack-js".to_owned());
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|_| Error::Request)?;
    let nonce = u128::from_be_bytes(random);
    let endpoint = format!("https://api.audiomack.com/v1/music/{path}");
    let mut query = album.map_or_else(String::new, |a| format!("album_id={a}&"));
    query.push_str("environment=desktop-web");
    let play = path.starts_with("play/");
    if play {
        query.push_str("&hq=true");
    }
    let timestamp = chrono::Utc::now().timestamp();
    write!(
        query,
        "&oauth_consumer_key={}&oauth_nonce={nonce:032x}\
        &oauth_signature_method=HMAC-SHA1&oauth_timestamp={timestamp}&oauth_version=1.0",
        encode(&key)
    )
    .map_err(|_| Error::Invalid)?;
    if play {
        query.push_str("&section=Song%20Page");
    }
    let seed = format!("GET&{}&{}", encode(&endpoint), encode(&query));
    let mac = encode(&signature(&secret, &seed));
    Url::parse(&format!("{endpoint}?{query}&oauth_signature={mac}")).map_err(|_| Error::Invalid)
}

#[test]
fn oauth_signature_matches_independent_vector() {
    assert_eq!(
        signature("synthetic", "GET&example&test"),
        "p3XfuoocQrDDOCUWEeF3zOVvlX0="
    );
    assert_eq!(encode("a+b/c= &"), "a%2Bb%2Fc%3D%20%26");
}
