use crate::providers::{Detection, DetectionKind, Restriction, detection::sanitize_reason};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use url::Url;

pub const FILE: &str = "attention.json";
pub const VERSION: u8 = 1;
pub const DEFAULT_TTL_MS: u64 = 24 * 60 * 60 * 1000;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 65_536;
const MAX_URL_LEN: usize = 4096;
const MAX_HOST_LEN: usize = 253;
const MAX_NAME_LEN: usize = 255;
const MAX_PROVIDER_LEN: usize = 64;
const MAX_LIMITATION_LEN: usize = 256;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("attention.json: {0}")]
    Io(#[from] io::Error),
    #[error("attention.json is corrupt; remove it to reset pending attention items")]
    Corrupt,
    #[error("attention.json has unsupported version {0}")]
    Version(u8),
    #[error("attention item {0} not found")]
    NotFound(String),
    #[error("invalid source URL for attention item")]
    InvalidUrl,
    #[error(
        "attention item {id} is blocked by a binding server deadline ({remaining_secs}s remaining)"
    )]
    ServerDeadlineActive { id: String, remaining_secs: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "scope", content = "id", rename_all = "snake_case")]
pub enum Subject {
    Job(u64),
    Link(u64),
}

impl Subject {
    #[must_use]
    pub fn attention_id(self) -> String {
        match self {
            Self::Job(id) => format!("job:{id}"),
            Self::Link(id) => format!("link:{id}"),
        }
    }

    #[must_use]
    pub fn parse_id(raw: &str) -> Option<Self> {
        if let Some(rest) = raw.strip_prefix("job:") {
            let id = rest.parse::<u64>().ok().filter(|&v| v > 0)?;
            return Some(Self::Job(id));
        }
        if let Some(rest) = raw.strip_prefix("link:") {
            let id = rest.parse::<u64>().ok().filter(|&v| v > 0)?;
            return Some(Self::Link(id));
        }
        None
    }

    #[must_use]
    pub const fn is_job(self) -> bool {
        matches!(self, Self::Job(_))
    }

