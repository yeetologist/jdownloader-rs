use crate::{
    collection::{
        AutoConfirmMode, AvailabilityStatus, CollectedLink, CollectionError, LinkOrigin,
        ProviderKind, SizeInfo, TrustState,
        engine::{FilterDecision, RuleApplication, RuleEngine},
        extract_extension, is_media_handoff_url, sanitize_url,
    },
    grab,
};
use jd_form::cancel::CancelToken;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashSet, VecDeque},
    fmt,
    sync::Arc,
};
use tokio::sync::Semaphore;

const MAX_RECENT_EVENTS: usize = 64;
const MAX_CLIPBOARD_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "until_epoch_ms", rename_all = "snake_case")]
pub enum SuspendMode {
    #[default]
    Active,
    UntilEpochMs(u64),
    UntilRestart,
    Permanent,
}

impl SuspendMode {
    #[must_use]
    pub const fn suspend_minutes(now_epoch_ms: u64, minutes: u64) -> Self {
        Self::UntilEpochMs(now_epoch_ms.saturating_add(minutes.saturating_mul(60_000)))
    }

    #[must_use]
    pub const fn is_active(self, now_epoch_ms: u64) -> bool {
        match self {
            Self::Active => true,
            Self::UntilEpochMs(deadline) => now_epoch_ms >= deadline,
            Self::UntilRestart | Self::Permanent => false,
        }
    }

