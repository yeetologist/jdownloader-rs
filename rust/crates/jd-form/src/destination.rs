use std::fmt;

use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Character,
    Scheme,
    Authority,
    Credentials,
    Host,
    Port,
    Syntax(url::ParseError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Character => f.write_str("control, whitespace or backslash character"),
            Self::Scheme => f.write_str("scheme is not http or https"),
            Self::Authority => f.write_str("missing or invalid authority"),
            Self::Credentials => f.write_str("userinfo is not allowed"),
            Self::Host => f.write_str("empty or invalid host"),
            Self::Port => f.write_str("invalid port"),
            Self::Syntax(error) => write!(f, "invalid URL: {error}"),
        }
    }
}

impl std::error::Error for Error {}

pub fn validate(input: &str) -> Result<Url, Error> {
    if input
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(Error::Character);
    }
    let (scheme, rest) = input.split_once(':').ok_or(Error::Scheme)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(Error::Scheme);
    }
    let rest = rest.strip_prefix("//").ok_or(Error::Authority)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    check_authority(&rest[..end])?;
    let mut url = Url::parse(input).map_err(Error::Syntax)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::Credentials);
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(Error::Host);
    }
    url.set_fragment(None);
    Ok(url)
}

fn check_authority(authority: &str) -> Result<(), Error> {
    if authority.contains('@') {
        return Err(Error::Credentials);
    }
    let port = if let Some(literal) = authority.strip_prefix('[') {
        let (host, after) = literal.split_once(']').ok_or(Error::Host)?;
        if host.is_empty() {
            return Err(Error::Host);
        }
        match after {
            "" => None,
            _ => Some(after.strip_prefix(':').ok_or(Error::Host)?),
        }
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if host.is_empty() {
            return Err(Error::Host);
        }
        port
    };
    match port {
        None => Ok(()),
        Some(port) => check_port(port),
    }
}

fn check_port(port: &str) -> Result<(), Error> {
    if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Port);
    }
    match port.parse::<u16>() {
        Ok(value) if value > 0 => Ok(()),
        _ => Err(Error::Port),
    }
}
