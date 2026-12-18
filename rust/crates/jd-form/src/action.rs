use std::fmt::Write;

#[derive(Clone, Debug)]
struct Url {
    protocol: String,
    authority: Option<String>,
    user_info: Option<String>,
    host: String,
    port: i32,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

const OTHERS: [char; 17] = [
    '\u{2047}', '\u{2048}', '\u{2049}', '\u{2100}', '\u{2101}', '\u{2105}', '\u{2106}', '\u{2a74}',
    '\u{fe55}', '\u{fe56}', '\u{fe5f}', '\u{fe6b}', '\u{ff03}', '\u{ff0f}', '\u{ff1a}', '\u{ff1f}',
    '\u{ff20}',
];

fn java_trim(text: &str) -> &str {
    text.trim_matches(|c| c <= ' ')
}

fn is_empty(value: Option<&str>) -> bool {
    value.is_none_or(|text| java_trim(text).is_empty())
}

fn no_terminators(text: &str) -> bool {
    !text
        .chars()
        .any(|c| matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

fn has_prefix(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn excluded(c: char) -> bool {
    c < ' ' || matches!(c, '#' | '/' | '?' | '\\' | '\u{7f}')
}

impl Url {
    fn parse(spec: &str) -> Option<Self> {
        let spec = java_trim(spec);
        let colon = spec.find([':', '/'])?;
        let protocol = spec[..colon].to_ascii_lowercase();
        if !spec[colon..].starts_with(':') || !matches!(protocol.as_str(), "http" | "https" | "ftp")
        {
            return None;
        }
        let rest = &spec[colon + 1..];
        let (rest, fragment) = rest
            .split_once('#')
            .map_or((rest, None), |(head, tail)| (head, Some(tail.to_owned())));
        let (mut rest, query) = rest
            .split_once('?')
            .map_or((rest, None), |(head, tail)| (head, Some(tail.to_owned())));
        let mut url = Self {
            protocol,
            authority: None,
            user_info: None,
            host: String::new(),
            port: -1,
            path: String::new(),
            query,
            fragment,
        };
        if rest.starts_with("//") && !rest.starts_with("////") {
            let after = &rest[2..];
            let end = after.find('/').unwrap_or(after.len());
            url.authority_from(&after[..end])?;
            rest = &after[end..];
        }
        url.path = if rest.is_empty() || rest.starts_with('/') || url.authority.is_none() {
            rest.to_owned()
        } else {
            format!("/{rest}")
        };
        url.check()?;
        Some(url)
    }

    fn authority_from(&mut self, authority: &str) -> Option<()> {
        self.authority = Some(authority.to_owned());
        let host = match authority.split_once('@') {
            Some((_, host)) if host.contains('@') => None,
            Some((user, host)) => {
                self.user_info = Some(user.to_owned());
                Some(host)
            }
            None => Some(authority),
        };
        if let Some(host) = host {
            let (name, port) = if host.starts_with('[') {
                let end = host.find(']')?;
                host[1..end].parse::<std::net::Ipv6Addr>().ok()?;
                let suffix = &host[end + 1..];
                (
                    &host[..=end],
                    if suffix.is_empty() {
                        ""
                    } else {
                        suffix.strip_prefix(':')?
                    },
                )
            } else {
                host.split_once(':').unwrap_or((host, ""))
            };
            if !port.is_empty() {
                self.port = port.parse().ok()?;
            }
            name.clone_into(&mut self.host);
        }
        (self.port >= -1).then_some(())
    }

    fn check(&self) -> Option<()> {
        let host_bad =
            |c: char| excluded(c) || matches!(c, ':' | '@' | '[' | ']') || OTHERS.contains(&c);
        let user_bad = |c: char| excluded(c) || matches!(c, '@' | '[' | ']');
        let ok = (self.host.starts_with('[') || !self.host.contains(host_bad))
            && !self
                .user_info
                .as_deref()
                .unwrap_or_default()
                .contains(user_bad)
            && !self
                .authority
                .as_deref()
                .unwrap_or_default()
                .contains(excluded);
        ok.then_some(())
    }

    fn render(&self) -> String {
        let mut text = format!("{}:", self.protocol);
        if let Some(authority) = self.authority.as_deref().filter(|a| !a.is_empty()) {
            text.push_str("//");
            text.push_str(authority);
        }
        text.push_str(&self.path);
        if let Some(query) = &self.query {
            text.push('?');
            text.push_str(query);
        }
        if let Some(fragment) = &self.fragment {
            text.push('#');
            text.push_str(fragment);
        }
        text
    }

    fn compose(&self, user_info: bool, query: bool, fragment: bool) -> String {
        let mut text = format!("{}://", self.protocol);
        if let Some(user) = self
            .user_info
            .as_deref()
            .filter(|u| user_info && !u.is_empty())
        {
            text.push_str(user);
            text.push('@');
        }
        text.push_str(&self.host.to_lowercase());
        if self.port != -1 {
            let _ = write!(text, ":{}", self.port);
        }
        if self.path.is_empty() {
            text.push('/');
        } else {
            let path = encode_path(&self.path);
            if !path.starts_with('/') {
                text.push('/');
            }
            text.push_str(&path);
        }
        if let Some(value) = self.query.as_deref().filter(|q| query && !q.is_empty()) {
            text.push('?');
            text.push_str(value);
        }
        if let Some(value) = self
            .fragment
            .as_deref()
            .filter(|f| fragment && !f.is_empty())
        {
            text.push('#');
            text.push_str(value);
        }
        text
    }

    fn strip(&self, query: bool, user_info: bool, fragment: bool) -> Option<Self> {
        if (query || self.query.is_none())
            && (user_info || self.user_info.is_none())
            && (fragment || self.fragment.is_none())
        {
            return Some(self.clone());
        }
        create(&self.compose(user_info, query, fragment))
    }
}

fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '"' => out.push_str("%22"),
            '[' => out.push_str("%5B"),
            ']' => out.push_str("%5D"),
            '{' => out.push_str("%7B"),
            '}' => out.push_str("%7D"),
            c if c.is_ascii() => out.push(c),
            c => {
                for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
        }
    }
    out
}

fn fix_slashes(url: &str) -> String {
    if let Some((scheme, rest)) = url.split_once(':') {
        let lower = scheme.to_ascii_lowercase();
        if matches!(lower.as_str(), "http" | "https" | "ftp") && rest.starts_with('/') {
            return format!("{scheme}://{}", rest.trim_start_matches('/'));
        }
    }
    url.to_owned()
}

fn create(url: &str) -> Option<Url> {
    let trimmed = java_trim(url);
    let mut parsed = Url::parse(&trimmed.replace(' ', "%20"))?;
    if parsed.host.is_empty() {
        parsed = Url::parse(&fix_slashes(trimmed).replace(' ', "%20"))?;
    }
    Url::parse(&parsed.compose(true, true, true))
}

fn fix_traversal(url: Url) -> Option<Url> {
    if !url.path.contains("./") {
        return Some(url);
    }
    let mut parts: Vec<Option<&str>> = url.path.split('/').map(Some).collect();
    while parts.last() == Some(&Some("")) {
        parts.pop();
    }
    for i in 0..parts.len() {
        match parts[i] {
            Some(".") => parts[i] = None,
            Some("..") => {
                if let Some(j) = (1..i).rev().find(|&j| parts[j].is_some()) {
                    parts[j] = None;
                }
                parts[i] = None;
            }
            Some("") if i > 0 => parts[i] = Some("/"),
            _ => {}
        }
    }
    let mut text = format!("{}://", url.protocol);
    if let Some(user) = &url.user_info {
        text.push_str(user);
        text.push('@');
    }
    text.push_str(&url.host);
    if url.port != -1 {
        let _ = write!(text, ":{}", url.port);
    }
    text.push('/');
    let last = parts.len().saturating_sub(1);
    for (i, part) in parts.iter().enumerate() {
        if let Some(part) = part.filter(|p| !p.is_empty() && *p != "/") {
            text.push_str(part);
            if i != last && !text.ends_with('/') {
                text.push('/');
            }
        }
    }
    if url.path.ends_with('/') && !text.ends_with('/') {
        text.push('/');
    }
    if let Some(query) = &url.query {
        text.push('?');
        text.push_str(query);
    }
    if let Some(fragment) = &url.fragment {
        text.push('#');
        text.push_str(fragment);
    }
    create(&text)
}

fn base_url(url: &Url) -> Option<String> {
    let text = url.strip(false, true, false)?.render();
    let base = (0..text.len()).find_map(|start| {
        let rest = text.get(start..)?;
        let skip = ["https://", "http://"]
            .into_iter()
            .find(|prefix| has_prefix(rest, prefix))?
            .len();
        let slash = rest.rfind('/').filter(|&slash| slash > skip)?;
        Some(&rest[..slash])
    });
    Some(match base {
        None => format!("{text}/"),
        Some(base) if base.ends_with('/') => base.to_owned(),
        Some(base) => format!("{base}/"),
    })
}

fn with_query(url: &Url, query: &str) -> Option<String> {
    let stripped = url.strip(false, false, false)?;
    let mut text = stripped.render();
    if stripped.path.is_empty() {
        text.push('/');
    }
    text.push_str(query);
    Some(create(&text)?.render())
}

fn port_relative(location: &str) -> bool {
    location.strip_prefix(':').is_some_and(|rest| {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        digits > 0 && rest[digits..].starts_with('/') && no_terminators(rest)
    })
}

fn parse_location(url: &Url, location: &str) -> Option<String> {
    let location = java_trim(location).replace(' ', "%20");
    let after = |prefix: &str| {
        has_prefix(&location, prefix)
            && location.len() > prefix.len()
            && no_terminators(&location[prefix.len()..])
    };
    let resolved = if after("ftp:/") || after("file:/") {
        return None;
    } else if after("http:/") || after("https:/") {
        create(&location)?
    } else if port_relative(&location) {
        create(&format!("{}://{}{location}", url.protocol, url.host))?
    } else if location.starts_with("//") {
        create(&format!("{}:{location}", url.protocol))?
    } else if location.starts_with('/') {
        let port = if url.port == -1 {
            String::new()
        } else {
            format!(":{}", url.port)
        };
        create(&format!("{}://{}{port}{location}", url.protocol, url.host))?
    } else if let Some(query) = location.strip_prefix('?') {
        if is_empty(Some(query)) {
            return Some(create(&url.strip(false, false, false)?.render())?.render());
        }
        return with_query(url, &location);
    } else if let Some(query) = location.strip_prefix('&') {
        if is_empty(Some(query)) {
            return Some(create(&url.strip(true, false, false)?.render())?.render());
        }
        let mut joined = String::from("?");
        if let Some(existing) = url.query.as_deref().filter(|q| !q.is_empty()) {
            joined.push_str(existing);
            if !existing.ends_with('&') {
                joined.push('&');
            }
        }
        joined.push_str(query);
        return with_query(url, &joined);
    } else if location.starts_with('#') || is_empty(Some(&location)) {
        return Some(url.render());
    } else {
        create(&format!("{}{location}", base_url(url)?))?
    };
    Some(fix_traversal(resolved)?.render())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    MalformedBase,
    InvalidLocation,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::MalformedBase => "malformed base URL",
            Self::InvalidLocation => "invalid action location",
        })
    }
}

