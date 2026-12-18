use crate::{cyberfile, filester, pixeldrain};
use serde::Serialize;
use std::collections::HashMap;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Checksum,
    Provider,
    Url,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct Identity {
    pub tier: Tier,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Inbox,
    Filtered,
    Queue,
    History,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Evidence {
    pub url: Option<Url>,
    pub sha256: Option<String>,
    pub filename: Option<String>,
    pub size: Option<u64>,
}

#[derive(Serialize)]
struct EvidenceView<'a> {
    url: Option<&'a str>,
    sha256: Option<&'a str>,
    filename: Option<&'a str>,
    size: Option<u64>,
}

impl Serialize for Evidence {
    fn serialize<S: serde::Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        EvidenceView {
            url: self.url.as_ref().map(Url::as_str),
            sha256: self.sha256.as_deref(),
            filename: self.filename.as_deref(),
            size: self.size,
        }
        .serialize(out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Record {
    pub place: Place,
    pub reference: u64,
    pub state: Option<String>,
    pub evidence: Evidence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Hint {
    NameAndSize,
    Name,
    ChecksumConflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Match {
    pub place: Place,
    pub reference: u64,
    pub state: Option<String>,
    pub tier: Option<Tier>,
    pub hint: Option<Hint>,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Lookup {
    pub strong: Vec<Match>,
    pub hints: Vec<Match>,
}

#[derive(Debug, Default)]
pub struct Index {
    records: Vec<Record>,
    keys: HashMap<Identity, Vec<usize>>,
    names: HashMap<String, Vec<usize>>,
}

#[must_use]
pub fn normalized_url(url: &Url) -> String {
    let mut clean = url.clone();
    if !pixeldrain::has_selected_item(url) {
        clean.set_fragment(None);
    }
    clean.to_string()
}

#[must_use]
pub fn provider_id(url: &Url) -> Option<String> {
    if pixeldrain::is_file(url) || pixeldrain::is_filesystem_file(url) {
        return pixeldrain::link_id(url);
    }
    if filester::is_file(url) {
        return filester::link_id(url);
    }
    if cyberfile::is_file(url) {
        return cyberfile::link_id(url);
    }
    None
}

#[must_use]
pub fn trusted_sha256(raw: &str) -> Option<String> {
    let hex = raw.trim().to_ascii_lowercase();
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hex)
}

#[must_use]
pub fn identities(evidence: &Evidence) -> Vec<Identity> {
    let mut out = Vec::with_capacity(3);
    if let Some(sha) = evidence.sha256.as_deref().and_then(trusted_sha256) {
        out.push(Identity {
            tier: Tier::Checksum,
            key: format!("sha256:{sha}"),
        });
    }
    if let Some(url) = &evidence.url {
        if let Some(id) = provider_id(url) {
            out.push(Identity {
                tier: Tier::Provider,
                key: id,
            });
        }
        out.push(Identity {
            tier: Tier::Url,
            key: normalized_url(url),
        });
    }
    out
}

fn name_key(name: &str) -> Option<String> {
    let trimmed = name.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

fn conflicting_checksums(a: &Evidence, b: &Evidence) -> bool {
    match (
        a.sha256.as_deref().and_then(trusted_sha256),
        b.sha256.as_deref().and_then(trusted_sha256),
    ) {
        (Some(x), Some(y)) => x != y,
        _ => false,
    }
}

fn describe(record: &Record) -> String {
    let place = match record.place {
        Place::Inbox => "inbox link",
        Place::Filtered => "filtered link",
        Place::Queue => "queued job",
        Place::History => "history job",
    };
    match &record.state {
        Some(state) => format!("{place} {} ({state})", record.reference),
        None => format!("{place} {}", record.reference),
    }
}

impl Index {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    #[must_use]
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn insert(&mut self, record: Record) {
        let slot = self.records.len();
        for identity in identities(&record.evidence) {
            let entries = self.keys.entry(identity).or_default();
            if !entries.contains(&slot) {
                entries.push(slot);
            }
        }
        if let Some(key) = record.evidence.filename.as_deref().and_then(name_key) {
            self.names.entry(key).or_default().push(slot);
        }
        self.records.push(record);
    }

    #[must_use]
    pub fn lookup(&self, evidence: &Evidence) -> Lookup {
        let mut lookup = Lookup::default();
        let mut seen = Vec::new();
        for identity in identities(evidence) {
            for &slot in self.keys.get(&identity).into_iter().flatten() {
                if seen.contains(&slot) {
                    continue;
                }
                seen.push(slot);
                let record = &self.records[slot];
                let mut found = Match {
                    place: record.place,
                    reference: record.reference,
                    state: record.state.clone(),
                    tier: Some(identity.tier),
                    hint: None,
                    reason: format!("same {:?} identity as {}", identity.tier, describe(record))
                        .to_lowercase(),
                };
                if conflicting_checksums(evidence, &record.evidence) {
                    found.tier = None;
                    found.hint = Some(Hint::ChecksumConflict);
                    found.reason = format!(
                        "same {:?} as {} but trusted checksums differ",
                        identity.tier,
                        describe(record)
                    )
                    .to_lowercase();
                    lookup.hints.push(found);
                } else {
                    lookup.strong.push(found);
                }
            }
        }
        self.name_hints(evidence, &seen, &mut lookup);
        lookup
    }

    fn name_hints(&self, evidence: &Evidence, seen: &[usize], lookup: &mut Lookup) {
        let Some(key) = evidence.filename.as_deref().and_then(name_key) else {
            return;
        };
        for &slot in self.names.get(&key).into_iter().flatten() {
            if seen.contains(&slot) {
                continue;
            }
            let record = &self.records[slot];
            let hint = match (evidence.size, record.evidence.size) {
                (Some(a), Some(b)) if a == b => Hint::NameAndSize,
                (Some(_), Some(_)) => continue,
                _ => Hint::Name,
            };
            lookup.hints.push(Match {
                place: record.place,
                reference: record.reference,
                state: record.state.clone(),
                tier: None,
                hint: Some(hint),
                reason: format!(
                    "possible duplicate of {} by {}; not treated as identity",
                    describe(record),
                    match hint {
                        Hint::NameAndSize => "file name and size",
                        _ => "file name",
                    }
                ),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(url: &str) -> Evidence {
        Evidence {
            url: Url::parse(url).ok(),
            ..Evidence::default()
        }
    }

    fn rec(place: Place, reference: u64, evidence: Evidence) -> Record {
        Record {
            place,
            reference,
            state: None,
            evidence,
        }
    }

    #[test]
    fn url_identity_ignores_fragment_but_keeps_query_and_scheme() {
        let mut index = Index::new();
        index.insert(rec(Place::Inbox, 1, ev("https://example.test/get?id=1#x")));
        assert_eq!(
            index.lookup(&ev("https://example.test/get?id=1")).strong[0].tier,
            Some(Tier::Url)
        );
        assert_eq!(
            index
                .lookup(&ev("https://example.test/get?id=2"))
                .strong
                .len(),
            0
        );
        assert_eq!(
            index
                .lookup(&ev("http://example.test/get?id=1"))
                .strong
                .len(),
            0
        );
    }

    #[test]
    fn provider_ids_link_mirrored_hosts_but_not_list_items() {
        let mut index = Index::new();
        index.insert(rec(Place::Queue, 7, ev("https://pixeldrain.com/u/abc123")));
        let found = index.lookup(&ev("https://pixeldrain.com/api/file/abc123"));
        assert!(found.strong.iter().all(|m| m.tier == Some(Tier::Provider)));
        let mut lists = Index::new();
        lists.insert(rec(
            Place::Inbox,
            1,
            ev("https://pixeldrain.com/l/list01#item=0"),
        ));
        assert_eq!(
            lists
                .lookup(&ev("https://pixeldrain.com/l/list01#item=1"))
                .strong
                .len(),
            0
        );
    }

    #[test]
    fn checksum_is_strongest_and_conflict_downgrades() {
        let sha = "a".repeat(64);
        let mut index = Index::new();
        let mut stored = ev("https://one.test/a.bin");
        stored.sha256 = Some(sha.to_uppercase());
        index.insert(rec(Place::History, 3, stored));
        let mut other_url = ev("https://two.test/b.bin");
        other_url.sha256 = Some(sha);
        assert_eq!(
            index.lookup(&other_url).strong[0].tier,
            Some(Tier::Checksum)
        );
        let mut same_url = ev("https://one.test/a.bin");
        same_url.sha256 = Some("b".repeat(64));
        let found = index.lookup(&same_url);
        assert_eq!(found.strong.len(), 0);
        assert_eq!(found.hints[0].hint, Some(Hint::ChecksumConflict));
    }

    #[test]
    fn filename_and_size_are_hints_only() {
        let mut index = Index::new();
        let mut stored = ev("https://one.test/x");
        stored.filename = Some("Movie.MKV".into());
        stored.size = Some(10);
        index.insert(rec(Place::Inbox, 1, stored));
        let mut probe = ev("https://two.test/y");
        probe.filename = Some("movie.mkv".into());
        probe.size = Some(10);
        let found = index.lookup(&probe);
        assert_eq!(found.strong.len(), 0);
        assert_eq!(found.hints[0].hint, Some(Hint::NameAndSize));
        probe.size = Some(11);
        assert_eq!(index.lookup(&probe).hints.len(), 0);
        probe.size = None;
        assert_eq!(index.lookup(&probe).hints[0].hint, Some(Hint::Name));
    }
}
