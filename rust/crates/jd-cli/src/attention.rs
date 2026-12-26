use crate::{Error, diagnostics};
use jd_download::{
    attention::{
        self, AttentionItem, AttentionStore, AttentionSummary, Decision, ManualImportRecord,
        NewAttention, Subject, VerificationLevel, WorkflowState, now_ms,
    },
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    manual_import::{self, ImportRequest, TrustedDigest},
    packages::Packages,
    providers::{self, Detection},
    waits::{self, Waits},
};

type Result<T = ()> = std::result::Result<T, Error>;
use serde::Serialize;
use std::{ffi::OsString, path::Path};
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScopeFilter {
    All,
    Downloads,
    Links,
}

#[derive(Serialize)]
struct ListPayload {
    version: u8,
    summary: AttentionSummary,
    items: Vec<AttentionItem>,
}

pub fn record_job(
    root: &Path,
    job: &Job,
    error: &Error,
    retry_after_ms: Option<u64>,
) -> Result<Option<AttentionItem>> {
    let Some(detection) = diagnostics::detection(error) else {
        return Ok(None);
    };
    if !detection.kind.needs_attention() {
        return Ok(None);
    }
    let provider = provider_label(&job.url);
    let filename = job
        .output
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_owned);
    let expected_sha256 = job
        .digest
        .as_ref()
        .map(ToString::to_string)
        .filter(|s| s.len() == 64);
    let expected_md5 = job
        .digest
        .as_ref()
        .map(ToString::to_string)
        .filter(|s| s.len() == 32);
    let item = attention::record(
        root,
        NewAttention {
            subject: Subject::Job(job.id.0),
            provider,
            source_url: job.url.clone(),
            filename,
            expected_size: None,
            expected_sha256,
            expected_md5,
            detection,
            retry_after_ms,
            ttl_ms: None,
        },
        now_ms(),
    )?;
    Ok(Some(item))
}

pub fn record_link(
    root: &Path,
    link_id: u64,
    url: &Url,
    filename: Option<String>,
    expected_size: Option<u64>,
    error: &Error,
) -> Result<Option<AttentionItem>> {
    let Some(detection) = diagnostics::detection(error) else {
        return Ok(None);
    };
    if !detection.kind.needs_attention() {
        return Ok(None);
    }
    let provider = provider_label(url.as_str());
    let item = attention::record(
        root,
        NewAttention {
            subject: Subject::Link(link_id),
            provider,
            source_url: url.as_str().to_owned(),
            filename,
            expected_size,
            expected_sha256: None,
            expected_md5: None,
            detection,
            retry_after_ms: None,
            ttl_ms: None,
        },
        now_ms(),
    )?;
    Ok(Some(item))
}

pub fn resolve_job(root: &Path, job_id: u64) -> Result {
    let _ = attention::resolve(root, Subject::Job(job_id), now_ms())?;
    Ok(())
}

pub fn request_retry_if_present(root: &Path, job_id: u64) {
    let id = Subject::Job(job_id).attention_id();
    let _ = attention::decide(root, &id, Decision::Retry, now_ms());
}

pub fn cancel_if_present(root: &Path, job_id: u64) {
    let id = Subject::Job(job_id).attention_id();
    let _ = attention::decide(root, &id, Decision::Cancel, now_ms());
}

pub fn resolve_link(root: &Path, link_id: u64) -> Result {
    let _ = attention::resolve(root, Subject::Link(link_id), now_ms())?;
    Ok(())
}

pub fn blocking_job(root: &Path, job_id: u64) -> Result<Option<AttentionItem>> {
    Ok(attention::is_blocking_job(root, job_id, now_ms())?)
}

pub fn summary(root: &Path) -> Result<AttentionSummary> {
    let store = attention::list(root, now_ms())?;
    Ok(store.summary())
}

fn provider_label(raw_url: &str) -> String {
    Url::parse(raw_url).ok().map_or_else(
        || "direct".to_owned(),
        |u| providers::classify(&u).provider.label().to_owned(),
    )
}

