use jd_form::entities;
use reqwest::Url;
use std::{cell::Cell, collections::HashSet, fmt};

const MAX_INPUT: usize = 1 << 20;
const MAX_URL: usize = 8192;
const MAX_CANDIDATES: usize = 4096;
const MAX_RESOLVED: usize = 4 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InputTooLarge,
    InvalidBase,
    LimitExceeded,
    NoFiles,
    NoMedia,
    InvalidIntermediate,
    DynamicOnly,
    Service,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InputTooLarge => "link input exceeds size limit",
            Self::InvalidBase => "invalid link base URL",
            Self::NoFiles => "no file pages found in album",
            Self::NoMedia => "no supported public Bunkr media link on this page",
            Self::InvalidIntermediate => "invalid or conflicting Bunkr intermediate links",
            Self::DynamicOnly => "dynamic Bunkr download unsupported: no static public media link",
            Self::Service => "Bunkr download service unavailable or invalid response",
            Self::LimitExceeded => "link extraction limit exceeded",
        })
    }
}

impl std::error::Error for Error {}

fn parse(value: &str, base: Option<&Url>) -> Option<Url> {
    if value.is_empty() || value.starts_with('#') || value.contains('\\') {
        return None;
    }
    let absolute = value.split(['/', '#', '?']).next()?.contains(':');
    let authority = if absolute {
        value.split_once("://")?.1
    } else {
        value.strip_prefix("//").unwrap_or_default()
    };
    if authority.split(['/', '#', '?']).next()?.ends_with(':') {
        return None;
    }
    let violation = Cell::new(false);
    let mut url = Url::options()
        .base_url(if absolute { None } else { base })
        .syntax_violation_callback(Some(&|_| violation.set(true)))
        .parse(value)
        .ok()?;
    if violation.get()
        || !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    if url.query().is_some() {
        return crate::googledrive::canonical(&url)
            .or_else(|| crate::mediafire::canonical(&url))
            .or_else(|| crate::rapidgator::canonical(&url))
            .or_else(|| crate::k2s::canonical(&url))
            .or_else(|| crate::templates::canonical(&url))
            .or_else(|| crate::hosts::canonical(&url));
    }
    if !crate::pixeldrain::has_selected_item(&url) && !crate::pixeldrain::is_alt_album(&url) {
        url.set_fragment(None);
    }
    Some(url)
}

#[derive(Default)]
struct Links {
    seen: HashSet<Url>,
    ordered: Vec<Url>,
    candidates: usize,
    resolved: usize,
}

impl Links {
    fn add(&mut self, raw: &str, base: Option<&Url>, html: bool) -> Result<(), Error> {
        self.candidates += 1;
        if self.candidates > MAX_CANDIDATES || raw.len() > MAX_URL {
            return Err(Error::LimitExceeded);
        }
        let decoded;
        let value = if html && raw.contains('&') {
            let normalized = raw
                .replace("&quest;", "?")
                .replace("&colon;", ":")
                .replace("&commat;", "@")
                .replace("&sol;", "/")
                .replace("&num;", "#");
            let Ok(text) = entities::try_decode(&normalized) else {
                return Ok(());
            };
            decoded = text;
            &decoded
        } else {
            raw
        };
        if let Some(url) = parse(value, base) {
            self.resolved += url.as_str().len();
            if url.as_str().len() > MAX_URL || self.resolved > MAX_RESOLVED {
                return Err(Error::LimitExceeded);
            }
            if self.seen.insert(url.clone()) {
                self.ordered.push(url);
            }
        }
        Ok(())
    }

    fn text(&mut self, text: &str, base: Option<&Url>, html: bool) -> Result<(), Error> {
        for line in text.lines().map(str::trim) {
            for word in line.split_whitespace() {
                let token = word
                    .trim_start_matches(['(', '[', '{', '"', '\'', '`', '<'])
                    .trim_end_matches(['.', ',', '!', '}', '"', '\'', '`', '>']);
                let token = if token.ends_with(')') && !token.contains('(') {
                    token.trim_end_matches(')')
                } else {
                    token
                };
                let absolute = token
                    .get(..7)
                    .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
                    || token
                        .get(..8)
                        .is_some_and(|s| s.eq_ignore_ascii_case("https://"));
                let relative = base.is_some()
                    && (token.starts_with('/')
                        || token.starts_with("./")
                        || token.starts_with("../")
                        || (!html && word == line && token.contains(['/', '.'])));
                if absolute || relative {
                    self.add(token, base, html)?;
                }
            }
        }
        Ok(())
    }

