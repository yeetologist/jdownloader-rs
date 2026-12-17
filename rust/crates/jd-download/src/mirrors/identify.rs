use super::model::{EquivalenceReason, Error, HashKind, MirrorHash, Relationship, SourceIdentity};
use reqwest::Url;
use std::collections::HashMap;

pub fn canonicalize_url(raw: &str) -> Result<(String, String), Error> {
    let url = Url::parse(raw).map_err(|_| Error::InvalidUrl)?;
    let scheme = url.scheme().to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    let host = url
        .host_str()
        .ok_or(Error::InvalidUrl)?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return Err(Error::InvalidUrl);
    }
    let port = match (scheme.as_str(), url.port()) {
        ("http", Some(80)) | ("https", Some(443)) => None,
        (_, other) => other,
    };
    let path = if url.path().is_empty() {
        "/"
    } else {
        url.path()
    };
    let mut canonical = format!("{scheme}://{host}");
    if let Some(p) = port {
        canonical.push(':');
        canonical.push_str(&p.to_string());
    }
    canonical.push_str(path);
    if let Some(query) = url.query() {
        canonical.push('?');
        canonical.push_str(query);
    }
    Ok((canonical, host))
}

#[must_use]
pub fn hashes_conflict(a: Option<&MirrorHash>, b: Option<&MirrorHash>) -> bool {
    match (a, b) {
        (Some(ha), Some(hb)) if ha.kind == hb.kind => ha.hex != hb.hex,
        _ => false,
    }
}

#[must_use]
pub fn hashes_match_crypto(a: Option<&MirrorHash>, b: Option<&MirrorHash>) -> bool {
    match (a, b) {
        (Some(ha), Some(hb)) if ha.kind == hb.kind && ha.kind.is_cryptographic() => {
            ha.hex == hb.hex
        }
        _ => false,
    }
}

#[must_use]
pub fn sizes_conflict(a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (Some(sa), Some(sb)) => sa != sb,
        _ => false,
    }
}

pub fn classify_relationship(
    left: &SourceIdentity,
    right: &SourceIdentity,
) -> Result<(Relationship, Option<EquivalenceReason>), Error> {
    if left.provider_flagged || right.provider_flagged {
        return Err(Error::ProviderFlagged);
    }
    let (canon_left, _) = canonicalize_url(&left.url)?;
    let (canon_right, _) = canonicalize_url(&right.url)?;
    if canon_left == canon_right {
        return Ok((Relationship::UrlAlias, None));
    }
    if sizes_conflict(left.verified_size, right.verified_size) {
        return Ok((Relationship::Distinct, None));
    }
    if hashes_conflict(left.hash.as_ref(), right.hash.as_ref()) {
        return Ok((Relationship::Distinct, None));
    }
    if let (Some(id_l), Some(id_r)) = (
        left.provider_mirror_id.as_deref(),
        right.provider_mirror_id.as_deref(),
    ) && !id_l.is_empty()
        && id_l == id_r
    {
        return Ok((
            Relationship::Mirror,
            Some(EquivalenceReason::ProviderMirrorId),
        ));
    }
    if hashes_match_crypto(left.hash.as_ref(), right.hash.as_ref()) {
        return Ok((
            Relationship::Mirror,
            Some(EquivalenceReason::VerifiedDigest),
        ));
    }
    Ok((Relationship::Distinct, None))
}

