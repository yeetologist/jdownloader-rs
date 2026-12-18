pub(crate) fn clean(value: &str) -> &str {
    let value = value.trim_matches(|c| c <= ' ');
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if first == last && (first == b'"' || first == b'\'') {
            return value[1..value.len() - 1].trim_matches(|c| c <= ' ');
        }
    }
    value
}

pub(crate) fn normalized_domain(domain: &str) -> Option<String> {
    let domain = clean(domain).trim_start_matches('.');
    (!domain.is_empty()).then(|| domain.to_ascii_lowercase())
}

fn normalized_path(path: &str) -> &str {
    let path = clean(path);
    if path.starts_with('/') { path } else { "/" }
}

pub(crate) fn is_ip_address(host: &str) -> bool {
    host.contains(':') || host.parse::<std::net::Ipv4Addr>().is_ok()
}

#[must_use]
pub fn is_cookie_path_match(cookie_path: &str, path: &str) -> bool {
    let cookie_path = normalized_path(cookie_path);
    let path = if path.is_empty() { "/" } else { path };
    path == cookie_path
        || path.starts_with(cookie_path)
            && (cookie_path.ends_with('/') || path.as_bytes().get(cookie_path.len()) == Some(&b'/'))
}

#[must_use]
pub fn matches(
    domain: &str,
    host_only: bool,
    cookie_path: &str,
    secure: bool,
    host: &str,
    path: &str,
    https: bool,
) -> bool {
    if secure && !https {
        return false;
    }
    let host = host.to_ascii_lowercase();
    if let Some(domain) = normalized_domain(domain) {
        if is_ip_address(&host) && host != domain {
            return false;
        }
        if host_only && host != domain {
            return false;
        }
        if !format!(".{host}").ends_with(&format!(".{domain}")) {
            return false;
        }
    }
    is_cookie_path_match(cookie_path, path)
}
