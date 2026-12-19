use super::Restriction;
use http::{HeaderMap, header};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_REASON_LEN: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionKind {
    PageChallenge,
    Turnstile,
    Recaptcha,
    HCaptcha,
    ImageCaptcha,
    Password,
    Login,
    Premium,
    RateLimited,
    AccessDenied,
    UnsupportedDynamic,
    Removed,
    Unavailable,
}

impl DetectionKind {
    #[must_use]
    pub const fn restriction(self) -> Restriction {
        match self {
            Self::PageChallenge
            | Self::Turnstile
            | Self::Recaptcha
            | Self::HCaptcha
            | Self::ImageCaptcha => Restriction::Captcha,
            Self::Password => Restriction::Password,
            Self::Login => Restriction::Account,
            Self::Premium => Restriction::Premium,
            Self::RateLimited => Restriction::RateLimited,
            Self::AccessDenied => Restriction::Private,
            Self::UnsupportedDynamic => Restriction::Unsupported,
            Self::Removed => Restriction::Removed,
            Self::Unavailable => Restriction::Unavailable,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PageChallenge => "browser verification challenge",
            Self::Turnstile => "Cloudflare Turnstile challenge",
            Self::Recaptcha => "reCAPTCHA verification required",
            Self::HCaptcha => "hCaptcha verification required",
            Self::ImageCaptcha => "image CAPTCHA required",
            Self::Password => "password required",
            Self::Login => "login or account required",
            Self::Premium => "premium account required",
            Self::RateLimited => "rate or quota limit active",
            Self::AccessDenied => "access denied (HTTP 403)",
            Self::UnsupportedDynamic => "unsupported dynamic or interactive page",
            Self::Removed => "removed or offline",
            Self::Unavailable => "temporarily unavailable",
        }
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::PageChallenge => "page_challenge",
            Self::Turnstile => "turnstile",
            Self::Recaptcha => "recaptcha",
            Self::HCaptcha => "hcaptcha",
            Self::ImageCaptcha => "image_captcha",
            Self::Password => "password",
            Self::Login => "login",
            Self::Premium => "premium",
            Self::RateLimited => "rate_limited",
            Self::AccessDenied => "access_denied",
            Self::UnsupportedDynamic => "unsupported_dynamic",
            Self::Removed => "removed",
            Self::Unavailable => "unavailable",
        }
    }

    #[must_use]
    pub const fn is_challenge(self) -> bool {
        matches!(
            self,
            Self::PageChallenge
                | Self::Turnstile
                | Self::Recaptcha
                | Self::HCaptcha
                | Self::ImageCaptcha
        )
    }

    #[must_use]
    pub const fn needs_attention(self) -> bool {
        !matches!(self, Self::Removed | Self::Unavailable)
    }

    #[must_use]
    pub const fn browser_only_note(self) -> Option<&'static str> {
        match self {
            Self::PageChallenge
            | Self::Turnstile
            | Self::Recaptcha
            | Self::HCaptcha
            | Self::ImageCaptcha => Some(
                "Browser verification does not transfer authorization to Rust; open the provider page in your browser and import the completed file if needed.",
            ),
            Self::Login | Self::Premium => Some(
                "Authenticated or premium browser sessions are not extracted automatically; complete the download in your browser and import the file if needed.",
            ),
            Self::UnsupportedDynamic => Some(
                "Dynamic or interactive provider pages are not executed automatically; open the original provider page in your browser.",
            ),
            Self::AccessDenied => Some(
                "The server denied direct access without presenting a supported anonymous path; open the original provider page in your browser to review.",
            ),
            Self::Password | Self::RateLimited | Self::Removed | Self::Unavailable => None,
        }
    }

    #[must_use]
    pub fn from_restriction(restriction: Restriction) -> Self {
        match restriction {
            Restriction::Captcha => Self::PageChallenge,
            Restriction::Password => Self::Password,
            Restriction::Account => Self::Login,
            Restriction::Premium => Self::Premium,
            Restriction::RateLimited => Self::RateLimited,
            Restriction::Removed => Self::Removed,
            Restriction::Private => Self::AccessDenied,
            Restriction::Unavailable => Self::Unavailable,
            Restriction::Unsupported => Self::UnsupportedDynamic,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detection {
    pub kind: DetectionKind,
    pub restriction: Restriction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_secs: Option<u64>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation: Option<String>,
}

impl Detection {
    #[must_use]
    pub fn new(kind: DetectionKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            restriction: kind.restriction(),
            retry_after_secs: None,
            reason: sanitize_reason(&reason.into()),
            limitation: kind.browser_only_note().map(str::to_owned),
        }
    }

    #[must_use]
    pub fn with_retry_after(mut self, secs: Option<u64>) -> Self {
        self.retry_after_secs = secs;
        self
    }

    #[must_use]
    pub fn from_kind(kind: DetectionKind) -> Self {
        Self::new(kind, kind.label())
    }
}

#[must_use]
pub fn sanitize_reason(raw: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for ch in raw.chars() {
        if ch.is_control() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
        if out.len() >= MAX_REASON_LEN {
            break;
        }
    }
    out.trim().to_owned()
}

fn compile(cell: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

fn matches_pattern(cell: &'static OnceLock<Option<Regex>>, pattern: &str, text: &str) -> bool {
    compile(cell, pattern).is_some_and(|re| re.is_match(text))
}

#[must_use]
pub fn parse_retry_after_secs(headers: &HeaderMap) -> Option<u64> {
    let value = headers.get(header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(secs) = value.parse::<u64>() {
        return Some(secs);
    }
    let at = httpdate::parse_http_date(value).ok()?;
    let now = SystemTime::now();
    let now_secs = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let at_secs = at.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(at_secs.saturating_sub(now_secs))
}

#[must_use]
pub fn detect_page_challenge(
    status: u16,
    headers: Option<&HeaderMap>,
    html: &str,
) -> Option<DetectionKind> {
    static INTERSTITIAL: OnceLock<Option<Regex>> = OnceLock::new();
    static JUST_A_MOMENT: OnceLock<Option<Regex>> = OnceLock::new();
    static CHALLENGE_FORM: OnceLock<Option<Regex>> = OnceLock::new();
    static DDOS_GUARD: OnceLock<Option<Regex>> = OnceLock::new();

    if headers.is_some_and(|h| {
        h.get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("challenge"))
    }) {
        return Some(DetectionKind::PageChallenge);
    }

    if matches_pattern(
        &INTERSTITIAL,
        r"(?i)cf-browser-verification|cdn-cgi/challenge-platform|_cf_chl_(?:opt|ctx|tk)|cf-chl-bypass",
        html,
    ) {
        return Some(DetectionKind::PageChallenge);
    }
    if matches_pattern(
        &CHALLENGE_FORM,
        r#"(?i)<form\b[^>]*\bid\s*=\s*["'](?:challenge-form|ChallengeForm)["']"#,
        html,
    ) {
        return Some(DetectionKind::PageChallenge);
    }
    if matches_pattern(
        &JUST_A_MOMENT,
        r"(?is)<title>\s*Just a moment\.\.\.\s*</title>",
        html,
    ) {
        return Some(DetectionKind::PageChallenge);
    }
    if matches!(status, 403 | 503)
        && html.contains("Just a moment...")
        && (html.contains("cloudflare")
            || html.contains("Cloudflare")
            || html.contains("challenge"))
    {
        return Some(DetectionKind::PageChallenge);
    }
    if matches_pattern(
        &DDOS_GUARD,
        r"(?is)<title>\s*DDoS-Guard\s*</title>|check\.ddos-guard\.net/check\.js",
        html,
    ) {
        return Some(DetectionKind::PageChallenge);
    }
    None
}

fn has_turnstile_widget(fragment: &str) -> bool {
    static CLASS: OnceLock<Option<Regex>> = OnceLock::new();
    static RENDER: OnceLock<Option<Regex>> = OnceLock::new();
    static DOOD: OnceLock<Option<Regex>> = OnceLock::new();

    matches_pattern(
        &CLASS,
        r#"(?i)\b(?:class|id)\s*=\s*["'][^"']*\bcf-turnstile\b"#,
        fragment,
    ) || matches_pattern(&RENDER, r"(?i)\bturnstile\.render\s*\(", fragment)
        || (fragment.contains("op=validate&gc_response=")
            && matches_pattern(
                &DOOD,
                r"(?i)cf-turnstile|challenges\.cloudflare\.com/turnstile",
                fragment,
            ))
}

fn has_hcaptcha_widget(fragment: &str) -> bool {
    static CLASS: OnceLock<Option<Regex>> = OnceLock::new();
    static RENDER: OnceLock<Option<Regex>> = OnceLock::new();

    matches_pattern(
        &CLASS,
        r#"(?i)\b(?:class|id)\s*=\s*["'][^"']*\bh-captcha\b|\bdata-hcaptcha-sitekey\s*="#,
        fragment,
    ) || matches_pattern(&RENDER, r"(?i)\bhcaptcha\.render\s*\(", fragment)
}

fn has_recaptcha_widget(form: Option<&str>, html: &str) -> bool {
    static CLASS: OnceLock<Option<Regex>> = OnceLock::new();
    static SITEKEY_IN_FORM: OnceLock<Option<Regex>> = OnceLock::new();
    static LEGACY_IN_FORM: OnceLock<Option<Regex>> = OnceLock::new();
    static DDL_AJAX: OnceLock<Option<Regex>> = OnceLock::new();

    let scope = form.unwrap_or(html);
    if matches_pattern(
        &CLASS,
        r#"(?i)\b(?:class|id)\s*=\s*["'][^"']*\bg-recaptcha\b"#,
        scope,
    ) {
        return true;
    }
    if html.contains("op=validate&gc_response=") {
        return true;
    }
    if matches_pattern(&DDL_AJAX, r#"(?i)\$\.post\(\s*"/ddl""#, html) {
        return true;
    }
    if let Some(form_html) = form
        && (matches_pattern(
            &SITEKEY_IN_FORM,
            r#"(?i)\bdata-sitekey\s*=\s*["'][^"']+["']"#,
            form_html,
        ) || matches_pattern(
            &LEGACY_IN_FORM,
            r"(?i)api\.recaptcha\.net|google\.com/recaptcha/api/",
            form_html,
        ))
    {
        return true;
    }
    matches_pattern(
        &LEGACY_IN_FORM,
        r"(?i)<(?:iframe|form|div)\b[^>]*(?:api\.recaptcha\.net|google\.com/recaptcha/api/)",
        html,
    )
}

fn has_image_captcha(html: &str) -> bool {
    static IMG: OnceLock<Option<Regex>> = OnceLock::new();
    static FORM: OnceLock<Option<Regex>> = OnceLock::new();
    static ADSCAPTCHA: OnceLock<Option<Regex>> = OnceLock::new();

    matches_pattern(
        &IMG,
        r#"(?i)<img\b[^>]*\bsrc\s*=\s*["'][^"']*/captchas/[^"']*["']|/captchas/[a-z0-9_-]+\.(?:jpe?g|png|gif)"#,
        html,
    ) || matches_pattern(
        &FORM,
        r#"(?i)<form\b[^>]*\b(?:id|name)\s*=\s*["'](?:captchaform|form_captcha)["']"#,
        html,
    ) || html
        .to_ascii_lowercase()
        .contains(";background:#ccc;text-align")
        || matches_pattern(&ADSCAPTCHA, r"(?i)api\.adsc(?:apchta|aptcha)\.com", html)
}

#[must_use]
pub fn detect_embedded_captcha(form: Option<&str>, html: &str) -> Option<DetectionKind> {
    let scope = form.unwrap_or(html);
    if has_turnstile_widget(scope) || has_turnstile_widget(html) {
        return Some(DetectionKind::Turnstile);
    }
    if has_hcaptcha_widget(scope) || has_hcaptcha_widget(html) {
        return Some(DetectionKind::HCaptcha);
    }
    if has_recaptcha_widget(form, html) {
        return Some(DetectionKind::Recaptcha);
    }
    if has_image_captcha(scope) || has_image_captcha(html) {
        return Some(DetectionKind::ImageCaptcha);
    }
    None
}

#[must_use]
pub fn detect_html_challenge(
    status: u16,
    headers: Option<&HeaderMap>,
    form: Option<&str>,
    html: &str,
) -> Option<Detection> {
    if let Some(kind) = detect_page_challenge(status, headers, html) {
        return Some(Detection::from_kind(kind));
    }
    detect_embedded_captcha(form, html).map(Detection::from_kind)
}

#[must_use]
pub fn detect_http_restriction(
    status: u16,
    headers: Option<&HeaderMap>,
    html: &str,
) -> Option<Detection> {
    if let Some(challenge) = detect_html_challenge(status, headers, None, html) {
        return Some(challenge);
    }
    let retry_after = headers.and_then(parse_retry_after_secs);
    match status {
        429 => Some(Detection::from_kind(DetectionKind::RateLimited).with_retry_after(retry_after)),
        401 => Some(Detection::from_kind(DetectionKind::Login)),
        403 => Some(Detection::from_kind(DetectionKind::AccessDenied)),
        404 | 410 => Some(Detection::from_kind(DetectionKind::Removed)),
        503 => Some(Detection::from_kind(DetectionKind::Unavailable).with_retry_after(retry_after)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    #[test]
    fn distinguishes_page_challenge_from_embedded_widgets() {
        let cf_page = "<html><head><title>Just a moment...</title></head><body class='cf-browser-verification'></body></html>";
        assert_eq!(
            detect_html_challenge(403, None, None, cf_page).map(|d| d.kind),
            Some(DetectionKind::PageChallenge)
        );

        let turnstile = r#"<form method="post"><div class="cf-turnstile" data-sitekey="0x4AAAAAA"></div></form>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, turnstile).map(|d| d.kind),
            Some(DetectionKind::Turnstile)
        );

        let recaptcha =
            r#"<form method="post"><div class="g-recaptcha" data-sitekey="6LcTest"></div></form>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, recaptcha).map(|d| d.kind),
            Some(DetectionKind::Recaptcha)
        );

        let hcaptcha =
            r#"<form method="post"><div class="h-captcha" data-sitekey="hc-key"></div></form>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, hcaptcha).map(|d| d.kind),
            Some(DetectionKind::HCaptcha)
        );

        let image = r#"<form><img src="/captchas/abc123.jpg"><input name="code"></form>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, image).map(|d| d.kind),
            Some(DetectionKind::ImageCaptcha)
        );
    }

    #[test]
    fn incidental_script_references_do_not_claim_captcha() {
        let incidental_turnstile = r#"<html><head><script src="https://challenges.cloudflare.com/turnstile/v0/api.js" async defer></script></head><body><h1>Public File</h1><a href="/dl/ok.bin">Download</a></body></html>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, incidental_turnstile),
            None
        );

        let incidental_hcaptcha = r#"<html><head><script src="https://js.hcaptcha.com/1/api.js"></script></head><body><p>Normal file page</p></body></html>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, incidental_hcaptcha),
            None
        );

        let incidental_recaptcha = r#"<html><head><script src="https://www.google.com/recaptcha/api.js"></script></head><body><p>Protected by recaptcha notice in footer</p></body></html>"#;
        assert_eq!(
            detect_html_challenge(200, None, None, incidental_recaptcha),
            None
        );
    }

    #[test]
    fn generic_403_is_access_denied_not_captcha_or_removed() {
        let body =
            "<html><head><title>403 Forbidden</title></head><body>Access denied</body></html>";
        let det = detect_http_restriction(403, None, body).expect("403 detected");
        assert_eq!(det.kind, DetectionKind::AccessDenied);
        assert_eq!(det.restriction, Restriction::Private);
        assert!(!det.kind.is_challenge());
    }

    #[test]
    fn confirmed_challenge_wins_even_with_player_markup() {
        let html = r#"<div class="cf-turnstile" data-sitekey="0x4AAA"></div><video src="/stream.mp4"></video>'/pass_md5/example'"#;
        let det = detect_html_challenge(200, None, None, html).expect("challenge detected");
        assert_eq!(det.kind, DetectionKind::Turnstile);
    }

    #[test]
    fn rate_limit_preserves_retry_after_header() {
        let mut headers = HeaderMap::new();
        headers.insert(header::RETRY_AFTER, HeaderValue::from_static("900"));
        let det = detect_http_restriction(429, Some(&headers), "Too Many Requests")
            .expect("429 detected");
        assert_eq!(det.kind, DetectionKind::RateLimited);
        assert_eq!(det.retry_after_secs, Some(900));
    }

    #[test]
    fn cf_mitigated_header_triggers_page_challenge() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-mitigated", HeaderValue::from_static("challenge"));
        let det = detect_http_restriction(403, Some(&headers), "<html></html>")
            .expect("cf-mitigated detected");
        assert_eq!(det.kind, DetectionKind::PageChallenge);
    }
}
