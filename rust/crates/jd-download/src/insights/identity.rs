use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IdentityTier {
    TrustedSha256,
    ProviderId,
    NormalizedUrl,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct StrongIdentity {
    pub tier: IdentityTier,
    pub key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub reference: String,
    pub url: String,
    pub sha256: Option<String>,
    pub provider_id: Option<String>,
    pub filename: Option<String>,
    pub size_bytes: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DuplicateMatch {
    pub reference: String,
    pub tier: IdentityTier,
    pub key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WeakHint {
    pub reference: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DuplicateReport {
    pub duplicates: Vec<DuplicateMatch>,
    pub hints: Vec<WeakHint>,
}

#[must_use]
pub fn extract_provider_id(raw_url: &str) -> Option<String> {
    let url = Url::parse(raw_url).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    if host == "pixeldrain.com"
        || host.ends_with(".pixeldrain.com")
        || host == "pixeldrain.eu.cc"
        || host.ends_with(".pixeldrain.eu.cc")
    {
        match segments.as_slice() {
            ["u", id, ..] | ["api", "file", id, ..] if valid_id(id) => {
                return Some(format!("pixeldrain:{id}"));
            }
            _ => {}
        }
    }
    if (host == "filester.me" || host.ends_with(".filester.me"))
        && let ["d", id, ..] = segments.as_slice()
        && valid_id(id)
    {
        return Some(format!("filester:{id}"));
    }
    None
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[must_use]
pub fn normalize_url(raw_url: &str) -> Option<String> {
    let mut url = Url::parse(raw_url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    let keep_fragment = url
        .host_str()
        .map(str::to_ascii_lowercase)
        .is_some_and(|h| h == "pixeldrain.com" || h.ends_with(".pixeldrain.com"))
        && url.fragment().is_some_and(|f| f.starts_with("item="));
    if !keep_fragment {
        url.set_fragment(None);
    }
    Some(url.into())
}

#[must_use]
pub fn normalize_sha256(digest: &str) -> Option<String> {
    let trimmed = digest.trim().to_ascii_lowercase();
    if trimmed.len() == 64 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(trimmed)
    } else {
        None
    }
}

#[must_use]
pub fn identities(evidence: &Evidence) -> Vec<StrongIdentity> {
    let mut out = Vec::new();
    if let Some(sha) = evidence.sha256.as_deref().and_then(normalize_sha256) {
        out.push(StrongIdentity {
            tier: IdentityTier::TrustedSha256,
            key: format!("sha256:{sha}"),
        });
    }
    if let Some(pid) = evidence
        .provider_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| extract_provider_id(&evidence.url))
    {
        out.push(StrongIdentity {
            tier: IdentityTier::ProviderId,
            key: pid,
        });
    }
    if let Some(norm) = normalize_url(&evidence.url) {
        out.push(StrongIdentity {
            tier: IdentityTier::NormalizedUrl,
            key: norm,
        });
    }
    out
}

#[derive(Default)]
pub struct IdentityIndex {
    records: Vec<Evidence>,
    by_strong: HashMap<StrongIdentity, Vec<usize>>,
    by_hint: HashMap<(String, Option<u64>), Vec<usize>>,
}

impl IdentityIndex {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, evidence: Evidence) {
        let idx = self.records.len();
        for id in identities(&evidence) {
            self.by_strong.entry(id).or_default().push(idx);
        }
        if let Some(name) = evidence.filename.as_deref().filter(|s| !s.is_empty()) {
            let key = (name.to_ascii_lowercase(), evidence.size_bytes);
            self.by_hint.entry(key).or_default().push(idx);
        }
        self.records.push(evidence);
    }

    #[must_use]
    pub fn lookup(&self, query: &Evidence) -> DuplicateReport {
        let mut duplicates = Vec::new();
        let mut hints = Vec::new();
        let mut seen_refs: HashSet<&str> = HashSet::new();
        let query_sha = query.sha256.as_deref().and_then(normalize_sha256);

        for id in identities(query) {
            let Some(indices) = self.by_strong.get(&id) else {
                continue;
            };
            for &idx in indices {
                let rec = &self.records[idx];
                if rec.reference == query.reference || !seen_refs.insert(&rec.reference) {
                    continue;
                }
                let rec_sha = rec.sha256.as_deref().and_then(normalize_sha256);
                if let (Some(a), Some(b)) = (query_sha.as_deref(), rec_sha.as_deref())
                    && a != b
                {
                    hints.push(WeakHint {
                        reference: rec.reference.clone(),
                        reason: String::from("conflicting trusted SHA-256"),
                    });
                    continue;
                }
                duplicates.push(DuplicateMatch {
                    reference: rec.reference.clone(),
                    tier: id.tier,
                    key: id.key.clone(),
                });
            }
        }

        if let Some(name) = query.filename.as_deref().filter(|s| !s.is_empty()) {
            let key = (name.to_ascii_lowercase(), query.size_bytes);
            if let Some(indices) = self.by_hint.get(&key) {
                for &idx in indices {
                    let rec = &self.records[idx];
                    if rec.reference == query.reference || !seen_refs.insert(&rec.reference) {
                        continue;
                    }
                    hints.push(WeakHint {
                        reference: rec.reference.clone(),
                        reason: String::from("matching filename and size (weak hint only)"),
                    });
                }
            }
        }

        DuplicateReport { duplicates, hints }
    }
}
