use crate::{
    case::equals_ignore_case as named,
    scope::{clean, is_ip_address, normalized_domain},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSite {
    Lax,
    Strict,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub key: String,
    pub value: Option<String>,
    pub domain: String,
    pub path: String,
    pub host_only: bool,
    pub secure: bool,
    pub same_site: Option<SameSite>,
}

fn java_trim(text: &str) -> &str {
    text.trim_matches(|c| c <= ' ')
}

fn attribute_path(value: Option<&str>) -> Option<String> {
    let path = clean(value?);
    path.starts_with('/').then(|| path.to_owned())
}

fn default_path(path: &str) -> String {
    match path.rfind('/') {
        Some(index) if index > 0 && path.starts_with('/') => path[..index].to_owned(),
        _ => "/".to_owned(),
    }
}

fn idn_ascii(text: &str) -> Option<String> {
    if text.is_empty() || text == "." {
        return Some(text.to_owned());
    }
    let body = text.strip_suffix('.').unwrap_or(text);
    body.split('.')
        .all(|label| !label.is_empty() && label.chars().count() <= 63)
        .then(|| text.to_ascii_lowercase())
}

fn valid_domain(host: &str, domain: &str) -> bool {
    let (Some(normalized), Some(host)) = (idn_ascii(java_trim(domain)), idn_ascii(java_trim(host)))
    else {
        return false;
    };
    let normalized = normalized.strip_prefix('.').unwrap_or(&normalized);
    if host == normalized {
        return true;
    }
    !normalized.is_empty() && normalized.contains('.') && host.ends_with(&format!(".{normalized}"))
}

fn pair(token: &str) -> (&str, Option<&str>) {
    match token.split_once('=') {
        Some((key, value)) => (java_trim(key), Some(java_trim(value))),
        None => (java_trim(token), None),
    }
}

#[must_use]
pub fn parse(host: &str, path: &str, secure: bool, header: &str) -> Option<Cookie> {
    let mut tokens = header
        .split(';')
        .filter(|token| !token.is_empty())
        .map(java_trim)
        .filter(|token| !token.is_empty())
        .map(pair);
    let (key, value) = tokens.next()?;
    if key.is_empty() {
        return None;
    }
    let mut cookie = Cookie {
        key: key.to_owned(),
        value: value.map(str::to_owned),
        domain: normalized_domain(host)?,
        path: default_path(path),
        host_only: true,
        secure: false,
        same_site: None,
    };
    for (key, value) in tokens.filter(|(key, _)| !key.is_empty()) {
        if named(key, "samesite") {
            cookie.same_site = match value {
                Some(text) if named(text, "lax") => Some(SameSite::Lax),
                Some(text) if named(text, "strict") => Some(SameSite::Strict),
                Some(text) if named(text, "none") => Some(SameSite::None),
                _ => None,
            };
        } else if named(key, "path") {
            if let Some(path) = attribute_path(value) {
                cookie.path = path;
            }
        } else if named(key, "domain") {
            if let Some(domain) = value.and_then(normalized_domain) {
                cookie.domain = domain;
                cookie.host_only = false;
            }
        } else if named(key, "secure") {
            cookie.secure = true;
        }
    }
    let ip_host = is_ip_address(host.trim_start_matches('.'));
    if ip_host {
        cookie.host_only = true;
    }
    let scoped = if ip_host {
        cookie.domain.eq_ignore_ascii_case(host)
    } else {
        !is_ip_address(&cookie.domain)
    };
    let valid = scoped && (secure || !cookie.secure) && !host.is_empty();
    (valid && valid_domain(host, &cookie.domain)).then_some(cookie)
}

impl Cookie {
    #[must_use]
    pub fn matches(&self, host: &str, path: &str, https: bool) -> bool {
        crate::scope::matches(
            &self.domain,
            self.host_only,
            &self.path,
            self.secure,
            host,
            path,
            https,
        )
    }
}
