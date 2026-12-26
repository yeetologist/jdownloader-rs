mod catalog;
#[cfg(test)]
mod catalog_tests;
mod paths;
mod player;
use crate::{
    hostweb::{
        self, Api, Method, Net, Page, Scope, Session,
        text::{decode, rx, url_name},
    },
    probe::Response,
};
pub use catalog::{ALL_SITES, EXTRA_DOMAINS, Player, Site};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use jd_form::cancel::CancelToken;
pub use paths::Shape;
use reqwest::Url;
use std::{
    collections::BTreeMap,
    fmt, io,
    sync::{Arc, Mutex},
};

pub const DOMAINS: [&str; 1] = ["kvs-demo.com"];
pub const MAX_CHUNKS: usize = 2;
pub const LOOPBACK_VAR: &str = "JD_VIDEO_LOOPBACK_PORT";
const MEDIA_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Missing,
    Private,
    Captcha,
    Request,
    Unavailable(u64),
    Unsupported,
    Cancelled,
}

impl Error {
    #[must_use]
    pub const fn wait(self) -> Option<std::time::Duration> {
        match self {
            Self::Unavailable(s) => Some(std::time::Duration::from_secs(s)),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid => f.write_str("Invalid or oversized KVS response"),
            Self::Missing => f.write_str("KVS video not found"),
            Self::Private => f.write_str("KVS video is private or requires an account"),
            Self::Captcha => f.write_str("KVS video requires a CAPTCHA; not solved automatically"),
            Self::Request => f.write_str("KVS request failed"),
            Self::Unavailable(s) => {
                write!(f, "KVS video is temporarily unavailable; retry in {s} s")
            }
            Self::Unsupported => f.write_str("KVS video stream is not supported"),
            Self::Cancelled => f.write_str("KVS request cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<hostweb::Fault> for Error {
    fn from(fault: hostweb::Fault) -> Self {
        match fault {
            hostweb::Fault::Delayed(s) => Self::Unavailable(s),
            hostweb::Fault::Invalid => Self::Invalid,
            hostweb::Fault::Request => Self::Request,
            hostweb::Fault::Cancelled => Self::Cancelled,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrlKind {
    Embed,
    VideosFuidSlug,
    VideosSlugOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub site: &'static Site,
    pub domain: &'static str,
    pub kind: UrlKind,
    pub fuid: Option<String>,
    pub slug: Option<String>,
    pub path: String,
}

impl Link {
    #[must_use]
    pub fn canonical_url(&self) -> Option<Url> {
        let host = match self.site.class {
            "PornktuBe" => "best.pornktube.com",
            "CamwhoresTv" => self.site.host,
            _ if self.site.dead_domains.contains(&self.domain) => self.site.host,
            _ => self.domain,
        };
        let raw = format!("https://{host}{}", self.path);
        Url::parse(&raw).ok()
    }

    #[must_use]
    pub fn link_id(&self) -> Option<String> {
        self.fuid
            .as_ref()
            .map(|id| format!("{}://{id}", self.site.host))
    }
}

#[must_use]
pub fn is_host(host: &str) -> bool {
    paths::lookup(host).is_some()
}

#[must_use]
pub fn site_host(url: &Url) -> Option<&'static str> {
    Some(paths::page_site(url)?.1.host)
}

#[must_use]
pub fn is_extra_file(url: &Url) -> bool {
    parse(url).is_some_and(|link| link.site.host != DOMAINS[0])
}

#[must_use]
pub fn parse(url: &Url) -> Option<Link> {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let (domain, site) = paths::page_site(url)?;
    paths::parse_path(url, site, domain)
}

#[must_use]
pub fn is_file(url: &Url) -> bool {
    parse(url).is_some()
}

#[must_use]
pub fn link_id(url: &Url) -> Option<String> {
    parse(url)?.link_id()
}

#[must_use]
pub fn canonical(url: &Url) -> Option<Url> {
    parse(url)?.canonical_url()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub height: Option<u32>,
    pub label: String,
    pub url: Url,
    pub hls: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub available: bool,
    pub name: Option<String>,
    pub size: Option<u64>,
    pub variant: Option<String>,
    pub variants: Vec<Variant>,
    pub restriction: Option<Error>,
}

fn scope() -> Scope {
    Scope {
        label: "KVS",
        loopback_var: LOOPBACK_VAR,
        media: |host| is_host(host) || is_vstor(host),
        plain_media: true,
    }
}

fn is_vstor(host: &str) -> bool {
    rx!(r"^[a-z0-9-]+\.vstor\.top$").is_match(host)
}

impl Site {
    fn allows(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|host| {
                paths::lookup(host).is_some_and(|(_, site)| site.host == self.host)
                    || (self.host == "pornktube.com" && is_vstor(host))
            })
    }
}

struct Scoped<'a, A: ?Sized>(&'a A, &'static Site);

impl<A: Api + ?Sized> Api for Scoped<'_, A> {
    fn get(
        &self,
        url: &Url,
        headers: &HeaderMap,
        cookie: Option<HeaderValue>,
    ) -> io::Result<Response> {
        if !self.1.allows(url) {
            return Err(io::Error::other(Error::Invalid));
        }
        self.0.get(url, headers, cookie)
    }
    fn post(
        &self,
        _: &Url,
        _: &HeaderMap,
        _: String,
        _: Option<HeaderValue>,
    ) -> io::Result<Response> {
        Err(io::Error::other(Error::Unsupported))
    }
}

fn session<'a, A: Api + ?Sized>(api: &'a A, cancel: Option<&'a CancelToken>) -> Session<'a, A> {
    Session::new(api, cancel, is_host)
}

fn is_challenge(page: &Page) -> bool {
    rx!(r"(?i)challenge-platform|cf-chl|cf-browser-verification|Just a moment\.\.\.|cf-turnstile|g-recaptcha|h-captcha|Please complete the captcha")
        .is_match(&page.body)
}

fn is_offline(page: &Page) -> bool {
    if matches!(page.status, 403 | 404 | 410) {
        return true;
    }
    let path = page.url.path();
    if path.is_empty() || path == "/" || rx!(r"(?i)^/4(04|10)\.php").is_match(path) {
        return true;
    }
    let body = &page.body;
    body.contains("location.href = '/404.php'")
        || rx!(r"(?i)>\s*(?:404\s*/\s*Page not found|Video deleted|This Video Is No Longer Available|Video removed at request of the owner|Sorry, this video was deleted per copyright owner request|Video has been removed due to a violation of the Terms and Conditions|Deleted by the owner request|This video has been removed|Video removed due to DMCA|Video is not found|DMCA Takedown, This video was deleted per|This video no longer exists|The video has been deleted)")
            .is_match(body)
}

fn is_private(body: &str) -> bool {
    const MARKERS: &[&str] = &[
        "You are not allowed to watch this video",
        "This video is a Premium video uploaded by",
        "This video is a unique video uploaded by our users and friends",
        "Buy premium to see full video",
        "for free to access video",
        "PornTN will be FULLY Private Soon",
        "Você excedeu o numero admissivel de vizualizacoes",
        "So os usuarios registados no sitio podem ter acesso aos videos",
        "This video is a private video uploaded by",
        "Only active members can watch private videos",
        "This is a private video. You must be",
        "Das ist ein privates Video des Benutzers",
        "Zugang zu den privaten Videos haben nur registrierte Benutzer",
        "Es el video privado del usuario",
        "Este video privado e de usuario",
        "Questo è il video personale dell'utente",
        "Cette vidéo est privée d'utilisateur",
        "Это личное видео пользователя",
        "Только зарегистрированные пользователи сайта могут иметь доступ к личным видео",
        "VISIT OFFICIAL SITE",
    ];
    MARKERS.iter().any(|m| body.contains(m))
}

fn clean_slug(raw: &str) -> Option<String> {
    let decoded = url_name(raw).unwrap_or_else(|| raw.to_owned());
    let stripped = rx!(r"-[a-f0-9]{16}-?$").replace_all(&decoded, "");
    let cleaned = stripped.replace('-', " ");
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn first(re: &crate::hostweb::text::Pattern, body: &str) -> Option<String> {
    re.captures(body)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
}

fn html_title(link: &Link, page: &Page) -> Option<String> {
    let body = &page.body;
    if link.kind == UrlKind::Embed
        && let Some(t) = first(
            rx!(r"(?is)<title>\s*([^<>]*?)\s*(?:/|-)\s*Embed\s*(?:Player|Video)\s*</title>"),
            body,
        )
    {
        return clean_html_title(&t, page.url.host_str().unwrap_or(link.site.host));
    }
    let header = rx!(r"(?is)<h([12])[^>]*>\s*(.*?)\s*</h[12]>")
        .captures(body)
        .and_then(|c| c.get(2))
        .map(|m| m.as_str().to_owned())
        .filter(|s| !s.eq_ignore_ascii_case("Related Videos"));
    let og = first(
        rx!(r#"(?i)<meta\s+(?:property|name)\s*=\s*"og:title"[^>]*content\s*=\s*"([^<>"]+)""#),
        body,
    );
    let title = first(rx!(r"(?is)<title[^>]*>\s*([^<]+)\s*</title>"), body);
    let picked = header.or(og).or(title)?;
    clean_html_title(&picked, page.url.host_str().unwrap_or(link.site.host))
}

fn clean_html_title(raw: &str, host: &str) -> Option<String> {
    let mut s = decode(raw).trim().to_owned();
    for suffix in [
        format!(" - {host}"),
        format!("- {host}"),
        format!(" {host}"),
    ] {
        if let Some(head) = s.strip_suffix(&suffix) {
            let len = head.trim_end().len();
            s.truncate(len);
        }
    }
    (!s.is_empty()).then_some(s)
}

fn file_name(link: &Link, page: &Page) -> String {
    let from_url = parse(&page.url)
        .and_then(|l| l.slug)
        .or_else(|| link.slug.clone())
        .and_then(|s| clean_slug(&s));
    let from_html = html_title(link, page);
    let base = if link.site.prefer_html {
        from_html.or(from_url)
    } else {
        from_url.or(from_html)
    }
    .or_else(|| link.fuid.clone())
    .unwrap_or_else(|| "video".to_owned());
    if base.to_ascii_lowercase().ends_with(".mp4") {
        base
    } else {
        format!("{base}.mp4")
    }
}

pub(crate) fn calc_seed(license_code: &str, hash_range: usize) -> Option<String> {
    let chars: Vec<char> = license_code.chars().collect();
    let mut fb = String::new();
    for &c in &chars {
        if c == '$' {
            continue;
        }
        let d = c.to_digit(10)?;
        fb.push(if d != 0 { c } else { '1' });
    }
    let j = fb.len() / 2;
    let k: i64 = fb.get(..=j)?.parse().ok()?;
    let l: i64 = fb.get(j..)?.parse().ok()?;
    let fi = (l - k).abs().checked_mul(4)?;
    let f_digits: Vec<u32> = fi
        .to_string()
        .chars()
        .map(|c| c.to_digit(10))
        .collect::<Option<_>>()?;
    let modulus = u32::try_from(hash_range / 2 + 2).ok()?;
    let mut out = String::new();
    for g2 in 0..=j {
        let fd = *f_digits.get(g2)?;
        for h in 1..=4 {
            let lc = chars.get(g2 + h)?.to_digit(10)?;
            let mut n = lc + fd;
            if n >= modulus {
                n -= modulus;
            }
            out.push_str(&n.to_string());
        }
    }
    Some(out)
}

pub(crate) fn decrypt_hash(
    video_url: &str,
    license_code: &str,
    hash_range: usize,
) -> Option<String> {
    let mut parts: Vec<String> = video_url.split('/').map(str::to_owned).collect();
    let seg = parts.get(7)?;
    let split_at = 2 * hash_range;
    if seg.len() < split_at {
        return None;
    }
    let mut hash: Vec<char> = seg.chars().take(split_at).collect();
    let rest: String = seg.chars().skip(split_at).collect();
    let seed: Vec<usize> = calc_seed(license_code, hash_range)?
        .chars()
        .map(|c| c.to_digit(10).map(|d| d as usize))
        .collect::<Option<_>>()?;
    for k in (0..hash.len()).rev() {
        let mut l = k;
        for &sd in seed.iter().skip(k) {
            l += sd;
        }
        l %= hash.len();
        hash.swap(k, l);
    }
    let mut rebuilt: String = hash.into_iter().collect();
    rebuilt.push_str(&rest);
    parts[7] = rebuilt;
    let mut joined = parts.get(2..)?.join("/");
    if video_url.ends_with('/') && !joined.ends_with('/') {
        joined.push('/');
    }
    Some(joined)
}

fn decrypt_if_needed(body: &str, raw: &str) -> Option<String> {
    if raw.starts_with("function/0/") {
        let license = first(
            rx!(r#"['"]?license_code['"]?\s*[:=]\s*['"]([^'"]+)['"]"#),
            body,
        )?;
        decrypt_hash(raw, &license, 16)
    } else {
        Some(raw.to_owned())
    }
}

fn valid_direct_url(site: &Site, url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if site.host == DOMAINS[0] && lower.contains("get_file") && lower.contains("premium_trailer") {
        return true;
    }
    if lower.ends_with("jpg/")
        || lower.contains("_preview.mp4")
        || lower.contains("_preview_big.mp4")
        || lower.contains("_trailer.mp4")
    {
        return false;
    }
    true
}

fn parse_quality_label(site: &Site, label: &str) -> Option<u32> {
    if let Some(n) = first(rx!(r"^(\d+)(?:p|\b)"), label).and_then(|s| s.parse::<u32>().ok()) {
        return Some(n);
    }
    match label.to_ascii_uppercase().as_str() {
        "STANDARD" => Some(360),
        "SD" => Some(480),
        "LOW" if site.shape == Shape::LeadingId => Some(240),
        "HIGH" if site.shape == Shape::LeadingId => Some(1080),
        "HD" if site.host != DOMAINS[0] => Some(720),
        "HQ" => Some(720),
        "HD" | "FHD" => Some(1080),
        "2K" => Some(1440),
        "4K" => Some(2160),
        _ => None,
    }
}

fn height_from_url(url: &str, fuid: Option<&str>) -> Option<u32> {
    let found = first(rx!(r"(?i)(\d+)[pm]\.mp4"), url)
        .or_else(|| first(rx!(r"_(\d+)p\b"), url))
        .or_else(|| first(rx!(r"(?i)[_-](\d+)\.mp4"), url))?;
    if fuid.is_some_and(|id| id == found) {
        return None;
    }
    found.parse().ok()
}

fn is_hls_url(url: &Url) -> bool {
    url.path().to_ascii_lowercase().contains(".m3u8")
}

fn extract_variants(link: &Link, page: &Page) -> Vec<Variant> {
    let expanded;
    let body = if page.body.contains("initialSource") {
        expanded = decode(&page.body);
        expanded.as_str()
    } else {
        &page.body
    };
    if link.site.host == "pornktube.com"
        && let Some(variants) = player::pornktube(link, body)
    {
        return variants;
    }
    if link.site.host == "pornhits.com"
        && let Some(variants) = player::pornhits(link, page)
    {
        return variants;
    }
    let labels: BTreeMap<_, _> =
        rx!(r#"\b(video(?:_alt)?_url\d*)_text["']?\s*[:=]\s*["']([^"'<>]+)"#)
            .captures_iter(body)
            .filter_map(|c| {
                Some((
                    c.get(1)?.as_str(),
                    parse_quality_label(link.site, c.get(2)?.as_str())?,
                ))
            })
            .collect();
    let player = rx!(
        r#"\b(video(?:_alt)?_url\d*|file|src|data-href)["']?\s*[:=]\s*(?:unfurl\()?["']([^"'<>]+)"#
    )
    .captures_iter(body)
    .filter_map(|c| {
        let var = c.get(1)?.as_str();
        let raw = c.get(2)?.as_str();
        if !var.starts_with("video") && !rx!(r"\.(mp4|flv|m3u8)\b").is_match(raw) {
            return None;
        }
        Some((raw, labels.get(var).copied()))
    });
    let fallback = rx!(
        r#"["']((?:function/0/)?(?:https?://[a-z0-9.-]+)?/(?:get_file|get_video)/[^<>'"]+)['"]"#
    )
    .captures_iter(body)
    .filter_map(|c| Some((c.get(1)?.as_str(), None)));
    let excluded: std::collections::HashSet<_> =
        rx!(r#"(?:event_reporting|preview_url)\d*["']?\s*:\s*["']([^"']+)"#)
            .captures_iter(body)
            .filter_map(|c| Some(c.get(1)?.as_str()))
            .collect();
    let mut by_height = BTreeMap::new();
    for (raw, label) in player.chain(fallback) {
        if excluded.contains(raw) {
            continue;
        }
        let raw = decode(&raw.replace(r"\/", "/"));
        if !raw.starts_with('/') && !raw.starts_with("https://") && !raw.starts_with("function/0/")
        {
            continue;
        }
        let decoded =
            if link.site.host == "fapnado.xxx" && body.contains(&format!("unfurl(\"{raw}")) {
                player::unfurl(link, body, &raw)
            } else {
                decrypt_if_needed(body, &raw)
            };
        let Some(dec) = decoded else {
            continue;
        };
        let Ok(url) = page.url.join(&dec) else {
            continue;
        };
        if !link.site.allows(&url) || !valid_direct_url(link.site, &dec) || is_file(&url) {
            continue;
        }
        let height = label.or_else(|| height_from_url(url.as_str(), link.fuid.as_deref()));
        by_height.entry(height).or_insert_with(|| Variant {
            height,
            label: height.map_or_else(|| "original".to_owned(), |h| format!("{h}p")),
            hls: is_hls_url(&url),
            url,
        });
    }
    if by_height.len() > 1 {
        by_height.remove(&None);
    }
    by_height.into_values().rev().collect()
}

fn probe_size<A: Api + ?Sized>(
    session: &mut Session<'_, A>,
    url: &Url,
    referer: &Url,
) -> Result<Option<u64>, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, HeaderValue::from_static("bytes=0-0"));
    headers.insert(
        header::HeaderName::from_static("x-requested-with"),
        HeaderValue::from_static("XMLHttpRequest"),
    );
    if let Ok(val) = HeaderValue::from_str(referer.as_str()) {
        headers.insert(header::REFERER, val);
    }
    let resp = session.get_headers(url, &headers)?;
    if crate::expect::error_document(resp.headers()) {
        return Err(Error::Unavailable(300));
    }
    if !(resp.status() == StatusCode::OK || resp.status() == StatusCode::PARTIAL_CONTENT) {
        return Err(Error::Unavailable(300));
    }
    if let Some(cr) = resp
        .headers()
        .get(header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        && let Some((_, total)) = cr.rsplit_once('/')
        && let Ok(size) = total.trim().parse::<u64>()
    {
        return Ok(Some(size));
    }
    if resp.status() != StatusCode::OK || crate::expect::looks_like_page(resp.headers()) {
        return Ok(None);
    }
    Ok(resp
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok()))
}

fn fetch_page<A: Api + ?Sized>(session: &mut Session<'_, A>, link: &Link) -> Result<Page, Error> {
    let page = session.page(Method::Get, &player::page_url(link).ok_or(Error::Invalid)?)?;
    if is_challenge(&page) {
        return Err(Error::Captcha);
    }
    if is_offline(&page) {
        return Err(Error::Missing);
    }
    if page.status >= 400 {
        return Err(Error::Unavailable(300));
    }
    Ok(page)
}

fn video(
    session: &mut Session<'_, impl Api + ?Sized>,
    link: &Link,
) -> Result<player::Video, Error> {
    if link.site.player == Player::Api
        && let Some(id) = link.fuid.as_deref()
    {
        return player::api(session, link, id);
    }
    let mut page = fetch_page(session, link)?;
    let mut private = link.site.has_private_videos && is_private(&page.body);
    let mut variants = if private {
        Vec::new()
    } else {
        extract_variants(link, &page)
    };
    if !private
        && variants.is_empty()
        && link.kind != UrlKind::Embed
        && let Some(raw) = first(rx!(r#"<iframe[^>]*\bsrc\s*=\s*["']([^"'<>]+)"#), &page.body)
        && let Ok(url) = page.url.join(&decode(&raw))
        && link.site.allows(&url)
        && let Some(embed) = parse(&url)
        && embed.kind == UrlKind::Embed
        && (link.fuid.is_none() || embed.fuid == link.fuid)
    {
        page = fetch_page(session, &embed)?;
        private = is_private(&page.body);
        if !private {
            variants = extract_variants(&embed, &page);
        }
    }
    Ok(player::Video {
        name: file_name(link, &page),
        referer: page.url,
        private,
        variants,
    })
}

pub fn check(url: &Url, cancel: &CancelToken) -> Result<Info, Error> {
    check_with(&Net::new(scope())?, url, cancel)
}

pub(crate) fn check_with(
    api: &(impl Api + ?Sized),
    url: &Url,
    cancel: &CancelToken,
) -> Result<Info, Error> {
    let link = parse(url).ok_or(Error::Invalid)?;
    let scoped = Scoped(api, link.site);
    let mut session = session(&scoped, Some(cancel));
    let video = video(&mut session, &link)?;
    let name = Some(video.name);
    if video.private {
        return Ok(Info {
            available: true,
            name,
            size: None,
            variant: None,
            variants: Vec::new(),
            restriction: Some(Error::Private),
        });
    }
    let variants = video.variants;
    let best = variants.first().cloned();
    let size = best.as_ref().filter(|v| !v.hls).map_or(Ok(None), |v| {
        probe_size(&mut session, &v.url, &video.referer)
    });
    if size == Err(Error::Cancelled) {
        return Err(Error::Cancelled);
    }
    Ok(Info {
        available: true,
        name,
        size: size.unwrap_or_default(),
        variant: best.map(|v| v.label),
        variants,
        restriction: size.err(),
    })
}

#[derive(Clone)]
pub struct File {
    cancel: CancelToken,
    link: Link,
    name: String,
    variant: Option<String>,
    referer: String,
    hls: bool,
    current: Arc<Mutex<Url>>,
}

impl fmt::Debug for File {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KvsFile")
            .field("name", &self.name)
            .field("variant", &self.variant)
            .field("hls", &self.hls)
            .finish_non_exhaustive()
    }
}

struct Resolved {
    media: Url,
    name: String,
    variant: Option<String>,
    referer: String,
    hls: bool,
}

fn resolve_inner(
    api: &(impl Api + ?Sized),
    link: &Link,
    cancel: &CancelToken,
) -> Result<Resolved, Error> {
    let scoped = Scoped(api, link.site);
    let mut session = session(&scoped, Some(cancel));
    let video = video(&mut session, link)?;
    let name = video.name;
    if video.private {
        return Err(Error::Private);
    }
    let variants = video.variants;
    let best = variants.into_iter().next().ok_or(Error::Unsupported)?;
    if best.hls {
        return Err(Error::Unsupported);
    }
    Ok(Resolved {
        media: best.url,
        name,
        variant: Some(best.label),
        referer: video.referer.as_str().to_owned(),
        hls: best.hls,
    })
}

impl File {
    pub fn resolve(url: &Url, cancel: &CancelToken) -> Result<Self, Error> {
        Self::open(&Net::new(scope())?, url, cancel)
    }

    pub(crate) fn open(
        api: &(impl Api + ?Sized),
        url: &Url,
        cancel: &CancelToken,
    ) -> Result<Self, Error> {
        let link = parse(url).ok_or(Error::Invalid)?;
        let resolved = resolve_inner(api, &link, cancel)?;
        Ok(Self {
            cancel: cancel.clone(),
            link,
            name: resolved.name,
            variant: resolved.variant,
            referer: resolved.referer,
            hls: resolved.hls,
            current: Arc::new(Mutex::new(resolved.media)),
        })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn variant(&self) -> Option<&str> {
        self.variant.as_deref()
    }

    #[must_use]
    pub fn is_hls(&self) -> bool {
        self.hls
    }

    #[must_use]
    pub fn referer(&self) -> &str {
        &self.referer
    }

    #[must_use]
    pub fn current_url(&self) -> Option<Url> {
        self.current.lock().ok().map(|u| u.clone())
    }

    #[must_use]
    pub fn max_chunks(&self, requested: usize) -> usize {
        requested.clamp(1, self.link.site.max_chunks)
    }

    pub fn get(
        &self,
        client: &crate::transport::Client,
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        self.fetch(&Net::with_client(client.clone(), scope()), headers)
    }

    pub(crate) fn fetch(
        &self,
        api: &(impl Api + ?Sized),
        headers: &HeaderMap,
    ) -> io::Result<Response> {
        let failed = io::Error::other;
        let mut headers = headers.clone();
        headers.insert(
            header::HeaderName::from_static("x-requested-with"),
            HeaderValue::from_static("XMLHttpRequest"),
        );
        if !headers.contains_key(header::REFERER)
            && let Ok(val) = HeaderValue::from_str(&self.referer)
        {
            headers.insert(header::REFERER, val);
        }
        let mut renewed = false;
        loop {
            let link = self
                .current
                .lock()
                .map_err(|_| failed(Error::Request))?
                .clone();
            let response = media(api, self.link.site, &link, &headers)?;
            let error = match usable(response) {
                Ok(response) => return Ok(response),
                Err(error) => error,
            };
            if renewed {
                return Err(failed(error));
            }
            renewed = true;
            let fresh = resolve_inner(api, &self.link, &self.cancel).map_err(failed)?;
            if fresh.variant != self.variant || fresh.hls {
                return Err(failed(Error::Unsupported));
            }
            *self.current.lock().map_err(|_| failed(Error::Request))? = fresh.media;
        }
    }
}

fn media(
    api: &(impl Api + ?Sized),
    site: &Site,
    start: &Url,
    headers: &HeaderMap,
) -> io::Result<Response> {
    let mut url = start.clone();
    for _ in 0..=MEDIA_REDIRECTS {
        if !site.allows(&url) {
            return Err(io::Error::other(Error::Unsupported));
        }
        let response = api.get(&url, headers, None)?;
        if let Some(secs) = crate::retry::response_delay(&response) {
            return Err(io::Error::other(Error::Unavailable(secs)));
        }
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(io::Error::other(Error::Unavailable(300)));
        }
        match hostweb::redirect(response.status(), response.headers(), &url) {
            Some(next) => url = next.map_err(|f| io::Error::other(Error::from(f)))?,
            None => return Ok(response),
        }
    }
    Err(io::Error::other(Error::Invalid))
}

fn usable(response: Response) -> Result<Response, Error> {
    let status = response.status();
    if status == StatusCode::NOT_FOUND || status == StatusCode::GONE {
        return Err(Error::Missing);
    }
    if !(status == StatusCode::OK || status == StatusCode::PARTIAL_CONTENT) {
        return Err(Error::Unavailable(300));
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let attachment = response.headers().contains_key(header::CONTENT_DISPOSITION);
    if crate::expect::error_document(response.headers()) || !attachment && mime.starts_with("text/")
    {
        return Err(Error::Unavailable(300));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hostweb::fixture::Fixture;
    use std::path::Path;

    fn video_fixture() -> Fixture {
        Fixture::new(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/video"))
    }

    #[test]
    fn decrypt_hash_matches_java_exact() {
        let raw = "function/0/https://kvs-demo.com/get_file/1/fedcba9876543210fedcba98765432108888/0/422/422_720p.mp4/";
        let dec = decrypt_hash(raw, "$543210987654321", 16).unwrap();
        assert_eq!(
            dec,
            "https://kvs-demo.com/get_file/1/26542e1649cab700df3789edb3fac1858888/0/422/422_720p.mp4/"
        );
    }

    #[test]
    fn patterns_and_link_id_match_java() {
        for raw in [
            "https://kvs-demo.com/video/422/crypted-demo/",
            "https://www.kvs-demo.com/videos/422/crypted-demo/",
            "https://kvs-demo.com/en/video/422/crypted-demo/",
            "https://kvs-demo.com/embed/422/",
        ] {
            let url = Url::parse(raw).unwrap();
            assert!(is_file(&url), "{raw}");
            assert_eq!(link_id(&url).as_deref(), Some("kvs-demo.com://422"));
        }
        let slug = Url::parse("https://kvs-demo.com/videos/only-slug/").unwrap();
        assert!(is_file(&slug));
        assert_eq!(link_id(&slug), None);

        for bad in [
            "https://kvs-demo.com/categories/music/",
            "https://kvs-demo.com/videos/422/",
            "https://other.example.test/video/422/crypted-demo/",
            "https://kvs-demo.com:8443/video/422/crypted-demo/",
        ] {
            assert!(!is_file(&Url::parse(bad).unwrap()), "{bad}");
        }
    }

    #[test]
    fn check_and_resolve_match_java_fixtures() {
        let fx = video_fixture();
        let cancel = CancelToken::default();

        let info = check_with(
            &fx,
            &Url::parse("https://www.kvs-demo.com/video/422/crypted-demo/").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(info.name.as_deref(), Some("crypted demo.mp4"));
        assert_eq!(info.variant.as_deref(), Some("720p"));
        assert_eq!(info.size, Some(4096));
        assert_eq!(info.variants.len(), 2);

        let file = File::open(
            &fx,
            &Url::parse("https://www.kvs-demo.com/video/422/crypted-demo/").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(
            file.current_url().unwrap().path(),
            "/get_file/1/26542e1649cab700df3789edb3fac1858888/0/422/422_720p.mp4/"
        );

        let plain = check_with(
            &fx,
            &Url::parse("https://kvs-demo.com/video/501/plain-demo/").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(plain.name.as_deref(), Some("plain demo.mp4"));
        assert_eq!(plain.variant.as_deref(), Some("1080p"));
        assert_eq!(plain.size, Some(4096));

        let trailer = check_with(
            &fx,
            &Url::parse("https://kvs-demo.com/videos/502/trailer-demo/").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(trailer.name.as_deref(), Some("trailer demo.mp4"));
        assert_eq!(trailer.variant.as_deref(), Some("720p"));

        let embed = check_with(
            &fx,
            &Url::parse("https://kvs-demo.com/embed/501/").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(embed.name.as_deref(), Some("Plain Demo.mp4"));
        assert_eq!(embed.variant.as_deref(), Some("480p"));

        let priv_info = check_with(
            &fx,
            &Url::parse("https://kvs-demo.com/videos/503/private-clip/").unwrap(),
            &cancel,
        )
        .unwrap();
        assert_eq!(priv_info.name.as_deref(), Some("private clip.mp4"));
        assert_eq!(priv_info.restriction, Some(Error::Private));
        assert_eq!(
            File::open(
                &fx,
                &Url::parse("https://kvs-demo.com/videos/503/private-clip/").unwrap(),
                &cancel,
            )
            .unwrap_err(),
            Error::Private
        );

        assert_eq!(
            check_with(
                &fx,
                &Url::parse("https://kvs-demo.com/videos/504/gone-clip/").unwrap(),
                &cancel,
            )
            .unwrap_err(),
            Error::Missing
        );
    }
}