impl std::error::Error for Error {}

pub fn resolve(base: Option<&str>, action: Option<&str>) -> Result<Option<String>, Error> {
    let base = match base {
        Some(text) => Some(Url::parse(text).ok_or(Error::MalformedBase)?),
        None => None,
    };
    if let (Some(""), Some(base)) = (action, &base) {
        return Ok(Some(base.render()));
    }
    let secure = base.as_ref().is_some_and(|url| url.protocol == "https");
    let action_https = action.is_some_and(|a| a.starts_with("https://"));
    let action_http = action.is_some_and(|a| a.starts_with("http://"));
    let absolute = |a: &str| {
        let rest = a
            .strip_prefix("https://")
            .or_else(|| a.strip_prefix("http://"));
        rest.is_some_and(|rest| !rest.is_empty() && no_terminators(rest))
    };
    let result = match (&base, action) {
        (Some(url), Some(action)) if !is_empty(Some(action)) => {
            parse_location(url, action).ok_or(Error::InvalidLocation)?
        }
        (_, Some(action)) if !is_empty(Some(action)) && absolute(action) => {
            action.replace(' ', "%20")
        }
        (Some(url), _) => url.render(),
        _ => return Ok(None),
    };
    if secure && (action_https || !action_http) {
        return Ok(Some(result.replacen("http://", "https://", 1)));
    }
    let fixed = Url::parse(&result).and_then(fix_traversal);
    Ok(Some(fixed.map_or(result, |url| url.render())))
}

pub(crate) fn locate(action: &str, location: &str) -> Result<String, Error> {
    let url = create(action).ok_or(Error::MalformedBase)?;
    parse_location(&url, location).ok_or(Error::InvalidLocation)
}

pub(crate) fn request_url(url: &str) -> Result<String, Error> {
    create(url)
        .and_then(fix_traversal)
        .map(|url| url.render())
        .ok_or(Error::InvalidLocation)
}

pub(crate) fn valid_base(text: &str) -> bool {
    Url::parse(text).is_some()
}

pub(crate) fn relative(current: &str, location: &str) -> Result<Option<String>, Error> {
    let url = Url::parse(current).ok_or(Error::MalformedBase)?;
    let resolved = parse_location(&url, location).ok_or(Error::InvalidLocation)?;
    Ok(create(&resolved).map(|url| url.render()))
}
