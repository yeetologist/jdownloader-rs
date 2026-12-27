use super::{
    Error, HeaderMap, HeaderValue, List, Method, Result, Url, Value, Web, aes, checked, id, json,
    number, parse, rows, rx, string, unescape,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::collections::{HashMap, HashSet};

fn raw(u: &Url) -> String {
    let text = unescape(u.as_str());
    if u.scheme() == "mega" {
        text.trim_start_matches("mega:")
            .trim_start_matches('/')
            .to_owned()
    } else if u.scheme() == "chrome" {
        text.strip_prefix("chrome://mega/content/secure.html")
            .unwrap_or_default()
            .to_owned()
    } else {
        text.split_once("://")
            .and_then(|(_, s)| s.split_once('/'))
            .map_or_else(String::new, |(_, s)| s.to_owned())
    }
}
pub(super) fn matches(u: &Url) -> bool {
    let link = raw(u);
    rx!(r"^(?:#F![a-zA-Z0-9]+(?:![\w-]+(?:![a-zA-Z0-9]+)?)?|(?:folder|file|embed)/!?[a-zA-Z0-9]+(?:[#!][\w,-]+(?:/(?:file|folder)/[a-zA-Z0-9]+)?)?)$").is_match(&link)
 || u.scheme()=="mega"&&rx!(r"^f?enc\d*\?[\w-]+$").is_match(&link)
}
pub(super) fn canonical(u: &Url) -> Option<Url> {
    let s = raw(u);
    if u.scheme() == "mega" && s.contains('?') {
        return Some(u.clone());
    }
    let path = if let Some(old) = s.strip_prefix("#F!") {
        let mut it = old.split('!');
        let mut path = format!("folder/{}", it.next()?);
        if let Some(key) = it.next() {
            path.push('#');
            path.push_str(key);
        }
        if let Some(node) = it.next() {
            path.push_str("/folder/");
            path.push_str(node);
        }
        path
    } else {
        s.replace("embed/", "file/")
            .replace("/!", "/")
            .replace('!', "#")
    };
    Url::parse(&format!("https://mega.nz/{path}")).ok()
}
fn bytes(raw: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(
            raw.trim_end_matches('=')
                .replace('+', "-")
                .replace('/', "_"),
        )
        .map_err(|_| Error::Protocol)
}
fn encrypted(u: &Url) -> Result<Url> {
    let host = u.host_str().ok_or(Error::InvalidUrl)?;
    let key = if host.ends_with("enc2") {
        &[
            0xed, 0x1f, 0x4c, 0x20, 0x0b, 0x35, 0x13, 0x98, 0x06, 0xb2, 0x60, 0x56, 0x3b, 0x3d,
            0x38, 0x76, 0xf0, 0x11, 0xb4, 0x75, 0x0f, 0x3a, 0x1a, 0x4a, 0x5e, 0xfd, 0x0b, 0xbe,
            0x67, 0x55, 0x4b, 0x44,
        ]
    } else {
        b"k1o6Al-1kz?!z05yXXXXXXXXXXXXXXXX"
    };
    let iv = [
        0x79, 0xf1, 0x0a, 0x01, 0x84, 0x4a, 0x0b, 0x27, 0xff, 0x5b, 0x2d, 0x4e, 0x0e, 0xd3, 0x16,
        0x3e,
    ];
    let mut plain = bytes(u.query().ok_or(Error::InvalidUrl)?)?;
    aes::decrypt(key, &mut plain, Some(iv))?;
    let pad = *plain.last().ok_or(Error::Protocol)?;
    if !(1..=16).contains(&pad) || !plain.ends_with(&vec![pad; usize::from(pad)]) {
        return Err(Error::Protocol);
    }
    plain.truncate(plain.len() - usize::from(pad));
    let text = String::from_utf8(plain).map_err(|_| Error::Protocol)?;
    let prefix = if host.starts_with('f') { "F" } else { "" };
    parse(&format!("https://mega.nz/#{prefix}{text}"))
}
fn node_name(node: &Value, master: &[u8]) -> Result<String> {
    let encrypted = id(&node["a"])?;
    for part in id(&node["k"])?.split('/') {
        let Some((_, raw)) = part.split_once(':') else {
            continue;
        };
        let Ok(mut key) = bytes(raw) else { continue };
        if !matches!(key.len(), 16 | 32) {
            continue;
        }
        aes::decrypt(master, &mut key, None)?;
        if key.len() == 32 {
            for i in 0..16 {
                key[i] ^= key[i + 16];
            }
            key.truncate(16);
        }
        let mut attrs = bytes(&encrypted)?;
        aes::decrypt(&key, &mut attrs, Some([0; 16]))?;
        if let Ok(s) = std::str::from_utf8(&attrs)
            && let Some(meta) = s.strip_prefix("MEGA")
        {
            return id(&json(meta.trim_end_matches('\0'))?["n"]);
        }
    }
    Err(Error::PasswordRequired)
}
fn directory(
    node: &Value,
    names: &HashMap<String, (String, String)>,
    selected: Option<&str>,
) -> Option<String> {
    let mut parent = node["p"].as_str();
    let mut parts = Vec::new();
    let mut seen = HashSet::new();
    let mut found = selected.is_none() || selected == node["h"].as_str();
    while let Some(key) = parent {
        if !seen.insert(key) {
            return None;
        }
        let Some((name, next)) = names.get(key) else {
            break;
        };
        parts.push(name.as_str());
        if Some(key) == selected {
            found = true;
            break;
        }
        parent = Some(next);
    }
    parts.reverse();
    found.then(|| parts.join("/"))
}
pub(super) fn crawl(web: &mut Web<'_>, u: &Url, out: &mut List<'_>) -> Result<()> {
    if u.scheme() == "mega" {
        out.add(encrypted(u)?, None, None, None);
        return Ok(());
    }
    let Some(folder) = u.path().strip_prefix("/folder/") else {
        let file = u.path().strip_prefix("/file/").ok_or(Error::InvalidUrl)?;
        let key = u
            .fragment()
            .and_then(|s| s.get(..43))
            .ok_or(Error::NotFound)?;
        out.add(
            parse(&format!("https://mega.nz/#!{file}!{key}"))?,
            None,
            None,
            None,
        );
        return Ok(());
    };
    let mut fields = u.fragment().unwrap_or_default().split('/');
    let key = fields
        .next()
        .filter(|s| !s.is_empty())
        .or(out.options.password.as_deref())
        .ok_or(Error::PasswordRequired)?;
    let selected = fields.nth(1);
    let master = bytes(key).map_err(|_| Error::PasswordRequired)?;
    if master.len() != 16 {
        return Err(Error::PasswordRequired);
    }
    let mut api = parse("https://g.api.mega.co.nz/cs?id=1")?;
    api.query_pairs_mut().append_pair("n", folder);
    let mut headers = HeaderMap::new();
    headers.insert("content-type", HeaderValue::from_static("application/json"));
    let method = Method::Post(r#"[{"a":"f","c":"1","r":"1","ca":1}]"#.to_owned());
    let v = json(&checked(web.page_with_headers(method, &api, &headers)?)?.body)?;
    let root = v.get(0).unwrap_or(&v);
    match root.as_i64() {
        Some(-9 | -16) => return Err(Error::NotFound),
        Some(-3 | -4 | -17) => return Err(Error::RateLimited(None)),
        Some(-11) => return Err(Error::Restricted),
        _ => (),
    }
    let nodes = rows(&root["f"])?;
    let mut names = HashMap::new();
    for node in nodes.iter().filter(|n| n["t"] == 1) {
        web.check()?;
        let name = node_name(node, &master)?;
        if out.title.is_none() || node["h"].as_str() == selected {
            out.title = Some(name.clone());
        }
        names.insert(
            id(&node["h"])?,
            (name, string(&node["p"]).unwrap_or_default()),
        );
    }
    for node in nodes.iter().filter(|n| n["t"] == 0) {
        if !out.more() {
            break;
        }
        web.check()?;
        let Some(dir) = directory(node, &names, selected) else {
            continue;
        };
        let mut target = u.clone();
        target.set_fragment(Some(&format!("{key}/file/{}", id(&node["h"])?)));
        out.add(
            target,
            Some(node_name(node, &master)?),
            number(&node["s"]),
            Some(dir),
        );
    }
    Ok(())
}