fn parse_text(raw: Option<&OsString>) -> Result<&str> {
    raw.and_then(|s| s.to_str()).ok_or(Error::Usage)
}

fn parse_scope(raw: &str) -> Result<ScopeFilter> {
    match raw {
        "all" => Ok(ScopeFilter::All),
        "downloads" => Ok(ScopeFilter::Downloads),
        "links" => Ok(ScopeFilter::Links),
        _ => Err(Error::Usage),
    }
}

fn filter_items(
    store: &AttentionStore,
    scope: ScopeFilter,
    include_resolved: bool,
) -> Vec<AttentionItem> {
    store
        .items
        .iter()
        .filter(|item| match scope {
            ScopeFilter::All => true,
            ScopeFilter::Downloads => item.subject.is_job(),
            ScopeFilter::Links => item.subject.is_link(),
        })
        .filter(|item| {
            include_resolved
                || !matches!(
                    item.workflow,
                    WorkflowState::Resolved
                        | WorkflowState::Cancelled
                        | WorkflowState::ManuallyCompleted
                )
        })
        .cloned()
        .collect()
}

fn print_list(
    store: &AttentionStore,
    scope: ScopeFilter,
    include_resolved: bool,
    json: bool,
) -> Result {
    let summary = store.summary();
    let items = filter_items(store, scope, include_resolved);
    if json {
        let payload = ListPayload {
            version: attention::VERSION,
            summary,
            items,
        };
        println!(
            "{}",
            serde_json::to_string(&payload).map_err(|e| std::io::Error::other(e.to_string()))?
        );
        return Ok(());
    }
    println!(
        "attention pending={} downloads={} links={} expired={}",
        summary.pending, summary.downloads, summary.links, summary.expired
    );
    for item in items {
        let name = item.filename.as_deref().unwrap_or("-");
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            item.id,
            item.workflow.label(),
            item.detection.code(),
            item.provider,
            name,
            item.reason
        );
    }
    Ok(())
}

