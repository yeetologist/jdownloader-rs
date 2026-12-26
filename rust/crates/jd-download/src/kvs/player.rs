use super::{
    Api, Error, HeaderMap, HeaderValue, Link, Method, Session, Url, Variant, first, is_challenge,
    is_hls_url, rx,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::{collections::BTreeMap, fmt::Write};

pub(super) struct Video {
    pub name: String,
    pub referer: Url,
    pub private: bool,
    pub variants: Vec<Variant>,
}

fn json(session: &mut Session<'_, impl Api + ?Sized>, url: &Url) -> Result<Value, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(
        "x-requested-with",
        HeaderValue::from_static("XMLHttpRequest"),
    );
    let page = session.page_with_headers(Method::Get, url, &headers)?;
    if is_challenge(&page) {
        return Err(Error::Captcha);
    }
    if matches!(page.status, 404 | 410) {
        return Err(Error::Missing);
    }
    if page.status >= 400 {
        return Err(Error::Unavailable(300));
    }
    let value: Value = serde_json::from_str(&page.body).map_err(|_| Error::Invalid)?;
    match value["code"].as_str() {
        Some("video_not_found") => Err(Error::Missing),
        Some("private_video") => Err(Error::Private),
        _ => Ok(value),
    }
}

fn bucket(id: &str, digits: usize) -> Result<String, Error> {
    let value = id.parse::<u64>().map_err(|_| Error::Invalid)?;
    let step = if digits == 6 { 1_000_000 } else { 1000 };
    Ok(if id.len() < digits {
        value
    } else {
        value / step * step
    }
    .to_string())
}

pub(super) fn api(
    session: &mut Session<'_, impl Api + ?Sized>,
    link: &Link,
    id: &str,
) -> Result<Video, Error> {
    let base = link.canonical_url().ok_or(Error::Invalid)?;
    let (first, second) = if link.site.host == "vxxx.com" {
        (
            "0".to_owned(),
            if id.len() > 3 {
                bucket(id, 3)?
            } else {
                "null".to_owned()
            },
        )
    } else {
        (bucket(id, 6)?, bucket(id, 3)?)
    };
    session.set_last_url(Some(base.clone()));
    let metadata = base
        .join(&format!("/api/json/video/86400/{first}/{second}/{id}.json"))
        .map_err(|_| Error::Invalid)?;
    let response = json(session, &metadata)?;
    let video = response["video"].as_object().ok_or(Error::Invalid)?;
    let one = |v: &Value| v == "1" || v == 1;
    if !video.get("status_id").is_some_and(one) {
        return Err(Error::Missing);
    }
    let title = video
        .get("title")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .unwrap_or(id);
    let mut result = Video {
        name: format!("{title}.mp4"),
        referer: base.clone(),
        private: video.get("is_private").is_some_and(one),
        variants: Vec::new(),
    };
    if !result.private {
        let url = base
            .join(&format!(
                "/api/videofile.php?video_id={id}&lifetime=8640000"
            ))
            .map_err(|_| Error::Invalid)?;
        match json(session, &url) {
            Ok(list) => result.variants = renditions(link, &base, &list),
            Err(Error::Private) => result.private = true,
            Err(e) => return Err(e),
        }
    }
    Ok(result)
}

fn decode_player(raw: &str) -> Option<String> {
    let encoded: String = raw
        .chars()
        .filter_map(|c| {
            Some(match c {
                'А' => 'A',
                'В' => 'B',
                'С' => 'C',
                'Е' => 'E',
                'М' => 'M',
                '.' => '+',
                ',' => '/',
                '~' => '=',
                c if c.is_ascii_alphanumeric() => c,
                _ => return None,
            })
        })
        .collect();
    let bytes = STANDARD.decode(encoded).ok()?;
    Some(
        percent_encoding::percent_decode(&bytes)
            .decode_utf8()
            .ok()?
            .into_owned(),
    )
}

fn media_url(raw: &str) -> Option<String> {
    let mut parts = raw.split("||");
    let url = parts.next()?;
    if !url.starts_with("http") && !url.starts_with('/') {
        return decode_player(url);
    }
    let Some(replacement) = parts.next() else {
        return Some(url.to_owned());
    };
    let matched = rx!(r"/get_file/\d+/[0-9a-z]{32}/").find(url)?;
    let mut result = url.replacen(matched.as_str(), replacement, 1);
    if let (Some(ip), Some(time)) = (parts.next(), parts.next()) {
        write!(result, "&lip={ip}&lt={time}").ok()?;
    }
    Some(result)
}