    #[must_use]
    pub const fn on_restart(self) -> Self {
        match self {
            Self::UntilRestart => Self::Active,
            other => other,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkMode {
    #[default]
    Online,
    Offline,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionPrefs {
    pub clipboard_enabled: bool,
    pub suspend: SuspendMode,
    pub network_mode: NetworkMode,
    pub auto_confirm_enabled: bool,
    pub auto_confirm_delay_secs: u16,
    pub notifications_enabled: bool,
    pub max_filtered_entries: usize,
    pub metadata_concurrency: usize,
}

impl Default for CollectionPrefs {
    fn default() -> Self {
        Self {
            clipboard_enabled: false,
            suspend: SuspendMode::Active,
            network_mode: NetworkMode::Online,
            auto_confirm_enabled: false,
            auto_confirm_delay_secs: 10,
            notifications_enabled: true,
            max_filtered_entries: 2_000,
            metadata_concurrency: 4,
        }
    }
}

impl CollectionPrefs {
    #[must_use]
    pub const fn clipboard_listening(&self, now_epoch_ms: u64) -> bool {
        self.clipboard_enabled && self.suspend.is_active(now_epoch_ms)
    }

    #[must_use]
    pub const fn after_restart(&self) -> Self {
        Self {
            suspend: self.suspend.on_restart(),
            ..*self
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardPayload {
    Empty,
    Text(String),
    Html { html: String, plain: Option<String> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardError {
    Restricted,
    Unavailable,
    PayloadTooLarge,
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Restricted => "clipboard access restricted by OS; use manual paste",
            Self::Unavailable => "clipboard unavailable in this environment",
            Self::PayloadTooLarge => "clipboard payload exceeds size limit",
        })
    }
}

impl std::error::Error for ClipboardError {}

pub trait ClipboardSource {
    fn read_snapshot(&mut self) -> Result<ClipboardPayload, ClipboardError>;
}

#[derive(Default)]
pub struct SyntheticClipboard {
    events: VecDeque<Result<ClipboardPayload, ClipboardError>>,
}

impl SyntheticClipboard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_text(&mut self, text: impl Into<String>) {
        self.events
            .push_back(Ok(ClipboardPayload::Text(text.into())));
    }

    pub fn push_html(&mut self, html: impl Into<String>, plain: Option<String>) {
        self.events.push_back(Ok(ClipboardPayload::Html {
            html: html.into(),
            plain,
        }));
    }

    pub fn push_error(&mut self, error: ClipboardError) {
        self.events.push_back(Err(error));
    }
}

impl ClipboardSource for SyntheticClipboard {
    fn read_snapshot(&mut self) -> Result<ClipboardPayload, ClipboardError> {
        self.events
            .pop_front()
            .unwrap_or(Ok(ClipboardPayload::Empty))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardPollOutcome {
    Disabled,
    Suspended,
    RestrictedFallback,
    UnchangedOrDuplicateEvent,
    IgnoredUnrelatedText,
    Extracted(Vec<CollectedLink>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct EventFingerprint {
    len: usize,
    digest: [u8; 32],
}

impl EventFingerprint {
    fn from_payload(payload: &ClipboardPayload) -> Option<Self> {
        let mut hasher = Sha256::new();
        let len = match payload {
            ClipboardPayload::Empty => return None,
            ClipboardPayload::Text(t) => {
                if t.trim().is_empty() {
                    return None;
                }
                hasher.update(b"text:");
                hasher.update(t.as_bytes());
                t.len()
            }
            ClipboardPayload::Html { html, plain } => {
                hasher.update(b"html:");
                hasher.update(html.as_bytes());
                if let Some(p) = plain {
                    hasher.update(b"|plain:");
                    hasher.update(p.as_bytes());
                }
                html.len() + plain.as_ref().map_or(0, String::len)
            }
        };
        let digest: [u8; 32] = hasher.finalize().into();
        Some(Self { len, digest })
    }
}

#[derive(Default)]
pub struct ClipboardMonitor {
    recent_order: VecDeque<EventFingerprint>,
    recent_set: HashSet<EventFingerprint>,
}

impl ClipboardMonitor {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn poll(
        &mut self,
        source: &mut dyn ClipboardSource,
        prefs: &CollectionPrefs,
        now_epoch_ms: u64,
    ) -> ClipboardPollOutcome {
        if !prefs.clipboard_enabled {
            return ClipboardPollOutcome::Disabled;
        }
        if !prefs.suspend.is_active(now_epoch_ms) {
            return ClipboardPollOutcome::Suspended;
        }
        let payload = match source.read_snapshot() {
            Ok(p) => p,
            Err(ClipboardError::Restricted | ClipboardError::Unavailable) => {
                return ClipboardPollOutcome::RestrictedFallback;
            }
            Err(ClipboardError::PayloadTooLarge) => {
                return ClipboardPollOutcome::IgnoredUnrelatedText;
            }
        };
        let Some(fp) = EventFingerprint::from_payload(&payload) else {
            return ClipboardPollOutcome::UnchangedOrDuplicateEvent;
        };
        if fp.len > MAX_CLIPBOARD_BYTES {
            return ClipboardPollOutcome::IgnoredUnrelatedText;
        }
        if self.recent_set.contains(&fp) {
            return ClipboardPollOutcome::UnchangedOrDuplicateEvent;
        }
        self.record_fingerprint(fp);
        let links = extract_links_from_payload(&payload, LinkOrigin::Clipboard);
        if links.is_empty() {
            ClipboardPollOutcome::IgnoredUnrelatedText
        } else {
            ClipboardPollOutcome::Extracted(links)
        }
    }

    fn record_fingerprint(&mut self, fp: EventFingerprint) {
        if self.recent_order.len() >= MAX_RECENT_EVENTS
            && let Some(oldest) = self.recent_order.pop_front()
        {
            self.recent_set.remove(&oldest);
        }
        self.recent_set.insert(fp);
        self.recent_order.push_back(fp);
    }

    #[must_use]
    pub fn tracked_event_count(&self) -> usize {
        self.recent_set.len()
    }
}

#[must_use]
pub fn extract_links_from_payload(
    payload: &ClipboardPayload,
    origin: LinkOrigin,
) -> Vec<CollectedLink> {
    match payload {
        ClipboardPayload::Empty => Vec::new(),
        ClipboardPayload::Text(text) => extract_links_from_mixed(text, None, origin),
        ClipboardPayload::Html { html, plain } => {
            let mut out = extract_links_from_mixed(html, None, origin);
            if let Some(p) = plain {
                let mut seen: HashSet<String> = out.iter().map(CollectedLink::dedupe_key).collect();
                for link in extract_links_from_mixed(p, None, origin) {
                    if seen.insert(link.dedupe_key()) {
                        out.push(link);
                    }
                }
            }
            out
        }
    }
}

#[must_use]
pub fn extract_links_from_mixed(
    input: &str,
    base: Option<&Url>,
    origin: LinkOrigin,
) -> Vec<CollectedLink> {
    if input.len() > MAX_CLIPBOARD_BYTES {
        return Vec::new();
    }
    let mut urls: Vec<Url> = Vec::new();
    let mut seen_urls: HashSet<String> = HashSet::new();

    if let Ok(found) = grab::extract(input, base) {
        for url in found {
            if seen_urls.insert(url.as_str().to_owned()) {
                urls.push(url);
            }
        }
    }
    for token in input.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>')) {
        let trimmed = token
            .trim_start_matches(['(', '[', '{', '`'])
            .trim_end_matches([')', ']', '}', '`', '.', ',', ';', '!']);
        if !trimmed.contains("://") || trimmed.len() > 4096 {
            continue;
        }
        let Ok(parsed) = Url::parse(trimmed) else {
            continue;
        };
        if is_media_handoff_url(&parsed)
            && let Ok(clean) = sanitize_url(&parsed)
            && seen_urls.insert(clean.as_str().to_owned())
        {
            urls.push(clean);
        }
    }

    let mut out = Vec::new();
    let mut seen_keys = HashSet::new();
    for url in urls {
        if let Ok(link) = CollectedLink::from_url(&url, origin)
            && seen_keys.insert(link.dedupe_key())
        {
            out.push(link);
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeOutcome {
    pub status: AvailabilityStatus,
    pub size: SizeInfo,
    pub filename: Option<String>,
    pub provider_folder: Option<String>,
    pub trust: Option<TrustState>,
}

pub trait MetadataProber: Send + Sync {
    fn probe(
        &self,
        url: &str,
        provider: ProviderKind,
        token: &CancelToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ProbeOutcome> + Send + '_>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedLinkResult {
    pub index: usize,
    pub link: CollectedLink,
    pub filter_decision: FilterDecision,
    pub rule_applications: Vec<RuleApplication>,
}

pub struct MetadataChecker {
    concurrency: usize,
}

impl MetadataChecker {
    #[must_use]
    pub fn new(concurrency: usize) -> Self {
        Self {
            concurrency: concurrency.clamp(1, 16),
        }
    }

    pub async fn check_batch(
        &self,
        links: Vec<CollectedLink>,
        prober: Arc<dyn MetadataProber>,
        engine: Arc<RuleEngine>,
        offline_mode: bool,
        token: CancelToken,
    ) -> Result<Vec<CheckedLinkResult>, CollectionError> {
        if offline_mode {
            return Ok(links
                .into_iter()
                .enumerate()
                .map(|(index, mut link)| {
                    let filter_decision = engine.drop_by_url(&link);
                    let rule_applications = if matches!(filter_decision, FilterDecision::Allowed) {
                        engine.run_by_url(&mut link)
                    } else {
                        Vec::new()
                    };
                    CheckedLinkResult {
                        index,
                        link,
                        filter_decision,
                        rule_applications,
                    }
                })
                .collect());
        }

        let sem = Arc::new(Semaphore::new(self.concurrency));
        let mut handles = Vec::with_capacity(links.len());

        for (index, mut link) in links.into_iter().enumerate() {
            let sem_clone = Arc::clone(&sem);
            let prober_clone = Arc::clone(&prober);
            let engine_clone = Arc::clone(&engine);
            let token_clone = token.clone();
            handles.push(tokio::spawn(async move {
                if token_clone.is_cancelled() {
                    return None;
                }
                let Ok(_permit) = sem_clone.acquire_owned().await else {
                    return None;
                };
                if token_clone.is_cancelled() {
                    return None;
                }
                let outcome = prober_clone
                    .probe(&link.sanitized_url, link.provider, &token_clone)
                    .await;
                if token_clone.is_cancelled() {
                    return None;
                }
                link.status = outcome.status;
                if outcome.size != SizeInfo::Unknown {
                    link.size = outcome.size;
                }
                if let Some(name) = outcome.filename {
                    link.apply_provider_metadata(
                        None,
                        Some(name),
                        outcome.provider_folder,
                        SizeInfo::Unknown,
                    );
                } else if let Some(folder) = outcome.provider_folder {
                    link.apply_provider_metadata(None, None, Some(folder), SizeInfo::Unknown);
                }
                if let Some(trust) = outcome.trust
                    && link.trust != TrustState::Malicious
                {
                    link.trust = trust;
                }
                if let Some(name) = &link.filename
                    && link.extension.is_none()
                {
                    link.extension = extract_extension(name);
                }
                let filter_decision = engine_clone.drop_by_file(&link);
                let rule_applications = if matches!(filter_decision, FilterDecision::Allowed) {
                    engine_clone.run_by_file(&mut link)
                } else {
                    Vec::new()
                };
                Some(CheckedLinkResult {
                    index,
                    link,
                    filter_decision,
                    rule_applications,
                })
            }));
        }

        let mut results = Vec::new();
        for handle in handles {
            if let Ok(Some(item)) = handle.await {
                results.push(item);
            }
        }
        results.sort_by_key(|r| r.index);
        Ok(results)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AutoConfirmState {
    #[default]
    Idle,
    Counting {
        remaining_secs: u16,
        eligible_ids: Vec<u64>,
    },
    Cancelled,
    ReadyToPromote {
        eligible_ids: Vec<u64>,
    },
}

#[must_use]
pub fn is_auto_confirm_eligible(link: &CollectedLink) -> bool {
    link.enabled
        && link.trust == TrustState::Trusted
        && link.auto_confirm != AutoConfirmMode::Disabled
        && link.status != AvailabilityStatus::Offline
        && link.filename.is_some()
        && RuleEngine::check_mandatory_safety(link).is_none()
}

#[derive(Clone, Debug, Default)]
pub struct AutoConfirmCountdown {
    state: AutoConfirmState,
}

impl AutoConfirmCountdown {
    #[must_use]
    pub const fn state(&self) -> &AutoConfirmState {
        &self.state
    }

    pub fn arm(&mut self, prefs: &CollectionPrefs, items: &[(u64, &CollectedLink)]) {
        if !prefs.auto_confirm_enabled {
            self.state = AutoConfirmState::Idle;
            return;
        }
        let eligible_ids: Vec<u64> = items
            .iter()
            .filter(|(_, link)| is_auto_confirm_eligible(link))
            .map(|(id, _)| *id)
            .collect();
        if eligible_ids.is_empty() {
            self.state = AutoConfirmState::Idle;
        } else {
            self.state = AutoConfirmState::Counting {
                remaining_secs: prefs.auto_confirm_delay_secs.max(1),
                eligible_ids,
            };
        }
    }

    pub fn tick(&mut self) -> Option<Vec<u64>> {
        match &mut self.state {
            AutoConfirmState::Counting {
                remaining_secs,
                eligible_ids,
            } => {
                if *remaining_secs <= 1 {
                    let ids = std::mem::take(eligible_ids);
                    self.state = AutoConfirmState::ReadyToPromote {
                        eligible_ids: ids.clone(),
                    };
                    Some(ids)
                } else {
                    *remaining_secs -= 1;
                    None
                }
            }
            _ => None,
        }
    }

    pub fn cancel(&mut self) {
        self.state = AutoConfirmState::Cancelled;
    }

    pub fn review(&mut self) {
        self.state = AutoConfirmState::Idle;
    }

    pub fn add_now(&mut self) -> Option<Vec<u64>> {
        if let AutoConfirmState::Counting { eligible_ids, .. } = &mut self.state {
            let ids = std::mem::take(eligible_ids);
            self.state = AutoConfirmState::ReadyToPromote {
                eligible_ids: ids.clone(),
            };
            Some(ids)
        } else {
            None
        }
    }
}