    fn attributes(
        &mut self,
        mut attrs: &str,
        base: Option<&Url>,
        anchors: bool,
    ) -> Result<(), Error> {
        while !attrs.is_empty() {
            attrs = attrs.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
            let end = attrs
                .find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '='))
                .unwrap_or(attrs.len());
            let name = &attrs[..end];
            attrs = attrs[end..].trim_start();
            let Some(rest) = attrs.strip_prefix('=') else {
                continue;
            };
            attrs = rest.trim_start();
            let value;
            if let Some(quote @ ('\'' | '"')) = attrs.chars().next() {
                let Some((quoted, rest)) = attrs[1..].split_once(quote) else {
                    break;
                };
                value = quoted;
                attrs = rest;
            } else {
                let end = attrs.find(char::is_whitespace).unwrap_or(attrs.len());
                value = &attrs[..end];
                attrs = &attrs[end..];
            }
            if name.eq_ignore_ascii_case("href") || (!anchors && name.eq_ignore_ascii_case("src")) {
                self.add(value.trim(), base, true)?;
            }
        }
        Ok(())
    }
}

fn tag_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    for (i, ch) in rest.char_indices() {
        match quote {
            Some(q) if q == ch => quote = None,
            None if matches!(ch, '"' | '\'') => quote = Some(ch),
            None if ch == '>' => return Some(i),
            _ => (),
        }
    }
    None
}

pub fn extract(input: &str, base: Option<&Url>) -> Result<Vec<Url>, Error> {
    scan(input, base, false)
}

fn bunkr_origin(url: &Url, host: &str) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some(host)
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

pub const MIRRORS: [&str; 16] = [
    "bunkr.cr",
    "bunkr.si",
    "bunkr.la",
    "bunkr.su",
    "bunkr.ru",
    "bunkr.is",
    "bunkr.ws",
    "bunkr.ph",
    "bunkr.ps",
    "bunkr.fi",
    "bunkr.ac",
    "bunkr.sk",
    "bunkr.pk",
    "bunkr.ax",
    "bunkr.black",
    "bunkr.media",
];

fn mirror(url: &Url) -> bool {
    url.host_str().is_some_and(|host| {
        let host = host.strip_prefix("www.").unwrap_or(host);
        MIRRORS.contains(&host)
    }) && url.scheme() == "https"
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

fn bunkr_id<'a>(url: &'a Url, prefixes: &[&str]) -> Option<&'a str> {
    if !mirror(url) {
        return None;
    }
    let path = url.path().strip_suffix('/').unwrap_or_else(|| url.path());
    prefixes
        .iter()
        .find_map(|prefix| path.strip_prefix(prefix))
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
                && !id.starts_with('.')
        })
}

const ALBUM: [&str; 1] = ["/a/"];
const FILE: [&str; 4] = ["/f/", "/v/", "/i/", "/d/"];

#[must_use]
pub fn is_album(url: &Url) -> bool {
    bunkr_id(url, &ALBUM).is_some()
}

#[must_use]
pub fn is_file_page(url: &Url) -> bool {
    bunkr_id(url, &FILE).is_some()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    let (prefix, id) = bunkr_id(url, &ALBUM)
        .map(|id| ("a", id))
        .or_else(|| bunkr_id(url, &FILE).map(|id| ("f", id)))?;
    Url::parse(&format!("https://bunkr.cr/{prefix}/{id}")).ok()
}

#[must_use]
pub fn advanced(album: &Url) -> Option<Url> {
    let mut url = canonical(album).filter(|_| is_album(album))?;
    url.set_host(album.host_str()).ok()?;
    url.set_query(Some("advanced=1"));
    Some(url)
}

fn quote_keys(script: &str) -> String {
    let mut out = String::with_capacity(script.len() + 64);
    let mut rest = script;
    while let Some(pos) = rest.find(['{', ',']) {
        let (head, tail) = rest.split_at(pos + 1);
        out.push_str(head);
        let trimmed = tail.trim_start();
        let key_len = trimmed
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(trimmed.len());
        if key_len > 0 && trimmed[key_len..].trim_start().starts_with(':') {
            out.push('"');
            out.push_str(&trimmed[..key_len]);
            out.push('"');
            rest = &trimmed[key_len..];
        } else {
            rest = tail;
        }
    }
    out.push_str(rest);
    out.replace("\\'", "'")
}

