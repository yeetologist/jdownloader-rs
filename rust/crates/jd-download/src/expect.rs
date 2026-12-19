use base64::{
    Engine as _,
    alphabet::STANDARD,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use http::{HeaderMap, StatusCode, header};
use md5::Digest as _;
use std::{fmt, io, io::Write};

const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Crc32c,
    Md5,
    Sha1,
}

impl Kind {
    const fn width(self) -> usize {
        match self {
            Self::Crc32c => 8,
            Self::Md5 => 32,
            Self::Sha1 => 40,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Crc32c => "crc32c",
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Provider,
    Header,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected {
    kind: Kind,
    hex: String,
    trusted: bool,
    source: Source,
}

impl Expected {
    #[must_use]
    pub fn parse(raw: &str, kind: Kind, source: Source) -> Option<Self> {
        let raw = raw.trim();
        let hex = if raw.len() >= 2
            && raw
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'f').contains(&b))
        {
            raw.to_owned()
        } else if !raw.is_empty()
            && raw.trim_end_matches('=').len() + 2 >= raw.len()
            && raw
                .trim_end_matches('=')
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
        {
            let bytes = LENIENT.decode(raw).ok()?;
            let hex = to_hex(&bytes);
            if hex.len() != kind.width() {
                return None;
            }
            hex
        } else {
            return None;
        };
        if hex.len() > kind.width() {
            return None;
        }
        let hex = format!("{}{}", "0".repeat(kind.width() - hex.len()), hex).to_ascii_lowercase();
        let trusted = !(source == Source::Header && hex.bytes().all(|b| b == b'0'));
        Some(Self {
            kind,
            hex,
            trusted,
            source,
        })
    }

    #[must_use]
    pub fn provider_md5(hex: &str) -> Option<Self> {
        Self::parse(hex, Kind::Md5, Source::Provider)
    }

    #[must_use]
    pub const fn kind(&self) -> Kind {
        self.kind
    }

    #[must_use]
    pub const fn is_trusted(&self) -> bool {
        self.trusted
    }
}

fn to_hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn values<'a>(headers: &'a HeaderMap, name: &str) -> impl Iterator<Item = &'a str> {
    headers.get_all(name).iter().filter_map(|v| v.to_str().ok())
}

fn field<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    let lower = value.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let start = from + found + name.len();
        let rest = value[start..].trim_start();
        if let Some(rest) = rest.strip_prefix('=') {
            let rest = rest.trim_start();
            let end = rest.find(',').unwrap_or(rest.len());
            return (end > 0).then(|| &rest[..end]);
        }
        from = start;
    }
    None
}

fn google(headers: &HeaderMap) -> Option<Expected> {
    let mut best: Option<Expected> = None;
    for value in values(headers, "x-goog-hash") {
        let parsed = match (field(value, "md5"), field(value, "crc32c")) {
            (Some(md5), _) => Expected::parse(md5, Kind::Md5, Source::Header),
            (None, Some(crc)) => Expected::parse(crc, Kind::Crc32c, Source::Header),
            (None, None) => continue,
        };
        if let Some(found) = parsed
            && best.as_ref().is_none_or(|b| found.kind > b.kind)
        {
            best = Some(found);
        }
    }
    best
}

#[must_use]
pub fn from_headers(status: StatusCode, headers: &HeaderMap) -> Option<Expected> {
    if let Some(found) = google(headers) {
        return Some(found);
    }
    if let Some(found) = values(headers, "x-amz-meta-md5-hash")
        .find_map(|v| Expected::parse(v, Kind::Md5, Source::Header))
    {
        return Some(found);
    }
    let plain = |name| headers.get(name).is_none();
    let encoded = values(headers, header::CONTENT_ENCODING.as_str())
        .next()
        .is_some_and(|v| !v.eq_ignore_ascii_case("none"));
    let sized = headers.contains_key(header::CONTENT_LENGTH)
        || values(headers, header::TRANSFER_ENCODING.as_str()).next() == Some("chunked");
    if status == StatusCode::PARTIAL_CONTENT || !plain("x-mod-h264-streaming") || encoded || !sized
    {
        return None;
    }
    if let Some(found) = values(headers, "content-sha1")
        .next()
        .and_then(|v| Expected::parse(v, Kind::Sha1, Source::Header))
    {
        return Some(found);
    }
    values(headers, "content-md5")
        .next()
        .and_then(|v| Expected::parse(v, Kind::Md5, Source::Header))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    pub kind: Kind,
    pub source: Source,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let origin = match self.source {
            Source::Provider => "provider",
            Source::Header => "server header",
        };
        write!(f, "{origin} {} checksum mismatch", self.kind.label())
    }
}

impl std::error::Error for Mismatch {}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checks(Vec<Expected>);

impl Checks {
    pub fn add(&mut self, expected: Option<Expected>) {
        if let Some(expected) = expected.filter(|e| e.trusted)
            && !self.0.contains(&expected)
        {
            self.0.push(expected);
        }
    }

    #[must_use]
    pub fn without(&self, source: Source) -> Self {
        Self(
            self.0
                .iter()
                .filter(|e| e.source != source)
                .cloned()
                .collect(),
        )
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn tee<W>(&self, inner: W) -> Tee<W> {
        let need = |kind| self.0.iter().any(|e| e.kind == kind);
        Tee {
            inner,
            checks: self.0.clone(),
            md5: need(Kind::Md5).then(md5::Md5::new),
            sha1: need(Kind::Sha1).then(sha1_smol::Sha1::new),
            crc: need(Kind::Crc32c).then_some(0),
        }
    }
}

pub struct Tee<W> {
    inner: W,
    checks: Vec<Expected>,
    md5: Option<md5::Md5>,
    sha1: Option<sha1_smol::Sha1>,
    crc: Option<u32>,
}

impl<W> Tee<W> {
    pub fn finish(self) -> Result<W, Mismatch> {
        let md5 = self.md5.map(|h| to_hex(&h.finalize()));
        let sha1 = self.sha1.map(|h| h.digest().to_string());
        let crc = self.crc.map(|c| format!("{c:08x}"));
        for expected in &self.checks {
            let actual = match expected.kind {
                Kind::Md5 => md5.as_deref(),
                Kind::Sha1 => sha1.as_deref(),
                Kind::Crc32c => crc.as_deref(),
            };
            if actual != Some(expected.hex.as_str()) {
                return Err(Mismatch {
                    kind: expected.kind,
                    source: expected.source,
                });
            }
        }
        Ok(self.inner)
    }
}

impl<W: Write> Write for Tee<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        let accepted = buf.get(..n).ok_or(io::ErrorKind::InvalidData)?;
        if let Some(h) = &mut self.md5 {
            h.update(accepted);
        }
        if let Some(h) = &mut self.sha1 {
            h.update(accepted);
        }
        if let Some(c) = &mut self.crc {
            *c = crc32c::crc32c_append(*c, accepted);
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[must_use]
pub fn looks_like_page(headers: &HeaderMap) -> bool {
    !headers.contains_key(header::CONTENT_DISPOSITION)
        && headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/html") || v.starts_with("application/json"))
}

pub(crate) fn error_document(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|mime| {
            let mime = mime
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            mime.contains("html")
                || mime.contains("json")
                || mime.contains("javascript")
                || mime == "application/xml"
        })
}