async fn apply_decision(root: &Path, id: &str, decision: Decision, json: bool) -> Result {
    let now = now_ms();
    if decision == Decision::Retry
        && let Some(Subject::Job(job_id)) = Subject::parse_id(id)
        && let waits::ClearJobResult::PreservedServerDeadline(until) =
            Waits::update(root, |list| list.clear_eligible_job(job_id, now))
                .map_err(|e| std::io::Error::other(e.to_string()))?
    {
        let remaining_secs = until.saturating_sub(now).div_ceil(1000);
        return Err(Error::Attention(attention::Error::ServerDeadlineActive {
            id: id.to_owned(),
            remaining_secs,
        }));
    }
    let item = attention::decide(root, id, decision, now)?;
    match (decision, item.subject) {
        (Decision::Retry, Subject::Job(job_id)) => {
            let catalog = Catalog::open(&root.join("catalog.db")).await?;
            if let Some(job) = catalog
                .list()
                .await?
                .into_iter()
                .find(|j| j.id == JobId(job_id))
                && matches!(job.state, State::Failed | State::Paused)
            {
                catalog
                    .transition(JobId(job_id), job.state, State::Queued)
                    .await?;
            }
        }
        (Decision::Cancel, Subject::Job(job_id)) => {
            let catalog = Catalog::open(&root.join("catalog.db")).await?;
            if let Some(job) = catalog
                .list()
                .await?
                .into_iter()
                .find(|j| j.id == JobId(job_id))
                && matches!(job.state, State::Queued | State::Paused | State::Failed)
            {
                catalog
                    .transition(JobId(job_id), job.state, State::Cancelled)
                    .await?;
            }
        }
        _ => (),
    }
    if json {
        println!(
            "{}",
            serde_json::to_string(&item).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else if decision == Decision::OpenBrowser {
        println!("{}", item.source_url);
        if let Some(note) = &item.limitation {
            eprintln!("note: {note}");
        }
    } else {
        println!("{} {}", item.id, item.workflow.label());
    }
    Ok(())
}

#[derive(Serialize)]
struct CompletePayload {
    job_id: u64,
    published_path: String,
    bytes: u64,
    sha256: String,
    verification: VerificationLevel,
    #[serde(skip_serializing_if = "Option::is_none")]
    digest_algorithm: Option<String>,
    extracted: bool,
}

fn parse_job_ref(raw: &str) -> Result<u64> {
    let digits = raw.strip_prefix("job:").unwrap_or(raw);
    digits
        .parse::<u64>()
        .ok()
        .filter(|&v| v > 0)
        .ok_or(Error::Usage)
}

fn cleanup_partials(root: &Path, job_id: u64, output: &Path) {
    let dir = root.join(job_id.to_string());
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    let mut part = output.as_os_str().to_os_string();
    part.push(".part");
    let part_path = std::path::PathBuf::from(part);
    if part_path.is_file() {
        let _ = std::fs::remove_file(part_path);
    }
}

async fn complete_job(
    root: &Path,
    raw_job: &str,
    source_path: &Path,
    confirmed: bool,
    extract: bool,
    json: bool,
) -> Result {
    let job_id = parse_job_ref(raw_job)?;
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let job = catalog
        .list()
        .await?
        .into_iter()
        .find(|j| j.id == JobId(job_id))
        .ok_or_else(|| std::io::Error::other(format!("unknown job {job_id}")))?;
    if job.state == State::Completed {
        return Err(Error::Conflict("job is already completed"));
    }
    if job.state == State::Running {
        return Err(Error::QueueBusy);
    }
    if job.state == State::Cancelled {
        return Err(Error::Conflict(
            "cancelled job cannot be manually completed",
        ));
    }

    let store = attention::load(root)?;
    let att = store.find(&Subject::Job(job_id).attention_id()).cloned();
    let expected_size = att.as_ref().and_then(|a| a.expected_size);
    let trusted_digest = job
        .digest
        .as_ref()
        .and_then(|d| TrustedDigest::from_hex(&d.to_string()))
        .or_else(|| {
            att.as_ref()
                .and_then(|a| a.expected_sha256.as_deref())
                .and_then(TrustedDigest::from_hex)
        })
        .or_else(|| {
            att.as_ref()
                .and_then(|a| a.expected_md5.as_deref())
                .and_then(TrustedDigest::from_hex)
        });

    let outcome = manual_import::import_file(&ImportRequest {
        source: source_path,
        destination: &job.output,
        expected_size,
        trusted_digest,
        confirmed,
    })?;

    if job.state != State::Queued {
        catalog.transition(job.id, job.state, State::Queued).await?;
    }
    catalog
        .transition(job.id, State::Queued, State::Running)
        .await?;
    catalog
        .transition(job.id, State::Running, State::Completed)
        .await?;

    cleanup_partials(root, job_id, &job.output);
    let _ = crate::existing::clear(root, job.id);
    let _ = Waits::update(root, |list| list.clear_job(job_id));
    let root_owned = root.to_path_buf();
    let job_owned = job.clone();
    let _ = tokio::task::spawn_blocking(move || {
        crate::insights::record_finished(&root_owned, &job_owned, State::Completed);
    })
    .await;

    let completed_ms = now_ms();
    let published_name = outcome
        .published_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_owned();
    let record = ManualImportRecord {
        verification: outcome.verification,
        bytes: outcome.bytes,
        digest_algorithm: outcome.digest_algorithm.clone(),
        published_name,
        completed_ms,
    };
    let _ = attention::mark_manually_completed(root, job_id, record, completed_ms)?;

    let should_extract = extract
        || crate::collection::extraction_pref(root, job_id)
            .await
            .unwrap_or(false);
    if should_extract {
        let package = package_name_for_job(root, job.id).await;
        crate::extraction::completed(root, &outcome.published_path, &package, &job.url);
    }
    print_complete_outcome(job_id, &outcome, should_extract, json)
}

async fn package_name_for_job(root: &Path, job_id: JobId) -> String {
    let Ok(packages) = Packages::open(&root.join("packages.db")).await else {
        return String::new();
    };
    let Ok(bindings) = packages.assignments().await else {
        return String::new();
    };
    bindings
        .get(&job_id)
        .map_or_else(String::new, |pkg| pkg.name.clone())
}

fn print_complete_outcome(
    job_id: u64,
    outcome: &manual_import::ImportOutcome,
    extracted: bool,
    json: bool,
) -> Result {
    if json {
        let payload = CompletePayload {
            job_id,
            published_path: outcome.published_path.display().to_string(),
            bytes: outcome.bytes,
            sha256: outcome.sha256.clone(),
            verification: outcome.verification,
            digest_algorithm: outcome.digest_algorithm.clone(),
            extracted,
        };
        println!(
            "{}",
            serde_json::to_string(&payload).map_err(|e| std::io::Error::other(e.to_string()))?
        );
    } else {
        let status = match outcome.verification {
            VerificationLevel::DigestVerified => "verified",
            VerificationLevel::ManuallyConfirmed => "manually_confirmed",
        };
        println!(
            "{} Completed {} {} {}",
            job_id,
            status,
            outcome.bytes,
            outcome.published_path.display()
        );
    }
    Ok(())
}

pub async fn run(root: &Path, args: &[OsString]) -> Result {
    let mut json = false;
    let mut include_resolved = false;
    let mut confirmed = false;
    let mut extract = false;
    let mut scope = ScopeFilter::All;
    let mut positional: Vec<&OsString> = Vec::new();
    let mut i = 0_usize;
    while i < args.len() {
        let raw = args.get(i).ok_or(Error::Usage)?;
        match raw.to_str() {
            Some("--json") => json = true,
            Some("--include-resolved") => include_resolved = true,
            Some("--confirm") => confirmed = true,
            Some("--extract") => extract = true,
            Some("--scope") => {
                i += 1;
                scope = parse_scope(parse_text(args.get(i))?)?;
            }
            _ => positional.push(raw),
        }
        i += 1;
    }

    let cmd = positional.first().and_then(|s| s.to_str());
    match (cmd, positional.len()) {
        (None | Some("list"), 0 | 1) => {
            let store = attention::list(root, now_ms())?;
            print_list(&store, scope, include_resolved, json)
        }
        (Some("expire"), 1) => {
            let count = attention::expire(root, now_ms())?;
            if json {
                println!("{{\"expired\":{count}}}");
            } else {
                println!("expired {count}");
            }
            Ok(())
        }
        (Some("review"), 2) => {
            apply_decision(
                root,
                parse_text(positional.get(1).copied())?,
                Decision::Review,
                json,
            )
            .await
        }
        (Some("skip"), 2) => {
            apply_decision(
                root,
                parse_text(positional.get(1).copied())?,
                Decision::Skip,
                json,
            )
            .await
        }
        (Some("cancel"), 2) => {
            apply_decision(
                root,
                parse_text(positional.get(1).copied())?,
                Decision::Cancel,
                json,
            )
            .await
        }
        (Some("retry"), 2) => {
            apply_decision(
                root,
                parse_text(positional.get(1).copied())?,
                Decision::Retry,
                json,
            )
            .await
        }
        (Some("open-url"), 2) => {
            apply_decision(
                root,
                parse_text(positional.get(1).copied())?,
                Decision::OpenBrowser,
                json,
            )
            .await
        }
        (Some("complete"), 3) => {
            let job = parse_text(positional.get(1).copied())?;
            let path = Path::new(positional[2]);
            complete_job(root, job, path, confirmed, extract, json).await
        }
        _ => Err(Error::Usage),
    }
}

pub fn should_defer_attention(error: &Error) -> bool {
    diagnostics::detection(error).is_some_and(|d| d.kind.needs_attention())
}

pub fn detection_from_restriction(restriction: providers::Restriction, detail: &str) -> Detection {
    let kind = providers::DetectionKind::from_restriction(restriction);
    Detection::new(kind, detail)
}
