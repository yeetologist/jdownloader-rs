#![forbid(unsafe_code)]

#[must_use]
pub fn host_of(url: &str) -> Option<String> {
    let text = url.replace('\\', "/");
    let scheme = text.find("://")?;
    let authority_start = scheme + 3;
    let end = text[authority_start..]
        .find(['/', '?', '#'])
        .map_or(text.len(), |offset| authority_start + offset);
    let mut authority = &text[authority_start..end];
    if let Some(user) = authority.rfind('@') {
        authority = &authority[user + 1..];
    }
    let host = if authority.starts_with('[') {
        let close = authority.find(']')?;
        if close + 1 < authority.len() && authority.as_bytes()[close + 1] != b':' {
            return None;
        }
        &authority[1..close]
    } else {
        authority
            .rsplit_once(':')
            .map_or(authority, |(host, _port)| host)
    };
    normalize_host(host)
}

fn normalize_host(host: &str) -> Option<String> {
    let mut normalized = host.trim_matches(|c: char| c <= ' ').to_lowercase();
    if normalized.starts_with('[') && normalized.ends_with(']') {
        normalized.remove(0);
        normalized.pop();
    }
    while normalized.ends_with('.') {
        normalized.pop();
    }
    (!normalized.is_empty()).then_some(normalized)
}

#[cfg(test)]
mod tests {
    use super::host_of;

    #[test]
    fn extracts_authority_variants() {
        let cases = [
            ("https://User@Example.COM:443/path", Some("example.com")),
            ("ws://[2001:DB8::1]:80/chat", Some("2001:db8::1")),
            ("https://example.com?x", Some("example.com")),
            ("https:\\\\Mixed.Example\\next", Some("mixed.example")),
        ];
        for (input, expected) in cases {
            assert_eq!(host_of(input).as_deref(), expected);
        }
    }

    #[test]
    fn rejects_missing_or_malformed_authority() {
        for input in [
            "example.com",
            "https://",
            "https://[abc",
            "https://[abc]x/path",
        ] {
            assert_eq!(host_of(input), None);
        }
    }

    #[test]
    fn preserves_java_authority_edge_cases() {
        assert_eq!(
            host_of("x://a@b@Final.Invalid:44/path").as_deref(),
            Some("final.invalid")
        );
        assert_eq!(host_of("x://:123"), None);
        assert_eq!(
            host_of("x://...Example.INVALID....").as_deref(),
            Some("...example.invalid")
        );
    }
}
