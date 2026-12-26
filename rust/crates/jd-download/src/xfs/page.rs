use super::{Error, Flavor, Site};
use crate::hostweb::text::Pattern as Regex;
use crate::hostweb::text::{decode, first, rx, safe_component, size};
use jd_form::DocumentParser;

macro_rules! rxc {
    ($pattern:expr) => {{
        static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| Regex::new($pattern))
    }};
}

pub(super) fn first_owned(re: &Regex, text: &str) -> Option<String> {
    first(re, text).map(str::to_owned)
}

fn dynamic(re: &regex::Regex, text: &str) -> Option<String> {
    re.captures(text)?.get(1).map(|m| m.as_str().to_owned())
}
fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.trim().is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Scan {
    pub name: Option<String>,
    pub size_text: Option<String>,
    pub exact: bool,
}

fn sharebox_name(html: &str, fuid: &str) -> (Option<String>, Option<String>, Option<String>) {
    let quoted = regex::escape(fuid);
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut add = |name: Option<String>| {
        if let Some(name) = nonempty(name) {
            match counts.iter_mut().find(|(n, _)| *n == name) {
                Some(entry) => entry.1 += 1,
                None => counts.push((name, 1)),
            }
        }
    };
    let (mut bytes, mut unit) = (None, None);
    let url_name = regex::Regex::new(&format!(
        r#"(?is)(?:^|=\s*")https?://[^/]+/{quoted}/([^/?]+?)(\.html)?(\s*$|"\s+)"#
    ))
    .ok();
    let boxed = regex::Regex::new(&format!(
        r"(?is){quoted}(?:\.html)?(?:/[^\]]+)?\]([^\x22]+) - \s*(\d+)\[/URL\]"
    ))
    .ok();
    let thumb = rx!(r"\[URL=[^\]]+\]\[IMG\][^\[]+\[/IMG\](.*?)\[/URL\]");
    let unit_re = rx!(r"([\d\.]+ (?:B|KB|MB|GB))(?:\[/URL\]|</a>)");
    for textarea in rx!(r"<textarea[^>]*>(.*?)</textarea>").captures_iter(html) {
        let text = textarea.get(1).map_or("", |m| m.as_str());
        if let Some(re) = &url_name {
            add(dynamic(re, text));
        }
        add(first_owned(thumb, text));
        if let Some(caps) = boxed.as_ref().and_then(|re| re.captures(text)) {
            add(caps.get(1).map(|m| m.as_str().to_owned()));
            bytes = bytes.or_else(|| caps.get(2).map(|m| m.as_str().to_owned()));
        }
        unit = unit.or_else(|| first_owned(unit_re, text));
    }
    let spaces = |s: &str| s.bytes().filter(|b| *b == b' ').count();
    let mut best: Option<&(String, usize)> = None;
    for entry in &counts {
        if best.is_none_or(|b| entry.1 > b.1 || spaces(&entry.0) > spaces(&b.0)) {
            best = Some(entry);
        }
    }
    let best = best.map(|(n, _)| n.clone());
    (best, bytes, unit)
}

fn generic_size(html: &str, unit_pattern: &str) -> Option<String> {
    let cleaned = rx!(r"<title[^>]*>[^<]*</title>").replace_all(html, "REMOVED_TITLE");
    let cleaned = rx!(r"<meta[^>]*>[^<]*</meta>").replace_all(&cleaned, "REMOVED_META");
    let cleaned = rx!(r"<meta[^>]*>").replace_all(&cleaned, "REMOVED_META");
    let re = regex::Regex::new(&format!(
        r#"(?:>\s*|\(\s*|"\s*|\[\s*|\s+)([0-9.]+(?:\s+|&nbsp;)?(?:{unit_pattern}))"#
    ))
    .ok()?;
    let tail = rxc!(r"^(?:ps|/s|\w|\s*Storage|\s*Disk|\s*Space|\s*traffic)");
    re.captures_iter(&cleaned).find_map(|c| {
        let m = c.get(1)?;
        (!tail.is_match(&cleaned[m.end()..])).then(|| m.as_str().to_owned())
    })
}

pub(super) fn scan_generic_size(html: &str) -> Option<String> {
    generic_size(html, "bytes").or_else(|| generic_size(html, "TB|GB|MB|KB"))
}

