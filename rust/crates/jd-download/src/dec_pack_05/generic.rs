use super::{Entry, Error, HashSet, List, Result, Url, decode, parse_http_url, rx};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
};
use percent_encoding::percent_decode_str;

#[must_use]
pub fn is_ftp(u: &Url) -> bool {
    u.scheme() == "ftp"
        && u.host_str()
            .is_some_and(|h| rx!(r"\.[\p{L}\p{Nd}]+$").is_match(h))
        && u.query().is_none()
        && !u.path().contains('&')
        && u.username().is_empty()
        && u.password().is_none()
}

#[must_use]
pub fn is_auto_container(u: &Url) -> bool {
    matches!(u.scheme(), "https" | "http")
        && u.has_host()
        && u.username().is_empty()
        && u.password().is_none()
        && u.fragment().is_none()
        && u.query().is_none()
        && rx!(r"\.(dlc|ccf|rsdf|nzb|sfdl)$").is_match(u.path())
}

pub(super) fn layer(raw: &str) -> Result<String> {
    let input = percent_decode_str(raw)
        .decode_utf8()
        .map_err(|_| Error::Protocol)?;
    let clean = rx!(r"(={1,2})[/\w+]+$").replace_all(&input, "$1");
    let data = clean.trim().trim_end_matches('=');
    let bytes = STANDARD_NO_PAD
        .decode(data)
        .or_else(|_| URL_SAFE_NO_PAD.decode(data))
        .map_err(|_| Error::Protocol)?;
    String::from_utf8(bytes).map_err(|_| Error::Protocol)
}

#[must_use]
pub fn decode_base64(raw: &str) -> Vec<Url> {
    let mut text = decode(raw);
    for _ in 0..20 {
        if rx!(r"(?:ftp|https?)://").is_match(&text) {
            break;
        }
        let Ok(next) = layer(&text) else {
            return Vec::new();
        };
        text = if next.contains("://") {
            next
        } else {
            percent_decode_str(&next).decode_utf8_lossy().into_owned()
        };
    }
    let mut seen = HashSet::new();
    rx!(r#"(?:ftp|https?)://[^\s"'<>]+"#)
        .find_iter(&text)
        .filter_map(|m| {
            let u = Url::parse(m.as_str()).ok()?;
            (u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
                && seen.insert(u.clone()))
            .then_some(u)
        })
        .collect()
}
pub(super) fn wrapped(out: &mut List<'_>, site: &str) -> Result<()> {
    let u = out.source;
    let raw = match site {
        "flashget.com" => u
            .as_str()
            .strip_prefix("flashget://")
            .and_then(|s| s.split('&').next()),
        "ctvout.buzz" => u.fragment(),
        "hbrowse.com" => u.path().strip_prefix("/redirect/"),
        _ => u.query().and_then(|s| s.split_once('=').map(|(_, v)| v)),
    }
    .ok_or(Error::InvalidUrl)?;
    if site == "flashget.com" {
        let link = layer(raw)?.replace("[FLASHGET]", "");
        out.push(Entry::new(
            parse_http_url(&link, None).ok_or(Error::Protocol)?,
        ));
    } else {
        for link in decode_base64(raw) {
            out.push(Entry::new(link));
            if out.full() {
                break;
            }
        }
    }
    if out.items.is_empty() {
        return Err(Error::Protocol);
    }
    Ok(())
}