fn album_files(input: &str, base: &Url) -> Option<Result<Vec<Url>, Error>> {
    let start = input.find("window.albumFiles")?;
    let rest = &input[start + "window.albumFiles".len()..];
    let rest = rest.trim_start().strip_prefix('=')?;
    let script = &rest[..rest.find("</script")?];
    let end = script.rfind(']')?;
    let parsed: Vec<serde_json::Value> = serde_json::from_str(&quote_keys(&script[..=end])).ok()?;
    let host = base.host_str()?;
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for item in parsed {
        let slug = match &item["slug"] {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => return Some(Err(Error::NoFiles)),
        };
        let Some(url) = Url::parse(&format!("https://{host}/f/{slug}"))
            .ok()
            .filter(is_file_page)
            .and_then(|u| canonical(&u))
        else {
            continue;
        };
        if seen.insert(url.clone()) {
            files.push(url);
        }
        if files.len() > MAX_CANDIDATES {
            return Some(Err(Error::LimitExceeded));
        }
    }
    Some(if files.is_empty() {
        Err(Error::NoFiles)
    } else {
        Ok(files)
    })
}

pub fn album(input: &str, base: &Url) -> Result<Vec<Url>, Error> {
    if !is_album(base) {
        return Err(Error::InvalidBase);
    }
    if input.len() > MAX_INPUT {
        return Err(Error::InputTooLarge);
    }
    if let Some(files) = album_files(input, base) {
        return files;
    }
    let mut seen = HashSet::new();
    let urls: Vec<Url> = scan(input, Some(base), true)?
        .iter()
        .filter(|url| is_file_page(url))
        .filter_map(canonical)
        .filter(|url| seen.insert(url.clone()))
        .collect();
    if urls.is_empty() {
        return Err(Error::NoFiles);
    }
    Ok(urls)
}

fn scan(input: &str, base: Option<&Url>, anchors: bool) -> Result<Vec<Url>, Error> {
    if input.len() > MAX_INPUT {
        return Err(Error::InputTooLarge);
    }
    if let Some(url) = base
        && (url.as_str().len() > MAX_URL || parse(url.as_str(), None).is_none())
    {
        return Err(Error::InvalidBase);
    }
    let mut links = Links::default();
    let mut remaining = input.trim_start_matches('\u{feff}');
    let mut html = false;
    while let Some((text, rest)) = remaining.split_once('<') {
        if !anchors {
            links.text(text, base, html)?;
        }
        remaining = rest;
        if let Some(comment) = rest.strip_prefix("!--") {
            remaining = comment.split_once("-->").map_or("", |(_, tail)| tail);
            continue;
        }
        if rest.starts_with(['/', '!', '?']) {
            remaining = rest.split_once('>').map_or("", |(_, tail)| tail);
            continue;
        }
        let name_end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let name = &rest[..name_end];
        if name.is_empty() || rest[name_end..].starts_with(':') {
            continue;
        }
        let Some(end) = tag_end(rest) else {
            remaining = "";
            break;
        };
        html = true;
        remaining = &rest[end + 1..];
        if name.eq_ignore_ascii_case("script") || name.eq_ignore_ascii_case("style") {
            let close = format!("</{name}");
            remaining = remaining
                .match_indices('<')
                .find_map(|(i, _)| {
                    let tail = &remaining[i..];
                    tail.get(..close.len())?
                        .eq_ignore_ascii_case(&close)
                        .then_some(tail)
                })
                .unwrap_or("");
        } else if !name.eq_ignore_ascii_case("base") && (!anchors || name.eq_ignore_ascii_case("a"))
        {
            links.attributes(&rest[name_end..end], base, anchors)?;
        }
    }
    if !anchors {
        links.text(remaining, base, html)?;
    }
    Ok(links.ordered)
}

const DOWNLOAD_HOST: &str = "dl.bunkr.cr";

