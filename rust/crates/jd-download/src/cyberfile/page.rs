use super::Error;
use crate::hostweb::text::rx;
use jd_form::DocumentParser;
use regex::Regex;
use reqwest::Url;

pub(super) use crate::hostweb::text::{decode, first, safe_component, url_name};

pub(super) fn size(raw: &str) -> Option<u64> {
    crate::hostweb::text::size(raw, None)
}

pub(super) fn wait_ms(src: &str) -> u64 {
    let num = |re: &crate::hostweb::text::Pattern| {
        first(re, src)
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let hours = num(rx!(r"(\d+)\s*?hours?"));
    let minutes = num(rx!(r"(\d+)\s*?minutes?"));
    let seconds = num(rx!(r"(\d+)\s*?(?:seconds?|segundos)"));
    (hours * 3600 + minutes * 60 + seconds + 1) * 1000
}

fn limited(ms: u64) -> Error {
    Error::RateLimited(ms.div_ceil(1000))
}

fn error_param(url: &Url) -> Option<String> {
    url.query_pairs()
        .find(|(k, _)| k == "e")
        .map(|(_, v)| v.into_owned())
        .filter(|v| !v.is_empty())
}

fn classify_message(msg: &str) -> Error {
    let has = |needle: &str| msg.to_lowercase().contains(&needle.to_lowercase());
    if has("You have reached the maximum concurrent downloads") {
        return Error::RateLimited(60);
    }
    if has("Could not open file for reading") {
        return Error::Unavailable(3600);
    }
    if has("File is not publicly available") {
        return Error::Private;
    }
    if has("You have reached the maximum permitted downloads in")
        || has("You have reached the maximum permitted download filesize")
    {
        return Error::RateLimited(1800);
    }
    if has("File not found") || has("File has been removed") || has("Archivo se ha eliminado") {
        return Error::Missing;
    }
    if has("You must wait ") || has("Você deve esperar") {
        return limited(wait_ms(msg) + 1000);
    }
    if has("Ten plik jest za duży do pobrania dla darmowego użytkownika")
        || has("Aby pobierać pliki tego rozmiaru, musisz zarejestrować konto w naszym serwisie")
    {
        return Error::Private;
    }
    if has("Osiągnięto maksymalną liczbę jednoczesnych pobrań") {
        return Error::RateLimited(180);
    }
    if [
        "Plik nie jest publicznie",
        "Nie znaleziono pliku",
        "Plik został usunięty z powodu braku aktywności",
        "Dosya bulunamadı",
        "Dosya kaldırıldı",
        "Fichier introuvable",
    ]
    .iter()
    .any(|n| has(n))
    {
        return Error::Missing;
    }
    Error::Unavailable(300)
}

pub(super) fn classify(url: &Url, body: &str) -> Option<Error> {
    if let Some(msg) = error_param(url) {
        return Some(classify_message(&msg));
    }
    let path = url.path().to_ascii_lowercase();
    if (path == "/register" || path == "/register.html")
        && url
            .query()
            .is_some_and(|q| q.len() > 2 && q.starts_with("f="))
    {
        return Some(Error::Private);
    }
    if matches!(path.as_str(),"/upgrade"|"/upgrade.html"|"/account/login") || rx!(r">\s*(?:Premium (?:account|membership) required|This file is only available (?:for|to) premium)").is_match(body) {
        return Some(Error::Private);
    }
    if body.contains("Error: Too many concurrent download requests") {
        return Some(Error::RateLimited(180));
    }
    if rx!(r">\s*File is not publicly available").is_match(body) {
        return Some(Error::Missing);
    }
    if body.eq_ignore_ascii_case("unknown user") {
        return Some(Error::Unavailable(1800));
    }
    if body.eq_ignore_ascii_case("ERROR: Wrong IP") {
        return Some(Error::Unavailable(300));
    }
    if let Some(m) =
        rx!(r">\s*You must wait (\d+) minutes? ((\d+) (segundos|seconds))?[^<]*between downloads")
            .find(body)
    {
        return Some(limited(wait_ms(m.as_str())));
    }
    (path == "/down_for_maintenance").then_some(Error::RateLimited(1800))
}

pub(super) fn status_error(status: u16) -> Option<Error> {
    match status {
        403 | 404 => Some(Error::Unavailable(300)),
        416 => Some(Error::Unavailable(120)),
        429 => Some(Error::RateLimited(300)),
        503 => Some(Error::Unavailable(60)),
        _ => None,
    }
}

pub(super) fn last_resort(url: &Url, body: &str, html: bool) -> Error {
    if url.path() == "/" && url.query().is_none() {
        Error::Private
    } else if body.is_empty() || (body.len() <= 100 && !html) {
        Error::Fatal
    } else {
        Error::Unsupported
    }
}

pub(super) fn internal_id(html: &str) -> Option<&str> {
    first(rx!(r"showFileInformation\((\d+)"), html)
}

fn data_maps(html: &str) -> Vec<serde_json::Map<String, serde_json::Value>> {
    let timer = first(rx!(r"dlTimer\((\{.*?\})\)"), html);
    timer
        .into_iter()
        .chain(
            rx!(r#"x-data\s*=\s*"\s*(\{.*?\})\s*"\s*(?:>|[^<])"#)
                .captures_iter(html)
                .filter_map(|c| c.get(1).map(|m| m.as_str())),
        )
        .filter_map(|json| serde_json::from_str(&decode(json)).ok())
        .collect()
}

pub(super) fn is_download_link(url: &str) -> bool {
    url.contains("download_token=") || url.contains("/files/")
}

fn dllink(html: &str) -> Option<String> {
    let found = first(
        rx!(r#"openUrl\(\s*(?:"|')((?:https?:)?//[A-Za-z0-9\.\-]+\.[^/]+/[^<>"]*?(?:\?|&)download_token=[A-Za-z0-9]+[^<>"']*?)(?:"|')"#),
        html,
    )
    .or_else(|| first(rx!(r#"source\s*:\s*(?:"|')((?:https?:)?//[A-Za-z0-9\.\-]+\.[^/]+/[^<>"]*?(?:\?|&)download_token=[A-Za-z0-9]+[^<>"']*?)(?:"|')"#), html))
    .or_else(|| first(rx!(r#"(?:"|')((?:https?:)?//[A-Za-z0-9\.\-]+\.[^/]+/[^<>"]*?(?:\?|&)download_token=[A-Za-z0-9]+[^<>"']*?)(?:"|')"#), html))
    .or_else(|| {
        rx!(r#""(https?://[^"]+/files/[^"]+)""#)
            .captures_iter(html)
            .filter_map(|c| c.get(1))
            .map(|m| m.as_str())
            .find(|u| !u.contains("/themes/files/"))
    })?;
    is_download_link(found).then(|| found.to_owned())
}

pub(super) fn continue_link(html: &str) -> Option<String> {
    let from_map = data_maps(html)
        .into_iter()
        .find_map(|m| m.get("link").and_then(|v| v.as_str()).map(str::to_owned));
    let link = from_map
        .or_else(|| first(rx!(r#"\$\('\.download\-timer'\)\.html\("<a href='(https?://[^<>"]*?)'"#), html).map(str::to_owned))
        .or_else(|| first(rx!(r#"class='btn btn\-free'[^>]*href='([^<>"']*?)'>"#), html).map(str::to_owned))
        .or_else(|| first(rx!(r#"<div class="captchaPageTable">\s*<form method="POST" action="(https?://[^<>"]*?)""#), html).map(str::to_owned))
        .or_else(|| first(rx!(r#"(https?://[^/]+/[^<>"':]*pt=[^<>"']*)(?:"|')"#), html).map(str::to_owned))
        .or_else(|| dllink(html))?;
    Some(link.replace("&amp;", "&"))
}

pub(super) fn wait_seconds(html: &str) -> Option<u64> {
    for map in data_maps(html) {
        if let Some(v) = map
            .get("seconds")
            .or_else(|| map.get("cooldown"))
            .and_then(serde_json::Value::as_f64)
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            return Some(v.max(0.0) as u64);
        }
    }
    first(
        rx!(r"\$\('\.download\-timer\-seconds'\)\.html\((\d+)\);"),
        html,
    )
    .or_else(|| first(rx!(r"var\s*?seconds\s*=\s*(\d+);"), html))
    .and_then(|s| s.parse().ok())
}

pub(super) fn captcha(html: &str) -> bool {
    rx!(r#"class\s*=\s*["'][^"']*\bg-recaptcha\b|api\.recaptcha\.net|google\.com/recaptcha/api/|solvemedia\.com/papi/|\bh-captcha\b|hcaptcha\.com|cf-turnstile"#)
        .is_match(html)
}

pub(super) fn is_file_website(html: &str) -> bool {
    rx!(r#"class="downloadPageTable(V2)?""#).is_match(html)
        || html.contains("class=\"download-timer\"")
}

pub(super) fn deleted(html: &str) -> bool {
    rx!(r">\s*Status\s*:?\s*</[^>]*>\s*<[^>]*>\s*(Deleted|Usunięto|Usunięty|Silindi|Çöp)\s*</")
        .is_match(html)
}

pub(super) fn info(html: &str) -> (Option<String>, Option<u64>) {
    let trimmed = |s: &str| Some(decode(s).trim().to_owned()).filter(|s| !s.is_empty());
    let mut name = first(
        rx!(r#"<div class\s*=\s*"[^"]*dl__name"[^>]*>\s*(.*?)\s*</div>"#),
        html,
    )
    .and_then(trimmed);
    let mut size_text = first(
        rx!(r#"<div class\s*=\s*"[^"]*dl__size"[^>]*>\s*(.*?)\s*(</div>|·)"#),
        html,
    )
    .and_then(trimmed);
    if name.is_none() || size_text.is_none() {
        let better = first(rx!(r">\s*File Page Link\s*</span>\s*<pre>https?://[^/]+/[A-Za-z0-9]+/([^<]+)</pre>"), html)
            .or_else(|| first(rx!(r#">\s*(?:Information about|Informação sobre|Informacja o|Nazwa pliku) "([^"]+)"\s*<"#), html));
        if let Some(b) = better {
            name = Some(b.to_owned());
        }
        if let Some(s) = first(rx!(r#"Filesize\s*:\s*</span>\s*<span>([^<>"]+)<"#), html)
            .filter(|s| !s.is_empty())
        {
            size_text = Some(s.to_owned());
        }
        if better.is_none() || size_text.is_none() {
            (name, size_text) = older_info(html, name.as_deref(), size_text);
        }
    }
    let name = name
        .map(|n| decode(&n).trim().to_owned())
        .filter(|n| !n.is_empty());
    let size = size_text.and_then(|s| size(&s.replace(',', "")));
    (name, size)
}

fn older_info(
    html: &str,
    given: Option<&str>,
    mut size_text: Option<String>,
) -> (Option<String>, Option<String>) {
    let mut candidates: Vec<String> = given.iter().map(|g| decode(g).trim().to_owned()).collect();
    let mut push = |found: Option<&str>| {
        if let Some(n) = found.map(|n| decode(n).trim().to_owned())
            && !candidates.contains(&n)
        {
            candidates.push(n);
        }
    };
    if let Some(label) = first(
        rx!(r#""file_information_left_description"\s*:\s*"([^"]*)""#),
        html,
    )
    .filter(|l| !l.is_empty())
    {
        let quoted = regex::escape(label);
        let anim = Regex::new(&format!(
            r#"(?is)data\-animation\-delay="\d+"\s*>\s*{quoted}\s*([^<>"]*?)\s*</div>"#
        ))
        .ok();
        let wide = Regex::new(&format!(r#"(?is)>\s*{quoted}\s*([^<>"]+)<"#)).ok();
        push(
            anim.as_ref()
                .and_then(|re| re.captures(html)?.get(1).map(|m| m.as_str()))
                .or_else(|| {
                    wide.as_ref()
                        .and_then(|re| re.captures(html)?.get(1).map(|m| m.as_str()))
                }),
        );
    }
    push(first(
        rx!(
            r#"<meta\s*name\s*=\s*"description[^"]*"\s*content\s*=\s*"\s*(?:Information about|informacje o)\s*([^<>"]+)\s*""#
        ),
        html,
    ));
    push(first(
        rx!(
            r#"class\s*=\s*"description\-1[^"]*"\s*>\s*(?:Information about|informacje o)\s*([^<>"]+)\s*<"#
        ),
        html,
    ));
    let td = first(
        rx!(
            r#"(?:Filename|Dateiname|اسم الملف|Nome|Dosya Adı|Nazwa Pliku)\s*:[\t\n\r ]*?</td>[\t\n\r ]*?<td(?: class="responsiveInfoTable")?>\s*([^<>"]*?)\s*<"#
        ),
        html,
    );
    push(td);
    if size_text.as_deref().is_none_or(str::is_empty) {
        size_text = first(rx!(r#"(?:Filesize|Dateigröße|حجم الملف|Tamanho|Boyut|Rozmiar Pliku)\s*:\s*</td>\s*?<td(?:\s*class="responsiveInfoTable")?>\s*([^<>"]*?)\s*<"#), html).map(str::to_owned);
    }
    let table: Vec<&str> = rx!(r#"class="responsiveInfoTable">([^<>"/]*?)<"#)
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    if td.is_none_or(str::is_empty)
        && let Some(t) = table.first().filter(|t| !decode(t).trim().is_empty())
    {
        push(Some(t));
    }
    if size_text.as_deref().is_none_or(str::is_empty) {
        size_text = table.get(1).map(|s| (*s).to_owned());
    }
    let mut best: Option<String> = None;
    for c in candidates.into_iter().filter(|c| !c.is_empty()) {
        best = match best {
            None => Some(c),
            Some(b)
                if (b.contains("...") && !c.contains("..."))
                    || b.chars().count() < c.chars().count() =>
            {
                Some(c)
            }
            keep => keep,
        };
    }
    (best, size_text)
}

pub(super) fn node_id(html: &str) -> Option<&str> {
    first(rx!(r"loadImages\('folder', '(\d+)'"), html)
}

pub(super) fn crumbs(html: &str) -> Vec<String> {
    rx!(r#"<a href="[^"]+"[^>]*class="btn btn-white[^"]*">([^<>]+)<"#)
        .captures_iter(html)
        .filter_map(|c| c.get(1))
        .filter_map(|m| safe_component(&decode(m.as_str())))
        .collect()
}

pub(super) struct Item {
    pub url: String,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub file_id: String,
}

pub(super) fn items(html: &str) -> Vec<Item> {
    rx!(r"<div[^>]*(dttitle.*?)(?:</span></div>|</div></div>)")
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .filter_map(|part| {
            let url = first(rx!(r#"dtfullurl\s*=\s*"(https?[^"]+)""#), part)?;
            let file_id = first(rx!(r#"fileId\s*=\s*"(\d+)""#), part)?;
            Some(Item {
                url: url.to_owned(),
                name: first(rx!(r#"dtfilename\s*=\s*"([^"]+)""#), part)
                    .and_then(|n| safe_component(&decode(n))),
                size: first(rx!(r#"dtsizeraw\s*=\s*"(\d+)""#), part).and_then(|s| s.parse().ok()),
                file_id: file_id.to_owned(),
            })
        })
        .collect()
}

pub(super) fn folder_hashes(html: &str) -> Vec<&str> {
    rx!(r"/folder/([a-f0-9]{32})")
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect()
}

pub(super) fn next_page(html: &str) -> Option<u32> {
    first(
        rx!(r#"onClick="loadImages\('(?:folder|nonaccountshared)', '\d+', (\d+),[^\)]+\); return false;"><span>Next</span>"#),
        html,
    )
    .and_then(|n| n.parse().ok())
}

pub(super) struct PasswordForm {
    pub key: &'static str,
    pub action: Option<String>,
    pub fields: Vec<(String, String)>,
}

pub(super) fn password_form(html: &str, legacy: bool) -> Option<PasswordForm> {
    password_input(html, legacy, "folderPassword")
}

pub(super) fn file_password(html: &str) -> Option<PasswordForm> {
    password_input(html, true, "filePassword")
}

fn password_input(html: &str, legacy: bool, key: &'static str) -> Option<PasswordForm> {
    let parser = DocumentParser::new().ok()?;
    let forms = parser.forms(html).ok()?;
    let form = forms.into_iter().find(|f| {
        if legacy {
            f.fields.iter().any(|p| p.field.key.as_deref() == Some(key))
        } else {
            f.properties
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("id") && v == "folderPasswordForm")
        }
    })?;
    let fields = form
        .fields
        .iter()
        .filter(|p| !p.field.disabled)
        .filter_map(|p| {
            Some((
                p.field.key.clone()?,
                p.field.value.clone().unwrap_or_default(),
            ))
        })
        .collect();
    Some(PasswordForm {
        key,
        action: form.action,
        fields,
    })
}

pub(super) fn legacy_empty(html: &str) -> bool {
    rx!(r"<strong>-\s*There are no files within this folder\.\s*</strong>").is_match(html)
}

pub(super) fn legacy_title(html: &str) -> Option<String> {
    first(rx!(r#"<h2>Files Within Folder '([^<>"']+)'</h2>"#), html)
        .and_then(|t| safe_component(&decode(t)))
}

pub(super) struct LegacyRow {
    pub url: String,
    pub name: Option<String>,
    pub size: Option<u64>,
}

pub(super) fn legacy_rows(html: &str) -> Vec<LegacyRow> {
    if let Some(table) = rx!(r#"<table id="fileData".*?</table>"#).find(html) {
        return rx!(r"<tr>.*?</tr>")
            .find_iter(table.as_str())
            .filter_map(|row| {
                let row = row.as_str();
                let url = first(rx!(r#"href="(https?://[^<>/]+/[A-Za-z0-9]+(?:/[^<>/"]+)?)""#), row)?;
                let info = rx!(r#"target="_blank">([^<>"]+)</a>&nbsp;&nbsp;\((\d+(?:\.\d{1,2})? [A-Z]+)\)<br/>"#).captures(row);
                Some(LegacyRow {
                    url: url.to_owned(),
                    name: info.as_ref().and_then(|c| c.get(1)).and_then(|m| safe_component(&decode(m.as_str()))),
                    size: info.as_ref().and_then(|c| c.get(2)).and_then(|m| size(m.as_str())),
                })
            })
            .collect();
    }
    rx!(r#"href="(https?://[^<>/]+/[A-Za-z0-9]+(?:/[^<>/]+)?)" target="_blank""#)
        .captures_iter(html)
        .filter_map(|c| c.get(1))
        .map(|m| LegacyRow {
            url: m.as_str().to_owned(),
            name: None,
            size: None,
        })
        .collect()
}

pub(super) fn continue_form(
    html: &str,
    base: &Url,
    link: Option<&str>,
) -> Result<Option<(super::net::Method, Url)>, Error> {
    use super::net::Method;
    let forms = DocumentParser::new()
        .map_err(|_| Error::Invalid)?
        .forms(html)
        .map_err(|_| Error::Invalid)?;
    let Some(form) = forms.into_iter().find(|f| {
        f.action.as_deref().is_some_and(|a| a.contains("pt="))
            || f.fields
                .iter()
                .any(|p| p.field.key.as_deref() == Some("submitted"))
    }) else {
        return Ok(None);
    };
    let mut target = base
        .join(link.or(form.action.as_deref()).unwrap_or(""))
        .map_err(|_| Error::Invalid)?;
    if target.origin() != base.origin() {
        return Err(Error::Invalid);
    }
    let mut pairs = Vec::new();
    for p in &form.fields {
        if !p.field.disabled
            && let Some(key) = p.field.key.as_deref()
        {
            pairs.push((key, p.field.value.as_deref().unwrap_or("")));
        }
    }
    if form.method == jd_form::method::Method::Post {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(pairs)
            .finish();
        Ok(Some((Method::Post(body), target)))
    } else {
        target.query_pairs_mut().extend_pairs(pairs);
        Ok(Some((Method::Get, target)))
    }
}

pub(super) fn site_info(host: &str, html: &str) -> (Option<String>, Option<u64>) {
    let (name, bytes) = info(html);
    if host != "fireload.com" {
        return (name, bytes);
    }
    let name = name.or_else(|| {
        first(rx!(r"<title>([^<]+) \| Fireload</title>"), html)
            .or_else(|| first(rx!(r"class='fileApps'>\s*<p>([^<]+)</p><div"), html))
            .map(|n| decode(n).trim().to_owned())
    });
    let bytes = first(rx!(r">\s*File Size:\s*</strong>([^<]+)</p>"), html)
        .or_else(|| first(rx!(r"class='item-size'[^>]*>([^<]+)<span"), html))
        .and_then(size)
        .or(bytes);
    (name, bytes)
}

pub(super) fn site_wait(host: &str, html: &str) -> Option<u64> {
    if host == "fireload.com"
        && let Some(seconds) = first(rx!(r#""dwait":\s*"?(\d+)"#), html)
    {
        return seconds.parse().ok();
    }
    wait_seconds(html)
}

pub(super) fn site_link(host: &str, html: &str) -> Option<String> {
    if host == "imgporn.to"
        && let Some(c) = rx!(r"triggerFileDownload\((\d+),\s*'([a-f0-9]{64})").captures(html)
    {
        return Some(format!(
            "/page/direct_download.php?fileId={}&fileHash={}",
            c.get(1)?.as_str(),
            c.get(2)?.as_str()
        ));
    }
    let link = continue_link(html)?;
    if matches!(host, "1filesharing.com" | "rapidshare.io")
        && let Ok(wrapper) = Url::parse(&link)
        && let Some((_, inner)) = wrapper
            .query_pairs()
            .find(|(k, v)| k == "url" && v.contains("download_token="))
    {
        return Some(inner.into_owned());
    }
    Some(link)
}
