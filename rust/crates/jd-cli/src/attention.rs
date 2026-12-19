use crate::{Error, diagnostics};
use jd_download::{
    attention::{
        self, AttentionItem, AttentionStore, AttentionSummary, Decision, NewAttention, Subject,
        WorkflowState, now_ms,
    },
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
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

pub async fn run(root: &Path, args: &[OsString]) -> Result {
    let mut json = false;
    let mut include_resolved = false;
    let mut scope = ScopeFilter::All;
    let mut positional: Vec<&str> = Vec::new();
    let mut i = 0_usize;
    while i < args.len() {
        let token = parse_text(args.get(i))?;
        match token {
            "--json" => json = true,
            "--include-resolved" => include_resolved = true,
            "--scope" => {
                i += 1;
                scope = parse_scope(parse_text(args.get(i))?)?;
            }
            other => positional.push(other),
        }
        i += 1;
    }

    match positional.as_slice() {
        [] | ["list"] => {
            let store = attention::list(root, now_ms())?;
            print_list(&store, scope, include_resolved, json)
        }
        ["expire"] => {
            let count = attention::expire(root, now_ms())?;
            if json {
                println!("{{\"expired\":{count}}}");
            } else {
                println!("expired {count}");
            }
            Ok(())
        }
        ["review", id] => apply_decision(root, id, Decision::Review, json).await,
        ["skip", id] => apply_decision(root, id, Decision::Skip, json).await,
        ["cancel", id] => apply_decision(root, id, Decision::Cancel, json).await,
        ["retry", id] => apply_decision(root, id, Decision::Retry, json).await,
        ["open-url", id] => apply_decision(root, id, Decision::OpenBrowser, json).await,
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