fn table_info(html: &str, name: &mut Option<String>, unit: &mut Option<String>) {
    if let Some(table) = first(
        rx!(r"<h\d+>\s*Download\s*File\s*</h\d+>\s*<table[^>]*>(.*?)</table>"),
        html,
    ) {
        *name = name
            .take()
            .or_else(|| first_owned(rx!(r"<td>\s*<font[^>]*>\s*(.*?)\s*</font>"), table));
        *unit = unit
            .take()
            .or_else(|| first_owned(rx!(r">\s*Size\s*:\s*([0-9\.]+\s*(?:TB|GB|MB|KB|B))"), table));
    }
    if (name.is_none() || unit.is_none())
        && let Some(table) = first(
            rx!(r"<table[^>]*>.*?<h\d+[^>]*>\s*Download\s*File\s*</h\d+>\s*(.*?)</table>"),
            html,
        )
    {
        *name = name.take().or_else(|| {
            first_owned(
                rx!(r#"<td\s*style\s*=\s*"font[^>]*>\s*(.*?)\s*(?:</|<br)"#),
                table,
            )
        });
        *unit = unit.take().or_else(|| scan_generic_size(table));
    }
}

fn base_name(html: &str, fuid: &str) -> Option<String> {
    let requested = regex::Regex::new(&format!(
        r#"(?is)You have requested.*?https?://(?:www\.)?[^/]+/{}/([^<>"]+)<"#,
        regex::escape(fuid)
    ))
    .ok()
    .and_then(|re| dynamic(&re, html));
    nonempty(requested)
        .or_else(|| {
            nonempty(first_owned(
                rx!(
                    r"<h2>\s*Download File\s*(?:<(?:span|b)[^>]*>)?\s*(.+?)\s*(?:</(?:span|b|h2)>)"
                ),
                html,
            ))
        })
        .or_else(|| {
            rx!(r#"Filename:?\s*(?:<[^>]+>\s*)+?([^<>"]+)"#)
                .captures(html)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_owned())
        })
}

pub(super) fn scan_info(site: &Site, html: &str, fuid: &str, rough: Option<String>) -> Scan {
    let mut name = nonempty(first_owned(
        rx!(r#"name="fname"[^>]*value="([^"]+)""#),
        html,
    ))
    .or_else(|| {
        nonempty(first_owned(
            rx!(r#"class\s*=\s*"dfilename"[^>]*>\s*(?:<div>)?\s*([^<>"]*?)</"#),
            html,
        ))
    })
    .or_else(|| {
        nonempty(first_owned(
            rx!(r#"<div[^>]*id\s*=\s*"dfilename"[^>]*>\s*(?:<div>)?\s*([^<>"]*?)</"#),
            html,
        ))
    });
    let prefer_rough = rough.is_some();
    let mut unit = rough;
    let (boxed, mut bytes, box_unit) = sharebox_name(html, fuid);
    name = boxed.or(name);
    unit = unit.or(box_unit);
    if name.is_none() {
        name = base_name(html, fuid);
    }
    if name.is_none() || (unit.is_none() && bytes.is_none()) {
        table_info(html, &mut name, &mut unit);
    }
    if name.is_none() {
        name = nonempty(first_owned(
            rx!(r"<h4 [^>]*>\s*Download\s*([^<]*?)\s*</h\d+>"),
            html,
        ))
        .or_else(|| {
            nonempty(first_owned(
                rx!(r#"<title>\s*Watch(?:ing)?\s*([^<>"]+)\s*</title>"#),
                html,
            ))
        });
    }
    if bytes.is_none() {
        bytes = first_owned(rx!(r"\((\d+\s*bytes)\)"), html);
    }
    if unit.is_none() && bytes.is_none() {
        unit = first_owned(rx!(r#"id\s*=\s*"fsize[^"]*"\s*>\s*([0-9\.]+\s*[MBTGK]+)\s*<"#), html)
            .or_else(|| first_owned(rx!(r#"class\s*=\s*"statd"\s*>\s*size\s*</span>\s*<span>\s*([0-9\.]+\s*[MBTGK]+)\s*<"#), html));
        if site.size_html && unit.is_none() {
            let mut scan = html.to_owned();
            if let Some(n) = &name {
                scan = scan.replace(n.as_str(), "REMOVED_FILENAME");
            }
            unit = scan_generic_size(&scan);
        }
    }
    let (size_text, exact) = match (prefer_rough, unit, bytes) {
        (true, Some(u), _) => (Some(u), false),
        (_, _, Some(b)) => (Some(b), true),
        (_, u, None) => (u, false),
    };
    let mut scan = Scan {
        name,
        size_text,
        exact,
    };
    overrides(site, html, &mut scan);
    scan
}

fn overrides(site: &Site, html: &str, scan: &mut Scan) {
    match site.flavor {
        Flavor::Uploadrar => {
            if let Some(better) = first_owned(
                rx!(r"<p>\s*size\s*:\s*([0-9\.]+(?:\s+|\&nbsp;)?(?:KB|MB|GB))"),
                html,
            ) {
                scan.size_text = Some(better);
                scan.exact = false;
            }
        }
        Flavor::Lulustream => {
            if let Some(better) = first_owned(rx!(r#"name="og:title" content="([^"]+)""#), html)
                .or_else(|| first_owned(rx!(r#"<h1 class="h5">([^<]+)</h1>"#), html))
            {
                scan.name = Some(better);
            }
        }
        Flavor::Generic | Flavor::Katfile | Flavor::Dood => (),
    }
}

pub(super) fn parse_size(text: &str) -> Option<u64> {
    size(text, Some(true))
}

pub(super) fn clean_name(site: &Site, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let decoded = decode(trimmed);
    let stripped = rx!(r"(</b>|<b>|\.html)").replace_all(&decoded, "");
    let mut name = safe_component(stripped.trim())?;
    if site.video() {
        name = match name.rsplit_once('.') {
            Some((stem, ext)) if ext.eq_ignore_ascii_case("mp4") => format!("{stem}.mp4"),
            Some((stem, ext)) if is_media_ext(ext) => format!("{stem}.mp4"),
            _ => format!("{name}.mp4"),
        };
    }
    Some(name)
}

fn is_media_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4"
            | "mkv"
            | "avi"
            | "flv"
            | "mov"
            | "wmv"
            | "webm"
            | "m4v"
            | "mpg"
            | "mpeg"
            | "3gp"
            | "ts"
    )
}

pub(super) fn truncated(name: &str) -> bool {
    name.ends_with("&#133;") || name.ends_with('\u{2026}')
}

pub(super) fn abuse_name(site: &Site, html: &str) -> Option<String> {
    if site.flavor == Flavor::Uploadrar
        && let Some(name) = first_owned(rx!(r#"name="file_name"[^>]*value="([^"]+)""#), html)
    {
        return Some(name);
    }
    if let Some(src) = rx!(r"<b>Filename\s*:?\s*<[^\n]+</td>").find(html)
        && let Some(name) = first_owned(rx!(r">([^>]+)</td>$"), src.as_str())
    {
        return Some(name);
    }
    first_owned(rx!(r"Filename:\s*</b>([^<]+)</div>"), html)
        .or_else(|| first_owned(rx!(r#"<label[^>]*>\s*Filename\s*</label>\s*<input[^>]*class="form-control form-control-plaintext"[^>]*value="([^"]+)""#), html))
        .or_else(|| first_owned(rx!(r"<label[^>]*>Filename</label>([^<]+)</div>"), html))
}

pub(super) fn abuse_missing(html: &str) -> bool {
    rx!(r">\s*No such file\s*<").is_match(html) || rx!(r"^No such file$").is_match(html)
}

pub(super) fn offline(site: &Site, status: u16, html: &str) -> bool {
    if status == 404 {
        return true;
    }
    let extra = match site.flavor {
        Flavor::Katfile => {
            rx!(r"/404-remove|>\s*The file expired|>\s*The file was deleted by its owner").is_match(html)
        }
        Flavor::Lulustream => rx!(
            r">\s*Oops! Page Not Found|>\s*Sorry, the page you're looking for doesn't exist|>\s*File is no longer available|>\s*No such file|>\s*File Not Found"
        )
        .is_match(html),
        Flavor::Generic | Flavor::Uploadrar | Flavor::Dood => false,
    };
    extra
        || rx!(r"^\s*No such file\s*$").is_match(html)
        || rx!(
            r">\s*(?:[*-]\s*)?(?:File Not Found\s*<|File Deleted\s*<|The file was (?:removed|deleted) by|File has been removed due to copyright issues\s*<|The file expired|Sorry, we can't find the page you're looking for|File could not be found due to expiration or removal by the file owner|The file of the above link no longer exists|video you are looking for is not found|The file you were looking for doesn't exist|File is not? longer available as it)"
        )
        .is_match(html)
        || rx!(r#">[^<>:"]*Reason for deletion:?"#).is_match(html)
        || rx!(r"^File was deleted$").is_match(html)
}

pub(super) fn premium_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("/?op=login&redirect=") || rx!(r".*/login\?redirect=.*").is_match(url)
}

const TEXTS: [&str; 9] = [
    "The file you requested reached max downloads",
    "This file reached max downloads",
    "Available Only for Premium Members",
    "File is available only for Premium users",
    "Please Buy Premium To download",
    "This file is not available for free download",
    "Only Premium user can download this file",
    "This video is available for Premium Users only",
    "This file is available for Premium Users only",
];

pub(super) fn premium_message(site: &Site, url: &str, html: &str) -> Option<String> {
    if site.flavor == Flavor::Katfile {
        if rx!(r">\s*This file is available for Premium").is_match(html) {
            return Some("This file is available for Premium".to_owned());
        }
        if url
            .to_ascii_lowercase()
            .contains("/?op=registration&redirect=")
        {
            return Some("Account required to download this file".to_owned());
        }
    }
    TEXTS
        .iter()
        .find_map(|t| {
            regex::Regex::new(&format!(r"(?is)>(\s*{}[^<]*)", regex::escape(t)))
                .ok()
                .and_then(|re| dynamic(&re, html))
        })
        .or_else(|| first_owned(rx!(r">((?:\s*Sorry\s*,)?\s*This file (?:can|only can|can only) be downloaded by[^<]+)"), html))
        .or_else(|| first_owned(rx!(r">\s*(You can download files up to \d+ [^<]*)"), html))
        .map(|m| decode(&m).trim().to_owned())
}

pub(super) fn premium_only(site: &Site, url: &str, html: &str) -> bool {
    premium_url(url) || premium_message(site, url, html).is_some()
}

pub(super) fn password(html: &str) -> bool {
    rx!(r"<br>\s*<b>\s*Passwor(?:d|t)\s*:?\s*</b>\s*(?:<input|</div)").is_match(html)
}

fn wait_from(text: &str) -> u64 {
    let unit = |re: &Regex| first(re, text).map(|v| v.parse::<u64>().unwrap_or(u64::MAX));
    let (d, h, m, s) = (
        unit(rx!(r"\s*(\d+)\s*days?")),
        unit(rx!(r"\s*(\d+)\s*hours?")),
        unit(rx!(r"\s*(\d+)\s*minutes?")),
        unit(rx!(r"\s*(\d+)\s*seconds?")),
    );
    if d.is_none() && h.is_none() && m.is_none() && s.is_none() {
        return 3600;
    }
    [(d, 86_400), (h, 3600), (m, 60), (s, 1)]
        .into_iter()
        .fold(1u64, |total, (n, scale)| {
            total.saturating_add(n.unwrap_or(0).saturating_mul(scale))
        })
}

fn limits(html: &str) -> Result<(), Error> {
    let precise = first_owned(
        rx!(r"((?:You have reached the download(?:\-| )limit|You have to wait)[^<>]+)"),
        html,
    )
    .or_else(|| {
        first_owned(
            rx!(r"Download limit reached.\s*Please wait\s*(.*?)\s*before your next download"),
            html,
        )
    });
    if let Some(text) = precise {
        return Err(Error::RateLimited(wait_from(&text)));
    }
    if rx!(r">\s*You have reached the maximum limit \d+ files in \d+ hours").is_match(html) {
        return Err(Error::RateLimited(15 * 60));
    }
    if html
        .to_ascii_lowercase()
        .contains("you're using all download slots for ip")
    {
        return Err(Error::RateLimited(5 * 60));
    }
    if html
        .to_ascii_lowercase()
        .contains("error happened when generating download link")
    {
        return Err(Error::Unavailable(10 * 60));
    }
    Ok(())
}

pub(super) fn challenge(html: &str) -> bool {
    crate::providers::detection::detect_page_challenge(0, None, html).is_some()
        || matches!(
            crate::providers::detection::detect_embedded_captcha(None, html),
            Some(crate::providers::detection::DetectionKind::Turnstile)
        )
}

pub(super) fn check_errors(site: &Site, status: u16, url: &str, html: &str) -> Result<(), Error> {
    if rx!(r">\s*Wrong (?:password|captcha)").is_match(html) {
        return Err(Error::Unavailable(5 * 60));
    }
    if rx!(r">\s*Skipped countdown\s*<").is_match(html) {
        return Err(Error::Refused);
    }
    if challenge(html) {
        return Err(Error::Captcha);
    }
    limits(html)?;
    if premium_message(site, url, html).is_some() || premium_url(url) {
        return Err(Error::Premium);
    }
    if rx!(r">\s*Expired download session").is_match(html) {
        return Err(Error::Unavailable(10 * 60));
    }
    if rx!(r">\s*This server is in maintenance mode").is_match(html)
        || rx!(r">\s*Technical Maintenance\s*<").is_match(html)
    {
        return Err(Error::Unavailable(30 * 60));
    }
    if offline(site, status, html) {
        return Err(Error::Missing);
    }
    if rx!(r">\s*Video is processing now").is_match(html) {
        return Err(Error::Unavailable(10 * 60));
    }
    if rx!(r">\s*Downloads disabled for this file|>\s*Downloads are disabled for your country|>\s*File was locked by administrator").is_match(html) {
        return Err(Error::Refused);
    }
    if rx!(r">\s*Couldn't generate direct link").is_match(html) {
        return Err(Error::Unavailable(5 * 60));
    }
    status_error(status).map_or(Ok(()), Err)
}

pub(super) fn status_error(status: u16) -> Option<Error> {
    match status {
        429 => Some(Error::RateLimited(300)),
        503 => Some(Error::RateLimited(15 * 60)),
        400..=599 => Some(Error::Unavailable(300)),
        _ => None,
    }
}

pub(super) fn server_error(body: &str) -> Option<Error> {
    if rx!(r"^(?:No file|error_nofile|Not Found|No such file)$").is_match(body)
        || rx!(r"(?:^File Not Found$|<h1>404 Not Found</h1>)").is_match(body)
    {
        return Some(Error::Unavailable(30 * 60));
    }
    if rx!(r"^(?:Wrong IP|Expired)$").is_match(body) {
        return Some(Error::Unavailable(2 * 3600));
    }
    None
}

pub(super) fn last_resort(html: &str) -> Error {
    if first(
        rx!(r#"class="[^"]*(?:err|alert-danger)[^"]*"[^>]*>([^<]+)<"#),
        html,
    )
    .is_some_and(|t| !t.trim().is_empty())
        || first(rx!(r#"id="over_player_msg"[^>]*?>([^<>"]+)<"#), html).is_some()
    {
        return Error::Refused;
    }
    if html.trim().is_empty() {
        return Error::Invalid;
    }
    if html.len() <= 100 && !rx!(r"<html").is_match(html) {
        return Error::Refused;
    }
    Error::Unsupported
}

pub(super) fn wait_seconds(site: &Site, html: &str) -> Option<u64> {
    if site.flavor == Flavor::Katfile
        && let Some(tenths) = first(rxc!(r"var estimated_time = (\d+)"), html)
            .map(|v| v.parse::<u64>().unwrap_or(u64::MAX))
    {
        return Some(tenths / 10);
    }
    first(
        rx!(r#"id=(?:"|')countdown_str(?:"|')[^>]*>[^<>]*<span id=[^>]*>\s*(\d+)\s*</span>"#),
        html,
    )
    .or_else(|| first(rx!(r#"class="seconds"[^>]*>\s*(\d+)\s*</span>"#), html))
    .or_else(|| first(rx!(r#"class="seconds"[^>]*>\s*(\d+)\s*<"#), html))
    .or_else(|| first(rx!(r#"id="seconds"[^>]*>\s*(\d+)\s*<"#), html))
    .map(|v| v.parse().unwrap_or(u64::MAX))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FormData {
    pub action: Option<String>,
    pub fields: Vec<(String, String)>,
    pub html: String,
}

impl FormData {
    pub(super) fn put(&mut self, key: &str, value: &str) {
        match self.fields.iter_mut().find(|(k, _)| k == key) {
            Some(field) => value.clone_into(&mut field.1),
            None => self.fields.push((key.to_owned(), value.to_owned())),
        }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub(super) fn body(&self) -> String {
        let mut body = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in &self.fields {
            body.append_pair(key, value);
        }
        body.finish()
    }
}

fn forms(html: &str) -> Vec<FormData> {
    let Ok(parser) = DocumentParser::new() else {
        return Vec::new();
    };
    parser
        .forms(html)
        .unwrap_or_default()
        .into_iter()
        .map(|form| {
            let named = form
                .properties
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("name"))
                .map(|(_, v)| v.clone());
            let decode_field = |raw: &str| {
                url::form_urlencoded::parse(format!("k={raw}").as_bytes())
                    .next()
                    .map(|(_, v)| v.into_owned())
                    .unwrap_or_default()
            };
            let mut fields: Vec<(String, String)> = form
                .fields
                .iter()
                .filter(|p| !p.field.disabled)
                .filter_map(|p| {
                    Some((
                        decode_field(p.field.key.as_deref()?),
                        decode_field(p.field.value.as_deref().unwrap_or_default()),
                    ))
                })
                .collect();
            if let Some(name) = named {
                fields.push(("\u{0}name".to_owned(), name));
            }
            FormData {
                action: form.action,
                fields,
                html: form.html,
            }
        })
        .collect()
}

fn strip_meta(mut form: FormData) -> FormData {
    form.fields.retain(|(k, _)| !k.starts_with('\u{0}'));
    form
}

pub(super) fn download1(site: &Site, html: &str, page_url: &str) -> Option<FormData> {
    if let Some(form) = forms(html)
        .into_iter()
        .find(|f| f.get("op") == Some("download1"))
    {
        let mut form = strip_meta(form);
        form.fields.retain(|(k, _)| k != "method_premium");
        if form.get("method_free").is_none_or(str::is_empty) {
            let value = first_owned(rx!(r#""method_free" value="([^<>"]+)""#), &form.html)
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| "Free Download".to_owned());
            form.fields.retain(|(k, _)| k != "method_free");
            form.put("method_free", &value);
        }
        return Some(form);
    }
    if site.flavor != Flavor::Katfile {
        return None;
    }
    let var = |name: &str| {
        regex::Regex::new(&format!(r#"(?is)var\s+{name}\s*=\s*"([^"]*)""#))
            .ok()
            .and_then(|re| dynamic(&re, html))
    };
    let id = var("FILE_ID")?;
    let mut form = FormData {
        action: Some(page_url.to_owned()),
        fields: Vec::new(),
        html: String::new(),
    };
    form.put("op", "download1");
    form.put("usr_login", &var("USR_LOGIN").unwrap_or_default());
    form.put("id", &id);
    form.put("fname", &var("FNAME").unwrap_or_default());
    form.put("referer", &var("REFERER").unwrap_or_default());
    form.put("method_free", "1");
    Some(form)
}

fn uuid_v4() -> Option<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).ok()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    Some(format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0],
        b[1],
        b[2],
        b[3],
        b[4],
        b[5],
        b[6],
        b[7],
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    ))
}

pub(super) fn download2(site: &Site, html: &str) -> Option<FormData> {
    let all = forms(html);
    let found = all
        .iter()
        .find(|f| {
            f.html.contains("method_") && f.get("op").is_some_and(|op| op.contains("download"))
        })
        .or_else(|| all.iter().find(|f| f.get("\u{0}name") == Some("F1")))
        .or_else(|| all.iter().find(|f| f.get("op") == Some("download2")))?;
    let mut form = strip_meta(found.clone());
    if form.get("adblock_detected").is_some_and(str::is_empty) {
        form.put("adblock_detected", "0");
    }
    if site.flavor == Flavor::Katfile
        && form.get("device_id").is_none()
        && let Some(id) = uuid_v4()
    {
        form.put("device_id", &id);
    }
    Some(form)
}

pub(super) fn official_form(html: &str) -> Option<FormData> {
    forms(html)
        .into_iter()
        .find(|f| f.get("op") == Some("download_orig"))
        .map(strip_meta)
}

pub(super) fn captcha(_site: &Site, form: &str, html: &str) -> bool {
    crate::providers::detection::detect_embedded_captcha(Some(form), html).is_some()
}

const DL: &str = r"(?:\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}|[A-Za-z0-9\-\.]*)(?::(?:\d+)?)?/(?:files|d|cgi\-bin/dl\.cgi|dl)/(?:\d+/)?[a-z0-9]+/";

pub(super) fn dllink(site: &Site, html: &str, current: &str) -> Option<String> {
    let patterns: [&Regex; 6] = [
        rxc!(&format!(r#""(https?://{DL}[^<>"/]*)""#)),
        rxc!(&format!(r#"(https?://{DL}[^<>"/']*)'\s*\)\s*;"#)),
        rxc!(&format!(r#"(https?://{DL}[^<>"'/]*)"#)),
        rxc!(r#"href="(https?://[^"]+)"[^>]*>\s*(?:<i[^>]*>[^>]*/i>)?\s*Direct Download Link"#),
        rxc!(r#"href="(https?://[^"]+)"[^>]*>\s*(?:<i[^>]*>[^>]*/i>)?\s*Lancer le téléchargement"#),
        rxc!(r#"href="(https?://[^"]+)"[^>]*>\s*<i[^>]*class\s*=\s*"[^"]*fa-download[^"]*""#),
    ];
    let found = patterns
        .iter()
        .filter_map(|re| first(re, html))
        .find(|link| *link != current)
        .map(|link| link.replace("&amp;", "&"))?;
    match site.flavor {
        Flavor::Uploadrar if download2(site, html).is_some() => None,
        Flavor::Lulustream if found.to_ascii_lowercase().contains(".m3u8") => None,
        _ => Some(found),
    }
}

pub(super) const QUALITIES: [(char, u8); 5] =
    [('l', 20), ('n', 40), ('h', 60), ('o', 80), ('x', 100)];

pub(super) fn variants(html: &str) -> Vec<super::Variant> {
    let links: Vec<&str> = rx!(r"(/d/[a-z0-9]{12}_[a-z])")
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    let rows: Vec<(String, String)> = rx!(r">\s*(\d+x\d+), (\d+(?:\.\d{1,2})?,? [A-Za-z]{1,5})")
        .captures_iter(html)
        .filter_map(|c| Some((c.get(1)?.as_str().to_owned(), c.get(2)?.as_str().to_owned())))
        .collect();
    let paired = rows.len() == links.len();
    let mut out: Vec<super::Variant> = Vec::new();
    for (i, link) in links.iter().enumerate() {
        let Some(quality) = link.chars().last().map(|c| c.to_ascii_lowercase()) else {
            continue;
        };
        if !QUALITIES.iter().any(|(q, _)| *q == quality) || out.iter().any(|v| v.quality == quality)
        {
            continue;
        }
        let row = paired.then(|| rows.get(i)).flatten();
        let size_text = row.map(|(_, s)| s.replace(',', ""));
        out.push(super::Variant {
            quality,
            resolution: row.map(|(r, _)| r.clone()),
            size: size_text.as_deref().and_then(parse_size),
            size_text,
            path: (*link).to_owned(),
        });
    }
    out
}

pub(super) fn best(variants: &[super::Variant]) -> Option<&super::Variant> {
    let rank = |q: char| {
        QUALITIES
            .iter()
            .find(|(c, _)| *c == q)
            .map_or(0, |(_, r)| *r)
    };
    variants.iter().max_by_key(|v| rank(v.quality))
}

pub(super) fn folder_title(html: &str) -> Option<String> {
    first_owned(rx!(r"Files in\s+([^<]+?)\s+folder[^<]*</"), html)
        .or_else(|| {
            rx!(r"Files of(\s+[a-zA-Z0-9]+: )?\s*([^<>]+?)\s+folder[^<>]*(?:<|>)")
                .captures(html)
                .and_then(|c| c.get(2))
                .map(|m| m.as_str().to_owned())
        })
        .or_else(|| first_owned(rx!(r"Files\s+in\s+folder\s+([^<]+?)\s*</"), html))
        .or_else(|| first_owned(rx!(r"<title>\s*([^<]+?)\s+folder\s*</title>"), html))
        .or_else(|| first_owned(rx!(r"<h1.*?</i>\s*([^<]+?)\s*</h1>"), html))
        .or_else(|| first_owned(rxc!(r"<H1>\s*([^<]+?)\s*</H1>"), html))
        .map(|t| decode(&t))
}

pub(super) fn folder_name_from_url(path: &str) -> Option<String> {
    first_owned(
        rx!(r"(?:folder/\d+/|f/[a-z0-9]+/|go/[a-z0-9]+/)[^/]+/(.+)"),
        path,
    )
    .or_else(|| {
        rx!(r"/(?:folder|f|go)/([a-z0-9]+)")
            .captures(path)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned())
    })
    .or_else(|| first_owned(rx!(r"users/[a-z0-9_]+/[^/]+/(.+)"), path))
    .or_else(|| first_owned(rx!(r"users/[a-z0-9_]+/(.+)"), path))
    .or_else(|| first_owned(rx!(r"/users/([^/]+)"), path))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    pub url: String,
    pub id: String,
    pub name: Option<String>,
    pub size_text: Option<String>,
}

fn file_links(html: &str, host: &str) -> Vec<String> {
    let lower = host.to_ascii_lowercase();
    let bare = lower.strip_prefix("www.").unwrap_or(&lower);
    let mut out = Vec::new();
    let pattern = format!(
        r#"(?is)href=(?:"(https?://(?:www\.)?{h}/[a-z0-9]{{12}}(?:\.html|/[^"]*?)?)"|'(https?://(?:www\.)?{h}/[a-z0-9]{{12}}(?:\.html|/[^']*?)?)')"#,
        h = regex::escape(bare)
    );
    if let Ok(re) = regex::Regex::new(&pattern) {
        for caps in re.captures_iter(html) {
            if let Some(m) = caps.get(1).or_else(|| caps.get(2)) {
                out.push(m.as_str().to_owned());
            }
        }
    }
    out
}

fn snippets(html: &str) -> (String, Vec<String>) {
    let cleaned = rx!(r"</?font[^>]*>").replace_all(html, "");
    let cleaned = rx!(r"</?b[^>]*>").replace_all(&cleaned, "").into_owned();
    let mut out = Vec::new();
    for re in [
        rx!(r"(<TR>\s*<TD[^>]*>.*?</TD>\s*</TR>)"),
        rx!(r"(<TD[^>]*>.*?</TD>\s*</TR>)"),
        rx!(r"(<TD[^>]*>.*?</TD>)"),
    ] {
        out.extend(
            re.captures_iter(&cleaned)
                .filter_map(|c| c.get(1).map(|m| m.as_str().to_owned())),
        );
    }
    (cleaned, out)
}

fn row_info(
    snippet: Option<&str>,
    id: &str,
    link: &str,
    html: &str,
) -> (Option<String>, Option<String>) {
    let Some(snippet) = snippet else {
        let re = regex::Regex::new(&format!(r#"(?is){}">([^<]+)</a>"#, regex::escape(link))).ok();
        return (re.and_then(|re| dynamic(&re, html)), None);
    };
    let name = first_owned(
        rx!(r#"target="_blank">\s*([^<>"]+)\s*</(?:a|td)>"#),
        snippet,
    )
    .or_else(|| {
        regex::Regex::new(&format!(
            r#"(?is){}(?:/.*\.html)?[^>]*>(?:<img[^>]*>)?\s*([^<>"]+)\s*</(?:a|td)>"#,
            regex::escape(id)
        ))
        .ok()
        .and_then(|re| dynamic(&re, snippet))
    });
    let size = first_owned(rx!(r"([\d\.]+ (?:KB|MB|GB))"), snippet)
        .or_else(|| first_owned(rx!(r"([\d\.]+ B)"), snippet));
    (name, size)
}

pub(super) fn folder_rows(
    html: &str,
    host: &str,
    seen: &mut std::collections::HashSet<String>,
) -> Vec<Row> {
    let links = file_links(html, host);
    let id_re = rx!(r"https?://[^/]+/([a-z0-9]{12})");
    let name_re = rx!(r"[a-z0-9]{12}/(.+)\.html$");
    if links.is_empty() {
        return Vec::new();
    }
    let (cleaned, mut cells) = snippets(html);
    let mut rows = Vec::new();
    for link in links {
        let Some(id) = first_owned(id_re, &link) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let mut snippet = cells
            .iter()
            .position(|c| c.contains(&id))
            .map(|i| cells.remove(i));
        if snippet.is_none() {
            snippet = regex::Regex::new(&format!(
                r"(?is)<tr>\s*<td>\s*<a[^<]*{}.*</td>\s*</tr>",
                regex::escape(&id)
            ))
            .ok()
            .and_then(|re| re.find(&cleaned).map(|m| m.as_str().to_owned()))
            .or_else(|| {
                regex::Regex::new(&format!(r"(?is)<TD>.*{}.*</TD>", regex::escape(&id)))
                    .ok()
                    .and_then(|re| re.find(&cleaned).map(|m| m.as_str().to_owned()))
            });
        }
        let (html_name, size_text) = row_info(snippet.as_deref(), &id, &link, html);
        let url_name = first_owned(name_re, &link).and_then(|n| crate::hostweb::text::url_name(&n));
        let name = match html_name {
            Some(n)
                if truncated(&n)
                    && url_name
                        .as_ref()
                        .is_some_and(|u| u.len() > decode(&n).trim().len()) =>
            {
                url_name
            }
            Some(n) => Some(decode(&n).trim().to_owned()),
            None => url_name,
        };
        rows.push(Row {
            url: link,
            id,
            name: name.filter(|n| !n.is_empty()),
            size_text,
        });
    }
    rows
}

pub(super) fn subfolder_links(html: &str, host: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let lower = host.to_ascii_lowercase();
    let bare = lower.strip_prefix("www.").unwrap_or(&lower);
    let gif = regex::Regex::new(&format!(
        r#"(?is)folder.?\.gif.*?<a href="([^"]*?(?:{h}|{b})[^"]+users/[^"]+)"#,
        h = regex::escape(&lower),
        b = regex::escape(bare)
    ))
    .ok();
    let mut push = |s: &str| {
        if !out.iter().any(|o| o == s) {
            out.push(s.to_owned());
        }
    };
    if let Some(re) = gif {
        re.captures_iter(html)
            .filter_map(|c| c.get(1))
            .for_each(|m| push(m.as_str()));
    }
    rx!(r#""([^"]*/users/[^"']+)"#)
        .captures_iter(html)
        .filter_map(|c| c.get(1))
        .for_each(|m| push(m.as_str()));
    rx!(r#"(/f/[a-z0-9]{32})""#)
        .captures_iter(html)
        .filter_map(|c| c.get(1))
        .for_each(|m| push(m.as_str()));
    out
}

pub(super) fn next_page_link(html: &str, page: u32) -> Option<String> {
    let re = regex::Regex::new(&format!(
        r#"(?is)<div class=(?:"paging"|'paging')>.*?<a href=(?:'([^']+&amp;page={page}|/go/[a-zA-Z0-9]{{12}}/\d+/?)'|"([^']+&amp;page={page}|/go/[a-zA-Z0-9]{{12}}/\d+/?)")>"#
    ))
    .ok()?;
    let caps = re.captures(html)?;
    caps.get(1)
        .or_else(|| caps.get(2))
        .map(|m| m.as_str().replace("&amp;", "&"))
}

pub(super) fn pagination_query(html: &str) -> Option<Vec<(String, String)>> {
    let script = rx!(r"setPagination\('.files_paging',.*?\);")
        .find(html)
        .or_else(|| rx!(r"paging\('.files_paging',.*?\);").find(html))?
        .as_str();
    let value = |key: &str, class: &str| {
        regex::Regex::new(&format!(r"(?is){key}:\s*'({class})'"))
            .ok()
            .and_then(|re| dynamic(&re, script))
    };
    let op = value("op", r"\w+")?;
    let login = value("usr_login", r"\w+");
    let user = value("usr_id", r"\d+");
    let fld = value("fld_id", r"\w+")
        .or_else(|| op.eq_ignore_ascii_case("user_public").then(String::new))?;
    if login.is_none() && user.is_none() {
        return None;
    }
    let mut query = vec![
        ("op".to_owned(), op),
        ("load".to_owned(), "files".to_owned()),
        ("fld_id".to_owned(), fld),
    ];
    match (login, user) {
        (Some(login), _) => query.push(("usr_login".to_owned(), login)),
        (None, Some(user)) => query.push(("usr_id".to_owned(), user)),
        (None, None) => (),
    }
    if let Some(token) = value("token", r"\w+") {
        query.push(("token".to_owned(), token));
    }
    Some(query)
}

pub(super) fn folder_missing(html: &str) -> bool {
    rx!(r"No such user exist|No such folder").is_match(html)
}

pub(super) fn guest_blocked(html: &str) -> bool {
    rx!(r">\s*Guest access not possible").is_match(html)
}

pub(super) fn xfs5(html: &str) -> bool {
    rx!(r#"<script[^>]*id\s*=\s*"xfs-boot""#).is_match(html)
}

pub(super) fn f1_id(html: &str) -> Option<String> {
    forms(html)
        .into_iter()
        .find(|f| f.get("\u{0}name") == Some("F1"))
        .and_then(|f| f.get("id").map(str::to_owned))
}
