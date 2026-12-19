use crate::{
    contentrange::{self, Decision, Request},
    direct::Direct,
    plugin::Plugin,
    publish::validate_name,
    session::Session,
};
use http::{
    HeaderMap, HeaderName, HeaderValue, StatusCode,
    header::{CONTENT_DISPOSITION, CONTENT_TYPE, RANGE},
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub status: StatusCode,
    pub available: bool,
    pub length: Option<u64>,
    content_type: Option<String>,
    filename: Option<String>,
}

impl Metadata {
    #[must_use]
    pub fn listed(meta: &crate::linkmeta::Meta) -> Self {
        let available = meta.availability == crate::linkmeta::Availability::Online;
        Self {
            available,
            status: if available {
                StatusCode::OK
            } else {
                StatusCode::NOT_FOUND
            },
            content_type: meta.mime.clone(),
            filename: meta.name.clone(),
            length: meta.size,
        }
    }
    #[must_use]
    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    #[must_use]
    pub fn filename(&self) -> Option<&str> {
        self.filename.as_deref()
    }
}

impl fmt::Display for Metadata {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "status={} available={} type={} length=",
            self.status.as_u16(),
            self.available,
            self.content_type().unwrap_or("unknown")
        )?;
        match self.length {
            Some(length) => write!(f, "{length}")?,
            None => f.write_str("unknown")?,
        }
        write!(f, " filename={}", self.filename().unwrap_or("unknown"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    InvalidUrl,
    Fetch,
    Range(contentrange::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => f.write_str("invalid direct download URL"),
            Self::Fetch => f.write_str("metadata request failed"),
            Self::Range(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

pub fn check(url: &Url) -> Result<Metadata, Error> {
    if crate::pixeldrain::is_entry(url) {
        let file = crate::pixeldrain::File::resolve(url).map_err(|_| Error::Fetch)?;
        if !file.is_filesystem() {
            return Ok(Metadata {
                status: StatusCode::OK,
                available: true,
                length: file.size(),
                content_type: None,
                filename: file.name().filter(|n| safe_name(n)).map(str::to_owned),
            });
        }
    }
    if crate::filester::is_file(url) {
        let file = crate::filester::File::resolve(url).map_err(|_| Error::Fetch)?;
        return Ok(Metadata {
            status: StatusCode::OK,
            available: true,
            length: file.size(),
            content_type: None,
            filename: file.name().filter(|n| safe_name(n)).map(str::to_owned),
        });
    }
    if crate::xfs::is_file(url) {
        return check_xfs(url).map_err(|_| Error::Fetch);
    }
    if crate::cyberfile::is_file(url) {
        return match crate::cyberfile::check(url, &CancelToken::default()) {
            Ok(info) => Ok(Metadata {
                status: if info.available {
                    StatusCode::OK
                } else {
                    StatusCode::NOT_FOUND
                },
                available: info.available,
                length: info.size,
                content_type: None,
                filename: info.name.filter(|n| safe_name(n)),
            }),
            Err(crate::cyberfile::Error::Missing) => Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            }),
            Err(_) => Err(Error::Fetch),
        };
    }
    check_host(url)
}
fn check_host(url: &Url) -> Result<Metadata, Error> {
    if crate::providers::unsupported_page(url) {
        return Err(Error::InvalidUrl);
    }
    if crate::googledrive::is_file(url) {
        return match crate::googledrive::check(url, &CancelToken::default()) {
            Ok(info) => Ok(Metadata {
                status: StatusCode::OK,
                available: info.status == crate::googledrive::FileStatus::Online,
                length: info.size,
                content_type: info.mime,
                filename: info.name.filter(|n| safe_name(n)),
            }),
            Err(crate::googledrive::Error::Missing) => Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            }),
            Err(_) => Err(Error::Fetch),
        };
    }
    if crate::mediafire::is_file(url) {
        return match crate::mediafire::check(url, &CancelToken::default()) {
            Ok(info) => Ok(Metadata {
                status: StatusCode::OK,
                available: !info.deleted && !info.private && !info.password_protected,
                length: info.size,
                content_type: None,
                filename: info.name.filter(|n| safe_name(n)),
            }),
            Err(crate::mediafire::Error::Missing) => Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            }),
            Err(_) => Err(Error::Fetch),
        };
    }
    if crate::k2s::is_file(url) {
        return match crate::k2s::check(url, &CancelToken::default()) {
            Ok(info) => Ok(Metadata {
                status: if info.available {
                    StatusCode::OK
                } else {
                    StatusCode::NOT_FOUND
                },
                available: info.available,
                length: info.size,
                content_type: info.mime,
                filename: safe_name(&info.name).then_some(info.name),
            }),
            Err(crate::k2s::Error::Missing) => Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            }),
            Err(_) => Err(Error::Fetch),
        };
    }
    if crate::turbobit::is_file(url) {
        return match crate::turbobit::check(url, &CancelToken::default()) {
            Ok(info) => Ok(Metadata {
                status: if info.available {
                    StatusCode::OK
                } else {
                    StatusCode::NOT_FOUND
                },
                available: info.available,
                length: info.size,
                content_type: None,
                filename: safe_name(&info.name).then_some(info.name),
            }),
            Err(crate::turbobit::Error::Missing) => Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            }),
            Err(_) => Err(Error::Fetch),
        };
    }
    check_other(url)
}
fn check_other(url: &Url) -> Result<Metadata, Error> {
    if crate::rapidgator::is_file(url) {
        return match crate::rapidgator::check(url, &CancelToken::default()) {
            Ok(info) => Ok(Metadata {
                status: if info.available {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                available: info.available,
                length: info.size,
                content_type: None,
                filename: info.name.filter(|n| safe_name(n)),
            }),
            Err(crate::rapidgator::Error::Missing) => Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            }),
            Err(_) => Err(Error::Fetch),
        };
    }
    let plan = Direct
        .resolve(url, &CancelToken::default())
        .map_err(|_| Error::InvalidUrl)?;
    inspect(&plan.url, plan.filename)
}