    #[must_use]
    pub const fn is_link(self) -> bool {
        matches!(self, Self::Link(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowState {
    Pending,
    Reviewed,
    RetryRequested,
    Skipped,
    Cancelled,
    Expired,
    Resolved,
    ManuallyCompleted,
}

impl WorkflowState {
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Reviewed)
    }

    #[must_use]
    pub const fn blocks_dispatch(self) -> bool {
        matches!(
            self,
            Self::Pending | Self::Reviewed | Self::Skipped | Self::Expired
        )
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Reviewed => "reviewed",
            Self::RetryRequested => "retry_requested",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
            Self::Resolved => "resolved",
            Self::ManuallyCompleted => "manually_completed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Review,
    Skip,
    Cancel,
    Retry,
    OpenBrowser,
    ManualComplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationLevel {
    DigestVerified,
    ManuallyConfirmed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualImportRecord {
    pub verification: VerificationLevel,
    pub bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest_algorithm: Option<String>,
    pub published_name: String,
    pub completed_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionItem {
    pub id: String,
    pub subject: Subject,
    pub provider: String,
    pub host: String,
    pub source_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_md5: Option<String>,
    pub detection: DetectionKind,
    pub restriction: Restriction,
    pub workflow: WorkflowState,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limitation: Option<String>,
    pub created_ms: u64,
    pub updated_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_import: Option<ManualImportRecord>,
}

impl AttentionItem {
    #[must_use]
    pub fn binding_server_deadline(&self, now_ms: u64) -> Option<u64> {
        self.retry_after_ms.filter(|&until| until > now_ms)
    }

    #[must_use]
    pub fn blocks_dispatch(&self) -> bool {
        if self.detection == DetectionKind::RateLimited {
            return self.workflow == WorkflowState::Skipped;
        }
        self.workflow.blocks_dispatch()
    }

    fn valid(&self) -> bool {
        !self.id.is_empty()
            && self.id == self.subject.attention_id()
            && !self.provider.is_empty()
            && self.provider.len() <= MAX_PROVIDER_LEN
            && !self.host.is_empty()
            && self.host.len() <= MAX_HOST_LEN
            && sanitize_public_url(&self.source_url).is_some()
            && self
                .filename
                .as_deref()
                .is_none_or(|n| n.len() <= MAX_NAME_LEN)
            && self.reason.len() <= 200
            && self
                .limitation
                .as_deref()
                .is_none_or(|l| l.len() <= MAX_LIMITATION_LEN)
            && !self.reason.chars().any(char::is_control)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionSummary {
    pub pending: usize,
    pub downloads: usize,
    pub links: usize,
    pub expired: usize,
    pub by_kind: BTreeMap<String, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttentionStore {
    pub version: u8,
    pub items: Vec<AttentionItem>,
}

impl Default for AttentionStore {
    fn default() -> Self {
        Self {
            version: VERSION,
            items: Vec::new(),
        }
    }
}

impl AttentionStore {
    fn valid(&self) -> bool {
        self.items.len() <= MAX_ENTRIES && self.items.iter().all(AttentionItem::valid)
    }

    pub fn expire_stale(&mut self, now_ms: u64) -> usize {
        let mut changed = 0_usize;
        for item in &mut self.items {
            if item.workflow.is_active()
                && let Some(expires) = item.expires_ms
                && expires <= now_ms
            {
                if item.detection == DetectionKind::RateLimited {
                    item.workflow = WorkflowState::Resolved;
                } else {
                    item.workflow = WorkflowState::Expired;
                }
                item.updated_ms = now_ms;
                changed += 1;
            }
        }
        changed
    }

    #[must_use]
    pub fn summary(&self) -> AttentionSummary {
        let mut summary = AttentionSummary::default();
        for item in &self.items {
            if item.workflow == WorkflowState::Expired {
                summary.expired += 1;
            }
            if item.workflow.is_active() {
                summary.pending += 1;
                if item.subject.is_job() {
                    summary.downloads += 1;
                } else {
                    summary.links += 1;
                }
                *summary
                    .by_kind
                    .entry(item.detection.code().to_owned())
                    .or_insert(0) += 1;
            }
        }
        summary
    }

    #[must_use]
    pub fn find(&self, id: &str) -> Option<&AttentionItem> {
        self.items.iter().find(|item| item.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut AttentionItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }
}

#[derive(Clone, Debug)]
pub struct NewAttention {
    pub subject: Subject,
    pub provider: String,
    pub source_url: String,
    pub filename: Option<String>,
    pub expected_size: Option<u64>,
    pub expected_sha256: Option<String>,
    pub expected_md5: Option<String>,
    pub detection: Detection,
    pub retry_after_ms: Option<u64>,
    pub ttl_ms: Option<u64>,
}

#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

#[must_use]
pub fn sanitize_public_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_LEN || trimmed.chars().any(char::is_control) {
        return None;
    }
    let mut parsed = Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    if host.is_empty() || host.len() > MAX_HOST_LEN {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        parsed.set_username("").ok()?;
        parsed.set_password(None).ok()?;
    }
    parsed.set_fragment(None);
    let cleaned = parsed.into();
    if String::len(&cleaned) > MAX_URL_LEN {
        return None;
    }
    Some(cleaned)
}

fn host_of(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host.is_empty() || host.len() > MAX_HOST_LEN {
        return None;
    }
    Some(host)
}

fn sanitize_name(raw: Option<String>) -> Option<String> {
    raw.and_then(|s| {
        let cleaned = sanitize_reason(&s);
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned.chars().take(MAX_NAME_LEN).collect())
        }
    })
}

fn sanitize_provider(raw: &str) -> String {
    let cleaned = sanitize_reason(raw);
    if cleaned.is_empty() {
        "direct".to_owned()
    } else {
        cleaned.chars().take(MAX_PROVIDER_LEN).collect()
    }
}

pub fn load(root: &Path) -> Result<AttentionStore, Error> {
    let path = root.join(FILE);
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(AttentionStore::default());
        }
        Err(error) => return Err(Error::Io(error)),
    };
    if !file.metadata()?.is_file() {
        return Err(Error::Corrupt);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Corrupt);
    }
    let store: AttentionStore = serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt)?;
    if store.version != VERSION {
        return Err(Error::Version(store.version));
    }
    if !store.valid() {
        return Err(Error::Corrupt);
    }
    Ok(store)
}

fn write_atomic(root: &Path, store: &AttentionStore) -> Result<(), Error> {
    fs::create_dir_all(root)?;
    let bytes = serde_json::to_vec_pretty(store).map_err(|_| Error::Corrupt)?;
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(root.join(FILE))
        .map_err(|e| Error::Io(e.error))?;
    Ok(())
}

fn update<R>(
    root: &Path,
    change: impl FnOnce(&mut AttentionStore) -> Result<R, Error>,
) -> Result<R, Error> {
    fs::create_dir_all(root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(format!("{FILE}.lock")))?;
    lock.lock()?;
    let mut store = load(root)?;
    let before = store.clone();
    let result = change(&mut store)?;
    if store != before {
        write_atomic(root, &store)?;
    }
    Ok(result)
}

pub fn record(root: &Path, input: NewAttention, now: u64) -> Result<AttentionItem, Error> {
    let source_url = sanitize_public_url(&input.source_url).ok_or(Error::InvalidUrl)?;
    let host = host_of(&source_url).ok_or(Error::InvalidUrl)?;
    let id = input.subject.attention_id();
    let provider = sanitize_provider(&input.provider);
    let filename = sanitize_name(input.filename);
    let retry_after_ms = input.retry_after_ms.or_else(|| {
        input
            .detection
            .retry_after_secs
            .map(|secs| now.saturating_add(secs.saturating_mul(1000)))
    });
    let expires_ms = if input.detection.kind == DetectionKind::RateLimited {
        retry_after_ms.or_else(|| Some(now.saturating_add(input.ttl_ms.unwrap_or(DEFAULT_TTL_MS))))
    } else {
        Some(now.saturating_add(input.ttl_ms.unwrap_or(DEFAULT_TTL_MS)))
    };

    update(root, |store| {
        store.expire_stale(now);
        if let Some(existing) = store.find_mut(&id) {
            existing.provider = provider;
            existing.host = host;
            existing.source_url = source_url;
            if filename.is_some() {
                existing.filename = filename;
            }
            if input.expected_size.is_some() {
                existing.expected_size = input.expected_size;
            }
            if input.expected_sha256.is_some() {
                existing.expected_sha256 = input.expected_sha256;
            }
            if input.expected_md5.is_some() {
                existing.expected_md5 = input.expected_md5;
            }
            existing.detection = input.detection.kind;
            existing.restriction = input.detection.restriction;
            existing.reason = input.detection.reason;
            existing.limitation = input.detection.limitation;
            existing.workflow = WorkflowState::Pending;
            existing.updated_ms = now;
            existing.expires_ms = expires_ms;
            existing.retry_after_ms = match (existing.retry_after_ms, retry_after_ms) {
                (Some(prev), Some(next)) => Some(prev.max(next)),
                (prev, next) => next.or(prev),
            };
            existing.decision = None;
            existing.decided_ms = None;
            return Ok(existing.clone());
        }
        let item = AttentionItem {
            id,
            subject: input.subject,
            provider,
            host,
            source_url,
            filename,
            expected_size: input.expected_size,
            expected_sha256: input.expected_sha256,
            expected_md5: input.expected_md5,
            detection: input.detection.kind,
            restriction: input.detection.restriction,
            workflow: WorkflowState::Pending,
            reason: input.detection.reason,
            limitation: input.detection.limitation,
            created_ms: now,
            updated_ms: now,
            expires_ms,
            retry_after_ms,
            decision: None,
            decided_ms: None,
            manual_import: None,
        };
        store.items.push(item.clone());
        Ok(item)
    })
}

pub fn list(root: &Path, now: u64) -> Result<AttentionStore, Error> {
    update(root, |store| {
        store.expire_stale(now);
        Ok(store.clone())
    })
}

pub fn expire(root: &Path, now: u64) -> Result<usize, Error> {
    update(root, |store| Ok(store.expire_stale(now)))
}

pub fn is_blocking_job(root: &Path, job_id: u64, now: u64) -> Result<Option<AttentionItem>, Error> {
    let mut store = load(root)?;
    let changed = store.expire_stale(now);
    let id = Subject::Job(job_id).attention_id();
    let blocked = store
        .find(&id)
        .filter(|item| item.blocks_dispatch())
        .cloned();
    if changed > 0 {
        let _ = expire(root, now);
    }
    Ok(blocked)
}

pub fn decide(root: &Path, id: &str, decision: Decision, now: u64) -> Result<AttentionItem, Error> {
    update(root, |store| {
        store.expire_stale(now);
        let item = store
            .find_mut(id)
            .ok_or_else(|| Error::NotFound(id.to_owned()))?;
        match decision {
            Decision::Review | Decision::OpenBrowser => {
                if item.workflow == WorkflowState::Pending {
                    item.workflow = WorkflowState::Reviewed;
                }
            }
            Decision::Skip => {
                item.workflow = WorkflowState::Skipped;
            }
            Decision::Cancel => {
                item.workflow = WorkflowState::Cancelled;
            }
            Decision::Retry => {
                if let Some(deadline) = item.binding_server_deadline(now) {
                    let remaining_secs = deadline.saturating_sub(now).div_ceil(1000);
                    return Err(Error::ServerDeadlineActive {
                        id: item.id.clone(),
                        remaining_secs,
                    });
                }
                item.workflow = WorkflowState::RetryRequested;
            }
            Decision::ManualComplete => {
                item.workflow = WorkflowState::ManuallyCompleted;
            }
        }
        item.decision = Some(decision);
        item.decided_ms = Some(now);
        item.updated_ms = now;
        Ok(item.clone())
    })
}

pub fn resolve(root: &Path, subject: Subject, now: u64) -> Result<bool, Error> {
    let id = subject.attention_id();
    update(root, |store| {
        let Some(item) = store.find_mut(&id) else {
            return Ok(false);
        };
        if matches!(
            item.workflow,
            WorkflowState::Resolved | WorkflowState::ManuallyCompleted
        ) {
            return Ok(false);
        }
        item.workflow = WorkflowState::Resolved;
        item.updated_ms = now;
        Ok(true)
    })
}

pub fn mark_manually_completed(
    root: &Path,
    job_id: u64,
    record: ManualImportRecord,
    now: u64,
) -> Result<Option<AttentionItem>, Error> {
    let id = Subject::Job(job_id).attention_id();
    update(root, |store| {
        let Some(item) = store.find_mut(&id) else {
            return Ok(None);
        };
        item.workflow = WorkflowState::ManuallyCompleted;
        item.decision = Some(Decision::ManualComplete);
        item.decided_ms = Some(now);
        item.updated_ms = now;
        item.manual_import = Some(record);
        Ok(Some(item.clone()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input(subject: Subject, kind: DetectionKind) -> NewAttention {
        NewAttention {
            subject,
            provider: "KatFile".to_owned(),
            source_url: "https://user:secret@katfile.com/abc123456789/file.bin#frag".to_owned(),
            filename: Some("file.bin".to_owned()),
            expected_size: Some(4096),
            expected_sha256: None,
            expected_md5: None,
            detection: Detection::from_kind(kind),
            retry_after_ms: None,
            ttl_ms: Some(60_000),
        }
    }

    #[test]
    fn sanitizes_url_strips_credentials_and_persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let recorded = record(
            dir.path(),
            sample_input(Subject::Job(7), DetectionKind::Turnstile),
            1_000,
        )
        .unwrap();
        assert_eq!(recorded.id, "job:7");
        assert_eq!(
            recorded.source_url,
            "https://katfile.com/abc123456789/file.bin"
        );
        assert!(!recorded.source_url.contains("secret"));
        assert!(recorded.limitation.is_some());

        let reloaded = load(dir.path()).unwrap();
        assert_eq!(reloaded.items.len(), 1);
        assert_eq!(reloaded.summary().pending, 1);
        assert_eq!(reloaded.summary().downloads, 1);
        assert!(is_blocking_job(dir.path(), 7, 2_000).unwrap().is_some());
    }

    #[test]
    fn expires_stale_items_and_preserves_binding_server_deadline() {
        let dir = tempfile::tempdir().unwrap();
        record(
            dir.path(),
            sample_input(Subject::Job(1), DetectionKind::PageChallenge),
            1_000,
        )
        .unwrap();
        let changed = expire(dir.path(), 70_000).unwrap();
        assert_eq!(changed, 1);
        let store = load(dir.path()).unwrap();
        assert_eq!(
            store.find("job:1").unwrap().workflow,
            WorkflowState::Expired
        );
        assert_eq!(store.summary().pending, 0);
        assert_eq!(store.summary().expired, 1);

        let mut rl = sample_input(Subject::Job(2), DetectionKind::RateLimited);
        rl.retry_after_ms = Some(100_000);
        record(dir.path(), rl, 10_000).unwrap();
        let err = decide(dir.path(), "job:2", Decision::Retry, 20_000).unwrap_err();
        assert!(matches!(err, Error::ServerDeadlineActive { .. }));

        let retried = decide(dir.path(), "job:2", Decision::Retry, 105_000).unwrap();
        assert_eq!(retried.workflow, WorkflowState::RetryRequested);
        assert!(is_blocking_job(dir.path(), 2, 105_000).unwrap().is_none());
    }
}