fn renditions(link: &Link, base: &Url, list: &Value) -> Vec<Variant> {
    let mut result = BTreeMap::new();
    for item in list.as_array().into_iter().flatten() {
        let Some(raw) = item["video_url"].as_str().and_then(media_url) else {
            continue;
        };
        let Ok(url) = base.join(&raw) else { continue };
        if !link.site.allows(&url) || super::is_file(&url) {
            continue;
        }
        let h = match item["format"].as_str() {
            Some("_sd.mp4" | ".mp4") => 480,
            Some("_hd.mp4" | "_hq.mp4") => 720,
            Some("_fhd.mp4") => 1080,
            _ => 1,
        };
        result.insert(
            h,
            Variant {
                height: Some(h),
                label: format!("{h}p"),
                hls: is_hls_url(&url),
                url,
            },
        );
    }
    result.into_values().rev().collect()
}

pub(super) fn pornhits(link: &Link, page: &super::Page) -> Option<Vec<Variant>> {
    let encoded = first(rx!(r"invideo_class\}\}\},\s*'([^']+)'"), &page.body).or_else(|| {
        first(
            rx!(r"'([^']+)',\s*null\);\s*\} else \{setTimeout"),
            &page.body,
        )
    })?;
    let json = serde_json::from_str(&decode_player(&encoded)?).ok()?;
    Some(renditions(link, &page.url, &json))
}

pub(super) fn unfurl(link: &Link, body: &str, url: &str) -> Option<String> {
    let magic = first(rx!(r"var a\s*=\s*'(\d{32})'"), body);
    let magic = magic.as_deref().unwrap_or(if link.domain == "fapnado.xxx" {
        "59230349905716806800799377149365"
    } else {
        "57498501723701598260159359313752"
    });
    let encoded = first(rx!(r"/[0-9]+/([^/]+)/"), url)?;
    let mut chars: Vec<_> = encoded.chars().collect();
    for i in (0..chars.len().min(32)).rev() {
        let shift: usize = magic.bytes().skip(i).map(|d| usize::from(d - b'0')).sum();
        let other = (i + shift) % chars.len();
        chars.swap(i, other);
    }
    Some(url.replace(&encoded, &chars.into_iter().collect::<String>()))
}

pub(super) fn pornktube(link: &Link, body: &str) -> Option<Vec<Variant>> {
    let server = first(rx!(r#"data-n="([a-z0-9-]+)""#), body)?;
    let group = link.fuid.as_ref()?.parse::<u64>().ok()? / 1000 * 1000;
    let mut variants = BTreeMap::new();
    for caps in rx!(r#"data-c="([^"]+)""#).captures_iter(body) {
        let data = super::decode(caps.get(1)?.as_str());
        let fields: Vec<_> = data.split(';').collect();
        let [_, quality, _, _, number, time, key, ..] = fields.as_slice() else {
            continue;
        };
        let Some(height) = quality.trim_end_matches('p').parse::<u32>().ok() else {
            continue;
        };
        let suffix = if height == 720 {
            String::new()
        } else {
            format!("_{quality}")
        };
        let mut url = Url::parse(&format!("https://{server}.vstor.top/whpvid/")).ok()?;
        url.path_segments_mut().ok()?.pop_if_empty().extend([
            *time,
            *key,
            &group.to_string(),
            *number,
            &format!("{number}{suffix}.mp4"),
        ]);
        variants.insert(
            height,
            Variant {
                height: Some(height),
                label: format!("{height}p"),
                url,
                hls: false,
            },
        );
    }
    (!variants.is_empty()).then(|| variants.into_values().rev().collect())
}

pub(super) fn page_url(link: &Link) -> Option<Url> {
    let mut url = link.canonical_url()?;
    if link.site.player == super::Player::EmbedWorkaround && link.kind == super::UrlKind::Embed {
        let id = link.fuid.as_deref()?;
        let path = match link.site.shape {
            super::Shape::Short => format!("/v/{id}/"),
            super::Shape::VideoId => format!("/video/{id}/"),
            super::Shape::Numeric => format!("/{id}/"),
            _ if link.site.host == "hclips.com" => format!("/videos/dummystring-{id}"),
            _ => return Some(url),
        };
        url.set_path(&path);
    }
    Some(url)
}