pub fn validate_manual_group(left: &SourceIdentity, right: &SourceIdentity) -> Result<(), Error> {
    if left.provider_flagged || right.provider_flagged {
        return Err(Error::ProviderFlagged);
    }
    let (canon_left, _) = canonicalize_url(&left.url)?;
    let (canon_right, _) = canonicalize_url(&right.url)?;
    if canon_left == canon_right {
        return Err(Error::UrlAliasDuplicate);
    }
    if sizes_conflict(left.verified_size, right.verified_size) {
        return Err(Error::ConflictingSize);
    }
    if hashes_conflict(left.hash.as_ref(), right.hash.as_ref()) {
        return Err(Error::ConflictingHash);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JavaDecision {
    Safe,
    Auto,
    FilenameFilesize,
    Filename,
    Disabled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JavaMirrorSettings {
    pub decision: JavaDecision,
    pub case_insensitive: bool,
    pub file_size_equality: u32,
    pub force_file_size_check: bool,
}

impl Default for JavaMirrorSettings {
    fn default() -> Self {
        Self {
            decision: JavaDecision::Auto,
            case_insensitive: true,
            file_size_equality: 10_000,
            force_file_size_check: false,
        }
    }
}

fn java_has_same_size(
    left: &SourceIdentity,
    right: &SourceIdentity,
    settings: JavaMirrorSettings,
) -> Option<bool> {
    if settings.decision == JavaDecision::Disabled {
        return Some(false);
    }
    if settings.file_size_equality == 10_000 || settings.decision == JavaDecision::Safe {
        if let (Some(a), Some(b)) = (left.verified_size, right.verified_size) {
            return Some(a == b);
        }
    } else {
        let size_a = left.verified_size.or(left.unverified_size);
        let size_b = right.verified_size.or(right.unverified_size);
        if let (Some(a), Some(b)) = (size_a, size_b) {
            let diff = a.abs_diff(b);
            let clamped = settings.file_size_equality.clamp(1, 9_999);
            let max_diff_percent = u64::from(10_000 - clamped);
            let max_diff = a.saturating_mul(max_diff_percent) / 10_000;
            return Some(diff <= max_diff);
        }
    }
    if settings.force_file_size_check || settings.decision == JavaDecision::Safe {
        return Some(false);
    }
    None
}

fn java_has_same_hash(left: &SourceIdentity, right: &SourceIdentity) -> Option<bool> {
    let ha = left.hash.as_ref()?;
    let hb = right.hash.as_ref()?;
    if ha.kind != hb.kind {
        return None;
    }
    Some(ha.hex == hb.hex)
}

#[must_use]
pub fn java_is_mirror_candidate(
    left: &SourceIdentity,
    right: &SourceIdentity,
    settings: JavaMirrorSettings,
) -> bool {
    if settings.decision == JavaDecision::Disabled {
        return false;
    }
    if let (Some(a), Some(b)) = (
        left.provider_mirror_id.as_deref(),
        right.provider_mirror_id.as_deref(),
    ) {
        return a == b;
    }
    let same_name = if settings.case_insensitive {
        left.filename.eq_ignore_ascii_case(&right.filename)
    } else {
        left.filename == right.filename
    };
    match settings.decision {
        JavaDecision::Disabled => false,
        JavaDecision::Safe => {
            if java_has_same_size(left, right, settings) == Some(false) {
                return false;
            }
            if java_has_same_hash(left, right) == Some(false) {
                return false;
            }
            same_name
        }
        JavaDecision::Auto => {
            if java_has_same_size(left, right, settings) == Some(false) {
                return false;
            }
            if let Some(same_hash) = java_has_same_hash(left, right) {
                return same_hash;
            }
            same_name
        }
        JavaDecision::Filename => same_name,
        JavaDecision::FilenameFilesize => {
            same_name && java_has_same_size(left, right, settings) == Some(true)
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct JavaMirrorBucket {
    pub id: String,
    pub bytes_total: Option<u64>,
    pub known_hashes: HashMap<HashKind, String>,
    pub member_count: usize,
}

impl JavaMirrorBucket {
    #[must_use]
    pub fn new(id: String) -> Self {
        Self {
            id,
            bytes_total: None,
            known_hashes: HashMap::new(),
            member_count: 0,
        }
    }

    pub fn try_add(&mut self, size: Option<u64>, hash: Option<&MirrorHash>) -> Option<String> {
        if let (Some(existing), Some(incoming)) = (self.bytes_total, size)
            && existing > 0
            && incoming > 0
            && incoming != existing
        {
            return Some(format!("{}/{incoming}", self.id));
        }
        if let Some(h) = hash {
            match self.known_hashes.get(&h.kind) {
                None => {
                    self.known_hashes.insert(h.kind, h.hex.clone());
                }
                Some(existing) if existing != &h.hex => {
                    return Some(format!("{}/{}", self.id, h.hex));
                }
                Some(_) => (),
            }
        }
        if let Some(incoming) = size {
            self.bytes_total = Some(self.bytes_total.map_or(incoming, |cur| cur.max(incoming)));
        }
        self.member_count += 1;
        None
    }
}
