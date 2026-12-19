use super::{Error, media_host, net::retry_after_secs, safe_name};
use http::HeaderMap;
use regex::Regex;
use reqwest::Url;
use std::sync::OnceLock;

const WAIT_CONCURRENT_FREE_SECS: u64 = 300;
const WAIT_GENERAL_LIMIT_SECS: u64 = 3600;
const WAIT_BETWEEN_DOWNLOADS_SECS: u64 = 7200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PageMeta {
    pub(crate) name: Option<String>,
    pub(crate) size: Option<u64>,
    pub(crate) md5: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimerInfo {
    pub(crate) start_url: String,
    pub(crate) fid: String,
    pub(crate) wait_secs: u64,
}

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).unwrap_or_else(|_| unreachable!()))
}

pub(crate) fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos + 1..];
        if let Some(end) = rest.find(';').filter(|&e| e <= 10) {
            let entity = &rest[..end];
            if let Some(ch) = decode_entity(entity) {
                out.push(ch);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<char> {
    match entity {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" | "#39" | "#x27" | "#X27" => Some('\''),
        "nbsp" => Some(' '),
        s if s.starts_with("#x") || s.starts_with("#X") => u32::from_str_radix(&s[2..], 16)
            .ok()
            .and_then(char::from_u32),
        s if s.starts_with('#') => s[1..].parse::<u32>().ok().and_then(char::from_u32),
        _ => None,
    }
}

pub(crate) fn parse_file_size(raw: &str) -> Option<u64> {
    static DOUBLE: OnceLock<Regex> = OnceLock::new();
    static NUMBER: OnceLock<Regex> = OnceLock::new();
    static TB: OnceLock<Regex> = OnceLock::new();
    static GB: OnceLock<Regex> = OnceLock::new();
    static MB: OnceLock<Regex> = OnceLock::new();
    static KB: OnceLock<Regex> = OnceLock::new();

    let unit: u64 = if re(&TB, r"(?i)t((?:é|e)ra(?:-| )?)?(b|byte|ib|ig|o|octet)").is_match(raw) {
        1024_u64.pow(4)
    } else if re(&GB, r"(?i)g(iga(?:-| )?)?(b|byte|ib|ig|o|octet)").is_match(raw) {
        1024_u64.pow(3)
    } else if re(&MB, r"(?i)m((?:é|e)ga(?:-| )?)?(b|byte|ib|ig|o|octet)").is_match(raw) {
        1024_u64.pow(2)
    } else if re(&KB, r"(?i)k(ilo(?:-| )?)?(b|byte|ib|ig|o|octet)").is_match(raw) {
        1024
    } else {
        1
    };

    if let Some(caps) = re(&DOUBLE, r"(\d+)[.,:](\d+)").captures(raw) {
        let whole: u128 = caps.get(1)?.as_str().parse().ok()?;
        let frac_str = caps.get(2)?.as_str();
        let frac_digits = frac_str.len().min(9);
        let frac: u128 = frac_str[..frac_digits].parse().ok()?;
        let unit128 = u128::from(unit);
        let base = whole.checked_mul(unit128)?;
        if frac == 0 {
            return u64::try_from(base).ok();
        }
        let scale = 10_u128.pow(u32::try_from(frac_digits).ok()?);
        let extra = frac.checked_mul(unit128)?.checked_add(scale / 2)? / scale;
        return u64::try_from(base.checked_add(extra)?).ok();
    }
    let caps = re(&NUMBER, r"(\d+)").captures(raw)?;
    let whole: u64 = caps.get(1)?.as_str().parse().ok()?;
    whole.checked_mul(unit)
}

pub(crate) fn extract_meta(body: &str) -> PageMeta {
    static DOWNLOADING: OnceLock<Regex> = OnceLock::new();
    static TITLE: OnceLock<Regex> = OnceLock::new();
    static SIZE: OnceLock<Regex> = OnceLock::new();
    static MD5: OnceLock<Regex> = OnceLock::new();

    let raw_name = re(
        &DOWNLOADING,
        r#"(?i)Downloading\s*:\s*</strong>\s*<a\s+href=""[^>]*>([^<>"]+)<"#,
    )
    .captures(body)
    .or_else(|| re(&TITLE, r#"(?i)<title>\s*Download file\s*([^<>"]+)</title>"#).captures(body))
    .and_then(|c| c.get(1))
    .map(|m| decode_entities(m.as_str()));
    let name = raw_name.as_deref().and_then(safe_name);

    let size = re(&SIZE, r#"(?i)File size:\s*<strong>([^<>"]+)</strong>"#)
        .captures(body)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_file_size(m.as_str()));

    let md5 = re(&MD5, r">\s*MD5\s*:\s*([A-Fa-f0-9]{32})<")
        .captures(body)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_ascii_lowercase());

    PageMeta { name, size, md5 }
}

pub(crate) fn is_buy_file(url: &Url, body: &str) -> bool {
    let lower_url = url.as_str().to_ascii_lowercase();
    lower_url.contains("/site/pleaselogin")
        || lower_url.contains("/subscription/create")
        || body.contains("/wallet/BuyFile/id/")
}

pub(crate) fn check_offline(status: u16, url: &Url, body: &str, fid: &str, extended: bool) -> bool {
    static NOT_FOUND: OnceLock<Regex> = OnceLock::new();
    if status == 404 {
        return true;
    }
    if re(&NOT_FOUND, r"(?i)>\s*404 File not found").is_match(body) {
        return true;
    }
    extended && !url.as_str().contains(fid) && !is_buy_file(url, body)
}

fn json_error(body: &str) -> Option<String> {
    let trimmed = body.trim_start();
    if !trimmed.starts_with('{') {
        return None;
    }
    let parsed: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    if parsed.get("success").and_then(serde_json::Value::as_bool) != Some(false) {
        return None;
    }
    parsed
        .get("error")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

pub(crate) fn classify_error(
    status: u16,
    url: &Url,
    headers: &HeaderMap,
    body: &str,
    fid: &str,
    extended_offline: bool,
) -> Option<Error> {
    let x_error = headers
        .get("x-error")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let from_json = json_error(body);
    if x_error.eq_ignore_ascii_case("Unexpected range request")
        || from_json
            .as_deref()
            .is_some_and(|m| m.eq_ignore_ascii_case("Unexpected range request"))
    {
        return Some(Error::RangeRejected);
    }
    if let Some(msg) = from_json {
        if msg.to_ascii_lowercase().contains("denied by ip") {
            return Some(Error::RateLimited(WAIT_BETWEEN_DOWNLOADS_SECS));
        }
        return Some(Error::Fatal);
    }
    if check_offline(status, url, body, fid, extended_offline) {
        return Some(Error::Missing);
    }
    if let Some(err) = classify_limits(body) {
        return Some(err);
    }
    if let Some(err) = classify_access(url, body) {
        return Some(err);
    }
    classify_status(status, headers)
}

fn classify_limits(body: &str) -> Option<Error> {
    static DELAY: OnceLock<Regex> = OnceLock::new();
    static EXPIRED_DAILY: OnceLock<Regex> = OnceLock::new();
    static ALREADY: OnceLock<Regex> = OnceLock::new();
    static TEMP_UNAVAIL: OnceLock<Regex> = OnceLock::new();
    static HOURLY: OnceLock<Regex> = OnceLock::new();
    static DAILY: OnceLock<Regex> = OnceLock::new();
    static CONCURRENT: OnceLock<Regex> = OnceLock::new();
    static UNEXPECTED: OnceLock<Regex> = OnceLock::new();

    if body.contains("id=\"exceeded_storage\"") {
        return Some(Error::Unavailable(WAIT_GENERAL_LIMIT_SECS));
    }
    if let Some(caps) = re(
        &DELAY,
        r"(?i)Delay between downloads must be not less than (\d+) min",
    )
    .captures(body)
        && let Ok(mins) = caps[1].parse::<u64>()
    {
        return Some(Error::RateLimited(
            mins.saturating_mul(60)
                .clamp(60, WAIT_BETWEEN_DOWNLOADS_SECS),
        ));
    }
    if re(
        &EXPIRED_DAILY,
        r"(?i)>\s*Error\.\s*Link expired\.\s*You have reached your daily limit of downloads\.",
    )
    .is_match(body)
    {
        return Some(Error::RateLimited(WAIT_BETWEEN_DOWNLOADS_SECS));
    }
    if re(&ALREADY, r"(?i)>\s*File is already downloading\s*<").is_match(body) {
        return Some(Error::RateLimited(60));
    }
    if re(
        &TEMP_UNAVAIL,
        r"(?i)File is temporarily (?:not available|unavailable), please try again later",
    )
    .is_match(body)
    {
        return Some(Error::Unavailable(1800));
    }
    if re(
        &HOURLY,
        r"(?i)>\s*You have reached your hourly downloads limit\.",
    )
    .is_match(body)
        || re(
            &DAILY,
            r"(?i)>\s*You have reached your daily downloads limit",
        )
        .is_match(body)
    {
        return Some(Error::RateLimited(WAIT_GENERAL_LIMIT_SECS));
    }
    if re(
        &CONCURRENT,
        r"(?i)You can`t download more than 1 file at a time in free mode\.\s*<|>\s*Wish to remove the restrictions\?",
    )
    .is_match(body)
    {
        return Some(Error::RateLimited(WAIT_CONCURRENT_FREE_SECS));
    }
    if re(
        &UNEXPECTED,
        r"(?i)>\s*An unexpected error occurred\s*\.?\s*<",
    )
    .is_match(body)
    {
        return Some(Error::Unavailable(900));
    }
    None
}

fn classify_access(url: &Url, body: &str) -> Option<Error> {
    static SUBSCRIBER: OnceLock<Regex> = OnceLock::new();
    static PAID: OnceLock<Regex> = OnceLock::new();
    static FREE_SIZE: OnceLock<Regex> = OnceLock::new();
    static PREMIUM_ONLY: OnceLock<Regex> = OnceLock::new();
    static PASSWORD_FILE: OnceLock<Regex> = OnceLock::new();

    if re(
        &SUBSCRIBER,
        r#"The files of this publisher "[^"<>]+" can be downloaded only by subscribers\."#,
    )
    .is_match(body)
        || re(&PAID, r">\s*Buy for [0-9.]+ USD").is_match(body)
        || is_buy_file(url, body)
    {
        return Some(Error::AccountRequired);
    }
    if re(
        &FREE_SIZE,
        r"(?i)You can download files up to [\d\.]+ ?(?:MB|GB) in free mode",
    )
    .is_match(body)
        || re(
            &PREMIUM_ONLY,
            r"(?i)This file can be downloaded by premium only\s*</div>",
        )
        .is_match(body)
    {
        return Some(Error::PremiumOnly);
    }
    if re(
        &PASSWORD_FILE,
        r#"(?i)DownloadPasswordForm|name=["']file_password["']|This file is password protected|Enter password to download|Wrong file password"#,
    )
    .is_match(body)
    {
        return Some(Error::Password);
    }
    None
}

fn classify_status(status: u16, headers: &HeaderMap) -> Option<Error> {
    match status {
        429 => Some(Error::RateLimited(retry_after_secs(headers).unwrap_or(300))),
        403 | 503 => Some(Error::Unavailable(retry_after_secs(headers).unwrap_or(300))),
        416 => Some(Error::Unavailable(600)),
        500 => Some(Error::Unavailable(3600)),
        _ => None,
    }
}

pub(crate) fn extract_timer(body: &str) -> Option<TimerInfo> {
    static START_URL: OnceLock<Regex> = OnceLock::new();
    static FID: OnceLock<Regex> = OnceLock::new();
    static SECS: OnceLock<Regex> = OnceLock::new();

    let start_url = re(&START_URL, r"var startTimerUrl\s*=\s*'([^']+)';")
        .captures(body)?
        .get(1)?
        .as_str()
        .to_owned();
    let fid = re(&FID, r"var fid\s*=\s*(\d+);")
        .captures(body)?
        .get(1)?
        .as_str()
        .to_owned();
    let wait_secs: u64 = re(&SECS, r"var secs\s*=\s*(\d+);")
        .captures(body)?
        .get(1)?
        .as_str()
        .parse()
        .ok()?;
    Some(TimerInfo {
        start_url,
        fid,
        wait_secs,
    })
}

pub(crate) fn has_captcha(body: &str) -> bool {
    static CAPTCHA: OnceLock<Regex> = OnceLock::new();
    re(
        &CAPTCHA,
        r#"(?i)id=["']captchaform["']|cf-turnstile|challenges\.cloudflare\.com/turnstile|g-recaptcha|google\.com/recaptcha/api|api\.recaptcha\.net|api\.adsc(?:apchta|aptcha)\.com"#,
    )
    .is_match(body)
}

pub(crate) fn extract_download_url(body: &str) -> Option<Url> {
    static SESSION_URL: OnceLock<Regex> = OnceLock::new();
    static LOCATION_HREF: OnceLock<Regex> = OnceLock::new();
    static DOWNLOAD_PATH: OnceLock<Regex> = OnceLock::new();

    let raw = re(
        &SESSION_URL,
        r"'(https?://[A-Za-z0-9\-_]+\.[^/'\s]+//\?r=download/index&session_id=[A-Za-z0-9]+)'",
    )
    .captures(body)
    .or_else(|| {
        re(
            &LOCATION_HREF,
            r#"location\.href\s*=\s*'(https?://[^'<>"]+)'"#,
        )
        .captures(body)
    })
    .or_else(|| {
        re(
            &DOWNLOAD_PATH,
            r#"(https?://[^/\s"'<>]+/download/[^<>"'\s]+)"#,
        )
        .captures(body)
    })
    .and_then(|c| c.get(1))
    .map(|m| m.as_str())?;

    let mut url = Url::parse(raw).ok()?;
    if url.scheme() == "http" {
        url.set_scheme("https").ok()?;
    }
    let host = url.host_str()?;
    if url.scheme() != "https"
        || !media_host(host)
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url)
}

pub(crate) fn header_filename(headers: &HeaderMap) -> Option<String> {
    let raw = headers
        .get(http::header::CONTENT_DISPOSITION)?
        .to_str()
        .ok()?;
    let lower = raw.to_ascii_lowercase();
    let idx = lower.find("filename=")?;
    let value = raw[idx + 9..].trim();
    let unquoted = value
        .strip_prefix('"')
        .and_then(|v| v.split('"').next())
        .unwrap_or_else(|| value.split(';').next().unwrap_or(value));
    safe_name(unquoted)
}