pub fn check_xfs(url: &Url) -> Result<Metadata, crate::xfs::Error> {
    let info = match crate::xfs::check(url, &CancelToken::default()) {
        Err(crate::xfs::Error::Missing) => {
            return Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            });
        }
        found => found?,
    };
    if let Some(restriction) = info.restriction {
        return Err(restriction);
    }
    Ok(Metadata {
        status: StatusCode::OK,
        available: info.available,
        length: info.size,
        content_type: None,
        filename: info.name.filter(|n| safe_name(n)),
    })
}

pub fn check_kvs(url: &Url) -> Result<Metadata, crate::kvs::Error> {
    let info = match crate::kvs::check(url, &CancelToken::default()) {
        Err(crate::kvs::Error::Missing) => {
            return Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            });
        }
        found => found?,
    };
    if let Some(restriction) = info.restriction {
        return Err(restriction);
    }
    Ok(Metadata {
        status: StatusCode::OK,
        available: info.available,
        length: info.size,
        content_type: None,
        filename: info.name.filter(|n| safe_name(n)),
    })
}

pub fn check_streamcash(url: &Url) -> Result<Metadata, crate::streamcash::Error> {
    let info = match crate::streamcash::check(url, &CancelToken::default()) {
        Err(crate::streamcash::Error::Missing) => {
            return Ok(Metadata {
                status: StatusCode::NOT_FOUND,
                available: false,
                length: None,
                content_type: None,
                filename: None,
            });
        }
        found => found?,
    };
    if let Some(restriction) = info.restriction {
        return Err(restriction);
    }
    Ok(Metadata {
        status: StatusCode::OK,
        available: info.available,
        length: info.size,
        content_type: None,
        filename: safe_name(&info.name).then_some(info.name),
    })
}

pub fn check_bunkr(file: &crate::bunkr::File) -> Result<Metadata, Error> {
    inspect(
        &file.sign().map_err(|_| Error::Fetch)?,
        Some(file.name().to_owned()),
    )
}