pub(crate) fn is_intermediate(url: &Url) -> bool {
    bunkr_origin(url, DOWNLOAD_HOST)
        && url
            .path()
            .strip_prefix("/file/")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn bunkr_html(input: &str, base: &Url) -> Result<scraper::Html, Error> {
    if base.as_str().len() > MAX_URL {
        return Err(Error::InvalidBase);
    }
    if input.len() > MAX_INPUT {
        return Err(Error::InputTooLarge);
    }
    Ok(scraper::Html::parse_document(input))
}

pub fn bunkr_intermediate(input: &str, base: &Url) -> Result<Url, Error> {
    if !is_file_page(base) {
        return Err(Error::InvalidBase);
    }
    let page = bunkr_html(input, base)?;
    let mut target = None;
    let anchors = page
        .tree
        .nodes()
        .filter_map(scraper::ElementRef::wrap)
        .filter(|element| element.value().name() == "a")
        .filter_map(|element| element.attr("href"));
    for (index, href) in anchors.enumerate() {
        if index >= MAX_CANDIDATES || href.len() > MAX_URL {
            return Err(Error::LimitExceeded);
        }
        let url = match Url::parse(href) {
            Ok(url) if url.host_str() == Some(DOWNLOAD_HOST) => url,
            _ if href.to_ascii_lowercase().contains(DOWNLOAD_HOST) => {
                return Err(Error::InvalidIntermediate);
            }
            _ => continue,
        };
        if !is_intermediate(&url)
            || !href.eq_ignore_ascii_case(url.as_str())
            || target.as_ref().is_some_and(|previous| previous != &url)
        {
            return Err(Error::InvalidIntermediate);
        }
        target = Some(url);
    }
    target.ok_or(Error::NoMedia)
}

pub fn bunkr_media(input: &str, base: &Url) -> Result<Url, Error> {
    let intermediate = is_intermediate(base);
    if !intermediate && !is_file_page(base) {
        return Err(Error::InvalidBase);
    }
    let page = bunkr_html(input, base)?;
    let mut fallback = None;
    for element in page.tree.nodes().filter_map(scraper::ElementRef::wrap) {
        let (raw, download) = match element.value().name() {
            "a" if element.attr("download").is_some() => (element.attr("href"), true),
            "a" if element
                .text()
                .any(|text| text.trim().eq_ignore_ascii_case("Enlarge image")) =>
            {
                (element.attr("href"), false)
            }
            "source"
                if element
                    .attr("type")
                    .is_some_and(|mime| mime.eq_ignore_ascii_case("video/mp4")) =>
            {
                (element.attr("src"), false)
            }
            _ => continue,
        };
        let Some(url) = raw
            .filter(|s| s.len() <= MAX_URL)
            .and_then(|s| parse(s.trim(), Some(base)))
        else {
            continue;
        };
        if !media_url(&url) {
            continue;
        }
        if download {
            return Ok(url);
        }
        fallback.get_or_insert(url);
    }
    fallback.ok_or(if intermediate {
        Error::DynamicOnly
    } else {
        Error::NoMedia
    })
}

pub(crate) fn media_url(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if url.scheme() != "https"
        || url.port().is_some()
        || url.as_str().len() > MAX_URL
        || host.split('.').any(str::is_empty)
        || !(host == "bunkr.cr"
            || MIRRORS
                .iter()
                .any(|m| host.strip_suffix(m).is_some_and(|sub| sub.ends_with('.'))))
    {
        return false;
    }
    media_path(url)
}

pub(crate) fn media_path(url: &Url) -> bool {
    let Some(leaf) = url.path_segments().and_then(|mut parts| parts.next_back()) else {
        return false;
    };
    let leaf = leaf.to_ascii_lowercase();
    !matches!(
        leaf.as_str(),
        "maintenance-vid.mp4" | "maintenance-kek-bunkr.webm" | "maintenance.mp4" | "maint.mp4"
    ) && leaf.rsplit_once('.').is_some_and(|(name, ext)| {
        !name.is_empty()
            && matches!(
                ext,
                "mp4"
                    | "webm"
                    | "mov"
                    | "mkv"
                    | "jpg"
                    | "jpeg"
                    | "gif"
                    | "png"
                    | "webp"
                    | "zip"
                    | "rar"
                    | "7z"
                    | "mp3"
                    | "flac"
                    | "pdf"
            )
    })
}
