use super::{
    Entry, Error, Url, Value, Web, absolute, decode, extract_plaintext_urls, first, leaf,
    parse_http_url, rx,
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use percent_encoding::percent_decode_str;
type Result<T> = std::result::Result<T, Error>;
mod aes {
    include!("../dec_cloud_folders/aes.rs");
}

fn hex(raw: &str) -> Result<Vec<u8>> {
    if !raw.len().is_multiple_of(2) || !raw.is_ascii() {
        return Err(Error::Protocol);
    }
    raw.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| {
            let pair = std::str::from_utf8(b).map_err(|_| Error::Protocol)?;
            u8::from_str_radix(pair, 16).map_err(|_| Error::Protocol)
        })
        .collect()
}
pub(super) fn b64(s: &str) -> Result<String> {
    let s = percent_decode_str(s).decode_utf8_lossy();
    [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|engine| engine.decode(s.as_bytes()).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or(Error::Protocol)
}
pub(super) fn local(w: &mut Web<'_>, u: &Url, site: &str) -> Result<()> {
    if site == "jdloader" {
        if u.scheme() != "jdlist" {
            return Err(Error::Unsupported);
        }
        let data = b64(u.as_str().split_once("://").ok_or(Error::InvalidUrl)?.1)?;
        for target in extract_plaintext_urls(&decode(&data), None) {
            w.add(Entry::new(target));
        }
        return Ok(());
    }
    let payload = hex(u.fragment().map_or_else(|| leaf(u), |v| v))?;
    let v: Value = serde_json::from_slice(&payload).map_err(|_| Error::Protocol)?;
    if site == "dummydirect.jdownloader.org" {
        if ["postData", "cookies"]
            .iter()
            .any(|k| v[k].as_str().is_some_and(|s| !s.is_empty()))
            || v["method"]
                .as_str()
                .is_some_and(|m| m.eq_ignore_ascii_case("POST"))
        {
            return Err(Error::Unsupported);
        }
        let url = absolute(v["url"].as_str().ok_or(Error::Protocol)?)?;
        w.add(
            Entry::new(url)
                .with_size(v["size"].as_u64())
                .with_name(v["name"].as_str().map(str::to_owned))
                .with_referer(v["referer"].as_str().and_then(|s| parse_http_url(s, None))),
        );
        return Ok(());
    }
    let key = if let Some(js) = v["jk"].as_str() {
        first(rx!(r#"^\s*function\s+f\s*\(\s*\)\s*\{\s*return\s*["']([a-f0-9]{32})["'];?\s*\}\s*;?\s*$"#),js).ok_or(Error::Unsupported)?
    } else {
        v["k"].as_str().ok_or(Error::Protocol)?
    };
    let key: [u8; 16] = hex(key)?.try_into().map_err(|_| Error::Protocol)?;
    let raw = v["crypted"]
        .as_str()
        .ok_or(Error::Protocol)?
        .trim()
        .replace(char::is_whitespace, "+");
    let mut data = STANDARD.decode(raw).map_err(|_| Error::Protocol)?;
    aes::decrypt(&key, &mut data, Some(key))?;
    let plain = std::str::from_utf8(&data).map_err(|_| Error::Protocol)?;
    w.package = v["package"].as_str().map(str::to_owned);
    let referer = v["source"]
        .as_str()
        .and_then(|s| parse_http_url(&percent_decode_str(s).decode_utf8_lossy(), None));
    for line in plain.trim_matches(char::is_control).lines() {
        if let Some(target) = parse_http_url(line, None) {
            w.add(Entry::new(target).with_referer(referer.clone()));
        }
    }
    Ok(())
}