fn inspect(url: &Url, filename: Option<String>) -> Result<Metadata, Error> {
    let mut headers = HeaderMap::new();
    headers.insert(RANGE, HeaderValue::from_static("bytes=0-0"));
    let response = if crate::gofile::is_entry(url).map_err(|_| Error::InvalidUrl)? {
        let file = crate::gofile::File::resolve(url).map_err(|_| Error::Fetch)?;
        Session::new().and_then(|session| session.get_gofile(&file, &headers))
    } else if crate::pixeldrain::is_entry(url) {
        let file = crate::pixeldrain::File::resolve(url).map_err(|_| Error::Fetch)?;
        Session::new().and_then(|session| session.get_pixeldrain(&file, &headers))
    } else if crate::filester::is_file(url) {
        let file = crate::filester::File::resolve(url).map_err(|_| Error::Fetch)?;
        Session::new().and_then(|session| session.get_filester(&file, &headers))
    } else {
        Session::new().and_then(|mut session| session.get(url.as_str(), &headers))
    };
    let (head, _) = response.map_err(|_| Error::Fetch)?.into_parts();
    let request = Request {
        start: 0,
        end_inclusive: Some(0),
        expected_total: None,
    };
    let (available, length) = match request.decide(head.status, &head.headers) {
        Ok(Decision::Append(segment)) => (true, segment.total()),
        Ok(Decision::Restart { length }) => (true, length),
        Ok(Decision::VerifyExisting { total }) => (true, Some(total)),
        Ok(Decision::PastEnd { .. }) | Err(contentrange::Error::Status(_)) => (false, None),
        Err(error) => return Err(Error::Range(error)),
    };
    let mut metadata = Metadata {
        status: head.status,
        available,
        length,
        content_type: None,
        filename: filename.filter(|name| safe_name(name)),
    };
    if available && head.status.is_success() {
        metadata.content_type = head
            .headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            .filter(|media| media.len() <= 255)
            .map(str::to_ascii_lowercase);
        metadata.filename = disposition(&head.headers).or(metadata.filename);
    }
    Ok(metadata)
}

fn safe_name(name: &str) -> bool {
    !name.starts_with(['.', '-'])
        && !name.contains(['%', '\u{2028}', '\u{2029}'])
        && validate_name(name).is_ok()
}

fn disposition(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(CONTENT_DISPOSITION).iter();
    let header = std::str::from_utf8(values.next()?.as_bytes()).ok()?;
    if values.next().is_some() || header.contains('\\') {
        return None;
    }
    let (kind, mut params) = header.split_once(';')?;
    HeaderName::from_bytes(kind.trim().as_bytes()).ok()?;
    let mut plain = None;
    let mut extended = None;
    loop {
        let (key, rest) = params.split_once('=')?;
        let key = key.trim();
        HeaderName::from_bytes(key.as_bytes()).ok()?;
        let rest = rest.trim_start_matches([' ', '\t']);
        let (value, tail) = if let Some(quoted) = rest.strip_prefix('"') {
            let (value, tail) = quoted.split_once('"')?;
            (value, tail.trim_start_matches([' ', '\t']))
        } else {
            let (value, tail) = rest.split_at(rest.find(';').unwrap_or(rest.len()));
            let value = value.trim_end_matches([' ', '\t']);
            HeaderName::from_bytes(value.as_bytes()).ok()?;
            (value, tail)
        };
        match key.to_ascii_lowercase().as_str() {
            "filename" if plain.is_none() => plain = Some(value),
            "filename*" if extended.is_none() => extended = Some(value),
            "filename" | "filename*" => return None,
            _ => (),
        }
        if tail.is_empty() {
            break;
        }
        params = tail.strip_prefix(';')?;
    }
    extended
        .and_then(decode_extended)
        .filter(|name| safe_name(name))
        .or_else(|| plain.filter(|name| safe_name(name)).map(str::to_owned))
}

fn decode_extended(value: &str) -> Option<String> {
    let (charset, rest) = value.split_once('\'')?;
    let (language, encoded) = rest.split_once('\'')?;
    if !charset.eq_ignore_ascii_case("utf-8")
        || !language
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return None;
    }
    let mut bytes = encoded.bytes();
    let mut decoded = Vec::with_capacity(encoded.len());
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            decoded.push(u8::try_from(digit()? * 16 + digit()?).ok()?);
        } else if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            decoded.push(byte);
        } else {
            return None;
        }
    }
    String::from_utf8(decoded).ok()
}
