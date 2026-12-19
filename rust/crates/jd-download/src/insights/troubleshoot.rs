use crate::{
    catalog::{Job, State},
    insights::{Provider, sanitize_url},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fmt::{self, Write as _},
    fs, io,
    path::Path,
};
use url::Url;

pub const WAITS_FILE: &str = "waits.json";
pub const WAITS_VERSION: u8 = 1;
const MAX_WAITS_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Error {
    InvalidWaitsVersion(u8),
    CorruptWaits,
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWaitsVersion(v) => write!(f, "unsupported waits.json version {v}"),
            Self::CorruptWaits => f.write_str("corrupt waits.json"),
            Self::Io(msg) => write!(f, "troubleshoot storage error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EngineStatus {
    Waiting,
    Failed,
    Paused,
    Blocked,
    Running,
    Queued,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WaitScope {
    Job,
    Host,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionKind {
    Retry,
    Resume,
    Renew,
    ClearWait,
    CheckDisk,
    CopyDiagnostics,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiagnosticEntry {
    pub job_id: u64,
    pub attempt: u64,
    pub timestamp_secs: u64,
    pub state: String,
    pub category: String,
    pub detail: String,
    pub action: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RawWaitScope {
    Job(u64),
    Host(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitEntry {
    pub scope: RawWaitScope,
    pub cause: String,
    pub since_ms: u64,
    pub until_ms: u64,
    pub detail: String,
    #[serde(default)]
    pub retries: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct WaitsDocument {
    version: u8,
    entries: Vec<WaitEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TroubleshootItem {
    pub job_id: u64,
    pub filename: String,
    pub provider: Provider,
    pub host: String,
    pub sanitized_source: String,
    pub engine_status: EngineStatus,
    pub category: String,
    pub detail: String,
    pub meaningful_cause: String,
    pub wait_scope: Option<WaitScope>,
    pub cooldown_remaining_secs: Option<u64>,
    pub cooldown_until_ms: Option<u64>,
    pub retries: u32,
    pub actions: Vec<ActionKind>,
    #[serde(default)]
    pub routing: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TroubleshootSummary {
    pub generated_at_ms: u64,
    pub items: Vec<TroubleshootItem>,
    pub host_cooldowns: Vec<HostCooldown>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HostCooldown {
    pub host: String,
    pub cause: String,
    pub meaningful_cause: String,
    pub remaining_secs: u64,
    pub until_ms: u64,
    pub detail: String,
}

pub fn load_waits(root: &Path) -> Result<Vec<WaitEntry>, Error> {
    let path = root.join(WAITS_FILE);
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::Io(e.to_string())),
        Ok(m) => m,
    };
    if !meta.is_file() || meta.len() > MAX_WAITS_BYTES {
        return Err(Error::CorruptWaits);
    }
    let bytes = fs::read(&path).map_err(|e| Error::Io(e.to_string()))?;
    let doc: WaitsDocument = serde_json::from_slice(&bytes).map_err(|_| Error::CorruptWaits)?;
    if doc.version != WAITS_VERSION {
        return Err(Error::InvalidWaitsVersion(doc.version));
    }
    Ok(doc.entries)
}

type WaitIndex<'a> = (
    HashMap<u64, &'a WaitEntry>,
    HashMap<String, &'a WaitEntry>,
    Vec<HostCooldown>,
);

fn index_waits(waits: &[WaitEntry], now_ms: u64) -> WaitIndex<'_> {
    let mut job_waits: HashMap<u64, &WaitEntry> = HashMap::new();
    let mut host_waits: HashMap<String, &WaitEntry> = HashMap::new();
    let mut host_cooldowns = Vec::new();

    for wait in waits {
        if wait.until_ms <= now_ms {
            continue;
        }
        let remaining_secs = wait.until_ms.saturating_sub(now_ms).div_ceil(1000);
        match &wait.scope {
            RawWaitScope::Job(id) => {
                job_waits.insert(*id, wait);
            }
            RawWaitScope::Host(host) => {
                let lc = host.to_ascii_lowercase();
                host_waits.insert(lc.clone(), wait);
                host_cooldowns.push(HostCooldown {
                    host: lc,
                    cause: wait.cause.clone(),
                    meaningful_cause: explain_cause(&wait.cause, &wait.detail),
                    remaining_secs,
                    until_ms: wait.until_ms,
                    detail: sanitize_detail(&wait.detail),
                });
            }
        }
    }
    host_cooldowns.sort_by(|a, b| a.host.cmp(&b.host));
    (job_waits, host_waits, host_cooldowns)
}

#[must_use]
pub fn build_summary(
    jobs: &[Job],
    diagnostics: &[DiagnosticEntry],
    waits: &[WaitEntry],
    now_ms: u64,
) -> TroubleshootSummary {
    let mut latest_diag: HashMap<u64, &DiagnosticEntry> = HashMap::new();
    for entry in diagnostics {
        latest_diag.insert(entry.job_id, entry);
    }

    let (job_waits, host_waits, host_cooldowns) = index_waits(waits, now_ms);

    let mut items = Vec::new();
    for job in jobs {
        let host = Url::parse(&job.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .unwrap_or_default();
        let active_wait = job_waits
            .get(&job.id.0)
            .copied()
            .map(|w| (WaitScope::Job, w))
            .or_else(|| host_waits.get(&host).copied().map(|w| (WaitScope::Host, w)));
        let diag = latest_diag.get(&job.id.0).copied();

        let include = matches!(job.state, State::Failed | State::Paused)
            || active_wait.is_some()
            || diag.is_some_and(|d| d.state == "Failed" && job.state != State::Completed);
        if !include {
            continue;
        }

        let (engine_status, category, detail, wait_scope, remaining, until_ms, retries) =
            if let Some((scope, wait)) = active_wait {
                let rem = wait.until_ms.saturating_sub(now_ms).div_ceil(1000);
                (
                    EngineStatus::Waiting,
                    wait.cause.clone(),
                    sanitize_detail(&wait.detail),
                    Some(scope),
                    Some(rem),
                    Some(wait.until_ms),
                    wait.retries,
                )
            } else {
                let cat = diag.map_or_else(
                    || default_category_for_state(job.state).to_owned(),
                    |d| d.category.clone(),
                );
                let det = diag.map_or_else(String::new, |d| sanitize_detail(&d.detail));
                let status = classify_status(job.state, &cat);
                (status, cat, det, None, None, None, 0)
            };

        let meaningful_cause = explain_cause(&category, &detail);
        let actions = recommended_actions(engine_status, &category);
        let filename = job
            .output
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_owned();

        items.push(TroubleshootItem {
            job_id: job.id.0,
            filename,
            provider: Provider::classify(&job.url),
            host,
            sanitized_source: sanitize_url(&job.url),
            engine_status,
            category,
            detail,
            meaningful_cause,
            wait_scope,
            cooldown_remaining_secs: remaining,
            cooldown_until_ms: until_ms,
            retries,
            actions,
            routing: url::Url::parse(&job.url).map_or_else(
                |_| String::new(),
                |u| crate::providers::classify(&u).explain(),
            ),
        });
    }

    TroubleshootSummary {
        generated_at_ms: now_ms,
        items,
        host_cooldowns,
    }
}

#[must_use]
pub fn explain_cause(category: &str, detail: &str) -> String {
    let base = match category {
        "ip-blocked" => "Host blocked this IP temporarily; waiting before retrying",
        "host-unavailable" => {
            "Host is temporarily unavailable; all downloads for this host are paused"
        }
        "file-unavailable" => "File is temporarily unavailable on the host; waiting to retry",
        "connection" | "network" => "Network or connection error prevented transfer",
        "rate-limited" => "Provider rate limit reached; cooldown required before retrying",
        "not-found" => "Remote file was removed or is no longer available",
        "denied" => "Access was denied or temporary download link expired",
        "captcha" => "Provider requested CAPTCHA verification",
        "password" => "Protected resource requires a password",
        "account" => "Provider requires an account or quota has been reached",
        "server" => "Remote server returned a temporary error",
        "http" => "Remote server returned an unexpected HTTP response",
        "integrity" => "Checksum verification failed; partial or corrupted data rejected",
        "changed" => "Remote file changed since transfer started; safe resume refused",
        "storage" => "Insufficient free disk space or folder permission problem",
        "destination" => "Destination file already exists or path is invalid",
        "link" => "Unsupported or malformed link",
        "interrupted" => "Previous transfer session stopped unexpectedly",
        "cancelled" => "Transfer was cancelled by user request",
        "paused" => "Transfer is paused",
        "retry" => "Transient error; scheduled for retry",
        _ => "Transfer requires attention",
    };
    if detail.is_empty() {
        base.to_owned()
    } else {
        format!("{base} ({detail})")
    }
}

#[must_use]
pub fn recommended_actions(status: EngineStatus, category: &str) -> Vec<ActionKind> {
    let mut actions = Vec::new();
    match status {
        EngineStatus::Waiting => {
            actions.push(ActionKind::ClearWait);
            actions.push(ActionKind::Resume);
        }
        EngineStatus::Paused => {
            actions.push(ActionKind::Resume);
        }
        EngineStatus::Blocked => {
            if category == "storage" {
                actions.push(ActionKind::CheckDisk);
            }
            if matches!(
                category,
                "denied" | "not-found" | "changed" | "captcha" | "account"
            ) {
                actions.push(ActionKind::Renew);
            }
            actions.push(ActionKind::Retry);
        }
        EngineStatus::Failed => match category {
            "storage" => {
                actions.push(ActionKind::CheckDisk);
                actions.push(ActionKind::Retry);
            }
            "denied" | "not-found" | "changed" => {
                actions.push(ActionKind::Renew);
                actions.push(ActionKind::Retry);
            }
            _ => {
                actions.push(ActionKind::Retry);
            }
        },
        EngineStatus::Running | EngineStatus::Queued => {}
    }
    actions.push(ActionKind::CopyDiagnostics);
    actions
}

#[must_use]
pub fn sanitize_detail(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ' | ':'))
        .take(64)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[must_use]
pub fn export_sanitized(summary: &TroubleshootSummary) -> String {
    let mut out = format!(
        "JDownloader Diagnostics Report (sanitized, no tokens/credentials)\nItems: {} | Host cooldowns: {}\n",
        summary.items.len(),
        summary.host_cooldowns.len()
    );
    for host in &summary.host_cooldowns {
        let _ = writeln!(
            out,
            "- Host cooldown: {} | cause={} | remaining={}s | {}",
            host.host, host.cause, host.remaining_secs, host.meaningful_cause
        );
    }
    for item in &summary.items {
        let cd = item
            .cooldown_remaining_secs
            .map_or_else(String::new, |s| format!(" | cooldown={s}s"));
        let _ = writeln!(
            out,
            "- Job #{} | {} | provider={} | status={:?} | category={}{} | source={} | cause={}",
            item.job_id,
            item.filename,
            item.provider.as_str(),
            item.engine_status,
            item.category,
            cd,
            item.sanitized_source,
            item.meaningful_cause
        );
    }
    out
}

fn default_category_for_state(state: State) -> &'static str {
    match state {
        State::Paused => "paused",
        State::Cancelled => "cancelled",
        State::Failed => "unknown",
        State::Queued | State::Running | State::Completed => "none",
    }
}

fn classify_status(state: State, category: &str) -> EngineStatus {
    match state {
        State::Paused => EngineStatus::Paused,
        State::Running => EngineStatus::Running,
        State::Queued => EngineStatus::Queued,
        State::Failed => {
            if matches!(
                category,
                "storage" | "destination" | "captcha" | "password" | "account" | "not-found"
            ) {
                EngineStatus::Blocked
            } else {
                EngineStatus::Failed
            }
        }
        State::Cancelled | State::Completed => EngineStatus::Failed,
    }
}
