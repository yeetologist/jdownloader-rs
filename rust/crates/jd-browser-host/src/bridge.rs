use crate::{
    protocol::{
        AttentionEntry, AttentionReport, Capabilities, Capability, ControlAction, ControlOutcome,
        ErrorCode, GrabbedLink, Intent, ItemRejection, JobSummary, MAX_ITEMS_PER_REQUEST,
        NavigationTarget, PROTOCOL_VERSION, RequestEnvelope, RequestOp, ResponseEnvelope,
        ResponsePayload, StatusReport, SubmitOutcome, SubmittedLink, Target, TransferHandoff,
    },
    validate,
};
use std::{
    collections::{HashSet, VecDeque},
    ffi::OsString,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Mutex, PoisonError},
};

const DEFAULT_MAX_OUTPUT_BYTES: usize = 512 * 1024;
const MAX_SEEN_IDS: usize = 4096;
const MEDIA_STAGED_NOTICE: &str = "Staged in LinkGrabber; analyze it in the desktop Media grabber or send it to the queue as media.";

#[derive(Debug, Clone)]
pub struct BridgeConfig {
    pub cli_path: PathBuf,
    pub state_dir: PathBuf,
    pub max_output_bytes: usize,
}

impl BridgeConfig {
    #[must_use]
    pub fn new(cli_path: PathBuf, state_dir: PathBuf) -> Self {
        Self {
            cli_path,
            state_dir,
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
        }
    }
}

#[derive(Debug)]
struct CliResult {
    success: bool,
    stdout: String,
    stderr: String,
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("jd-cli binary is unavailable: {0}")]
    Unavailable(String),
    #[error("failed to communicate with jd-cli: {0}")]
    Io(#[from] io::Error),
}

#[derive(Default)]
struct ReplayGuard {
    seen: HashSet<String>,
    order: VecDeque<String>,
}

impl ReplayGuard {
    fn check_and_record(&mut self, id: &str) -> bool {
        if self.seen.contains(id) {
            return false;
        }
        if self.order.len() >= MAX_SEEN_IDS
            && let Some(oldest) = self.order.pop_front()
        {
            self.seen.remove(&oldest);
        }
        self.seen.insert(id.to_owned());
        self.order.push_back(id.to_owned());
        true
    }
}

pub struct Bridge {
    config: BridgeConfig,
    replay: Mutex<ReplayGuard>,
}

impl Bridge {
    #[must_use]
    pub fn new(config: BridgeConfig) -> Self {
        Self {
            config,
            replay: Mutex::new(ReplayGuard::default()),
        }
    }

    #[must_use]
    pub fn capabilities() -> Capabilities {
        Capabilities {
            supported: vec![
                Capability::Linkgrabber,
                Capability::DirectQueue,
                Capability::DaemonControl,
                Capability::JobControl,
                Capability::TransferHandoff,
                Capability::MediaPipeline,
                Capability::AttentionWorkflow,
            ],
            unavailable: Vec::new(),
        }
    }

    #[must_use]
    pub fn handle(&self, request: RequestEnvelope) -> ResponseEnvelope {
        if let Err(error) = validate::request_id(&request.id) {
            return ResponseEnvelope::err(
                String::new(),
                ErrorCode::InvalidRequest,
                error.to_string(),
            );
        }
        if !self
            .replay
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .check_and_record(&request.id)
        {
            return ResponseEnvelope::err(
                request.id,
                ErrorCode::ReplayDetected,
                "duplicate request id rejected",
            );
        }
        if request.version != PROTOCOL_VERSION {
            return ResponseEnvelope::err(
                request.id,
                ErrorCode::UnsupportedVersion,
                format!("unsupported protocol version {}", request.version),
            );
        }
        match request.request {
            RequestOp::Ping => ResponseEnvelope::ok(
                request.id,
                ResponsePayload::Pong {
                    host_version: env!("CARGO_PKG_VERSION").to_owned(),
                    capabilities: Self::capabilities(),
                },
            ),
            RequestOp::Status => self.handle_status(request.id),
            RequestOp::SubmitLinks {
                items,
                intent,
                target,
                package,
                page_url,
                handoff,
                attention_id,
                job_id,
            } => {
                if let Some(att_id) = attention_id.as_deref() {
                    if let Err(err) = validate::attention_binding(att_id, job_id) {
                        let code = match err {
                            validate::ValidationError::CrossJobBinding => {
                                ErrorCode::CrossJobMismatch
                            }
                            _ => ErrorCode::InvalidRequest,
                        };
                        return ResponseEnvelope::err(request.id, code, err.to_string());
                    }
                } else if job_id.is_some() {
                    return ResponseEnvelope::err(
                        request.id,
                        ErrorCode::CrossJobMismatch,
                        "job_id requires a matching attention_id",
                    );
                }
                self.handle_submit(
                    request.id,
                    &Submission {
                        items: &items,
                        intent,
                        target,
                        package: package.as_deref(),
                        page_url: page_url.as_deref(),
                        handoff: handoff.as_ref(),
                    },
                )
            }
            RequestOp::Control { command } => self.handle_control(request.id, command),
            RequestOp::AttentionList => self.handle_attention_list(request.id),
            RequestOp::AttentionNavigate {
                attention_id,
                job_id,
                confirmed,
            } => self.handle_attention_navigate(request.id, &attention_id, job_id, confirmed),
            RequestOp::AttentionRetry {
                attention_id,
                job_id,
                confirmed,
            } => self.handle_attention_retry(request.id, &attention_id, job_id, confirmed),
        }
    }

    fn handle_attention_list(&self, id: String) -> ResponseEnvelope {
        let out = match self.run_cli(
            &[OsString::from("attention"), OsString::from("--json")],
            None,
        ) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        if !out.success {
            return ResponseEnvelope::err(id, ErrorCode::CommandFailed, first_error(&[&out]));
        }
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&out.stdout) else {
            return ResponseEnvelope::err(
                id,
                ErrorCode::CommandFailed,
                "invalid attention JSON from jd-cli",
            );
        };
        let pending =
            usize::try_from(parsed["summary"]["pending"].as_u64().unwrap_or(0)).unwrap_or(0);
        let downloads =
            usize::try_from(parsed["summary"]["downloads"].as_u64().unwrap_or(0)).unwrap_or(0);
        let links = usize::try_from(parsed["summary"]["links"].as_u64().unwrap_or(0)).unwrap_or(0);
        let mut items = Vec::new();
        if let Some(arr) = parsed["items"].as_array() {
            for row in arr {
                let Some(entry_id) = row["id"].as_str() else {
                    continue;
                };
                let Some(raw_url) = row["source_url"].as_str() else {
                    continue;
                };
                let Ok(valid_url) = validate::http_url(raw_url) else {
                    continue;
                };
                let job_id = entry_id
                    .strip_prefix("job:")
                    .and_then(|s| s.parse::<u64>().ok());
                items.push(AttentionEntry {
                    id: entry_id.to_owned(),
                    job_id,
                    provider: row["provider"].as_str().unwrap_or("unknown").to_owned(),
                    source_url: valid_url.into(),
                    detection: row["detection"].as_str().unwrap_or("unknown").to_owned(),
                    workflow: row["workflow"].as_str().unwrap_or("pending").to_owned(),
                    reason: row["reason"].as_str().unwrap_or("").to_owned(),
                    limitation: row["limitation"].as_str().map(str::to_owned),
                    retry_after_ms: row["retry_after_ms"].as_u64(),
                });
            }
        }
        ResponseEnvelope::ok(
            id,
            ResponsePayload::Attention(AttentionReport {
                pending,
                downloads,
                links,
                items,
            }),
        )
    }

    fn handle_attention_navigate(
        &self,
        id: String,
        attention_id: &str,
        job_id: Option<u64>,
        confirmed: bool,
    ) -> ResponseEnvelope {
        if !confirmed {
            return ResponseEnvelope::err(
                id,
                ErrorCode::HandoffUnconfirmed,
                "explicit user confirmation is required before opening a provider page",
            );
        }
        let bound_job = match validate::attention_binding(attention_id, job_id) {
            Ok(bound) => bound,
            Err(validate::ValidationError::CrossJobBinding) => {
                return ResponseEnvelope::err(
                    id,
                    ErrorCode::CrossJobMismatch,
                    "job_id does not match attention_id",
                );
            }
            Err(err) => {
                return ResponseEnvelope::err(id, ErrorCode::InvalidRequest, err.to_string());
            }
        };
        let out = match self.run_cli(
            &[
                OsString::from("attention"),
                OsString::from("open-url"),
                OsString::from(attention_id),
                OsString::from("--json"),
            ],
            None,
        ) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        if !out.success {
            return ResponseEnvelope::err(id, ErrorCode::CommandFailed, first_error(&[&out]));
        }
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&out.stdout) else {
            return ResponseEnvelope::err(
                id,
                ErrorCode::CommandFailed,
                "invalid open-url JSON from jd-cli",
            );
        };
        let Some(raw_url) = parsed["source_url"].as_str() else {
            return ResponseEnvelope::err(
                id,
                ErrorCode::CommandFailed,
                "attention item missing source_url",
            );
        };
        let Ok(valid_url) = validate::http_url(raw_url) else {
            return ResponseEnvelope::err(
                id,
                ErrorCode::InvalidRequest,
                "provider URL failed HTTP/HTTPS validation",
            );
        };
        ResponseEnvelope::ok(
            id,
            ResponsePayload::Navigation(NavigationTarget {
                attention_id: attention_id.to_owned(),
                job_id: bound_job,
                url: valid_url.into(),
                limitation: parsed["limitation"].as_str().map(str::to_owned),
            }),
        )
    }

    fn handle_attention_retry(
        &self,
        id: String,
        attention_id: &str,
        job_id: Option<u64>,
        confirmed: bool,
    ) -> ResponseEnvelope {
        if !confirmed {
            return ResponseEnvelope::err(
                id,
                ErrorCode::HandoffUnconfirmed,
                "explicit user confirmation is required before retrying a blocked job",
            );
        }
        if let Err(err) = validate::attention_binding(attention_id, job_id) {
            let code = match err {
                validate::ValidationError::CrossJobBinding => ErrorCode::CrossJobMismatch,
                _ => ErrorCode::InvalidRequest,
            };
            return ResponseEnvelope::err(id, code, err.to_string());
        }
        let out = match self.run_cli(
            &[
                OsString::from("attention"),
                OsString::from("retry"),
                OsString::from(attention_id),
            ],
            None,
        ) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        if !out.success {
            return ResponseEnvelope::err(id, ErrorCode::CommandFailed, first_error(&[&out]));
        }
        ResponseEnvelope::ok(
            id,
            ResponsePayload::Controlled(ControlOutcome {
                applied: true,
                message: out.stdout.trim().to_owned(),
            }),
        )
    }

    fn handle_status(&self, id: String) -> ResponseEnvelope {
        let daemon = match self.run_cli(&[OsString::from("daemon-status")], None) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        let status = match self.run_cli(&[OsString::from("status")], None) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        let list = match self.run_cli(&[OsString::from("list")], None) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        let links = match self.run_cli(&[OsString::from("links")], None) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        if !daemon.success || !status.success || !list.success || !links.success {
            let reason = first_error(&[&daemon, &status, &list, &links]);
            return ResponseEnvelope::err(id, ErrorCode::CommandFailed, reason);
        }
        let daemon_state = daemon.stdout.trim().to_owned();
        let report = StatusReport {
            daemon_state: if daemon_state.is_empty() {
                "unknown".to_owned()
            } else {
                daemon_state
            },
            jobs: parse_jobs(&list.stdout),
            grabbed_links: parse_grabbed_links(&links.stdout),
            raw_status: status.stdout.trim().to_owned(),
        };
        ResponseEnvelope::ok(id, ResponsePayload::Status(report))
    }

    fn handle_submit(&self, id: String, submission: &Submission<'_>) -> ResponseEnvelope {
        let Submission {
            items,
            intent,
            target,
            package,
            page_url,
            handoff,
        } = *submission;
        if items.is_empty() || items.len() > MAX_ITEMS_PER_REQUEST {
            return ResponseEnvelope::err(
                id,
                ErrorCode::InvalidRequest,
                format!("items count must be between 1 and {MAX_ITEMS_PER_REQUEST}"),
            );
        }
        if let Some(meta) = handoff {
            if !meta.confirmed {
                return ResponseEnvelope::err(
                    id,
                    ErrorCode::HandoffUnconfirmed,
                    "transfer handoff requires explicit user confirmation before submission",
                );
            }
            if items.len() != 1 {
                return ResponseEnvelope::err(
                    id,
                    ErrorCode::InvalidRequest,
                    "transfer handoff accepts exactly one link",
                );
            }
        }
        let media_dir = match self.media_target(submission) {
            Ok(dir) => dir,
            Err((code, message)) => return ResponseEnvelope::err(id, code, message),
        };
        let clean_package = match package {
            Some(raw) => match validate::cleanup_package_name(raw) {
                Ok(value) => Some(value),
                Err(error) => {
                    return ResponseEnvelope::err(id, ErrorCode::InvalidRequest, error.to_string());
                }
            },
            None => None,
        };
        let clean_page_url = match page_url {
            Some(raw) => match validate::http_url(raw) {
                Ok(parsed) => Some(parsed.to_string()),
                Err(error) => {
                    return ResponseEnvelope::err(id, ErrorCode::InvalidRequest, error.to_string());
                }
            },
            None => None,
        };
        let (valid_items, mut rejected, duplicate_count) = filter_items(items);
        if valid_items.is_empty() {
            return ResponseEnvelope::ok(
                id,
                ResponsePayload::Submitted(SubmitOutcome {
                    accepted: false,
                    accepted_count: 0,
                    duplicate_count,
                    intent,
                    target,
                    package: clean_package,
                    rejected,
                    handoff_download_id: handoff.map(|h| h.browser_download_id),
                    notice: None,
                }),
            );
        }
        let outcome = Outcome {
            id,
            duplicate_count,
            intent,
            package: clean_package,
            handoff,
        };
        match target {
            Target::Linkgrabber => {
                self.submit_linkgrabber(outcome, &valid_items, rejected, clean_page_url.as_deref())
            }
            Target::Queue => {
                self.submit_queue(outcome, &valid_items, &mut rejected, media_dir.as_deref())
            }
        }
    }

    fn submit_linkgrabber(
        &self,
        outcome: Outcome<'_>,
        valid_items: &[ValidatedItem],
        rejected: Vec<ItemRejection>,
        page_url: Option<&str>,
    ) -> ResponseEnvelope {
        let Outcome {
            id,
            duplicate_count,
            intent,
            package,
            handoff,
        } = outcome;
        let mut args = vec![OsString::from("grab"), OsString::from("-")];
        if let Some(base) = page_url {
            args.push(OsString::from("--base"));
            args.push(OsString::from(base));
        }
        let mut stdin_payload = String::new();
        for item in valid_items {
            stdin_payload.push_str(&item.url);
            stdin_payload.push('\n');
        }
        let result = match self.run_cli(&args, Some(stdin_payload.as_bytes())) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        if !result.success {
            let reason = error_text(&result);
            return ResponseEnvelope::err(id, ErrorCode::CommandFailed, reason);
        }
        let collected = parse_collected_count(&result.stdout).unwrap_or(valid_items.len());
        let notice = if intent == Intent::Media {
            Some(MEDIA_STAGED_NOTICE.to_owned())
        } else {
            None
        };
        ResponseEnvelope::ok(
            id,
            ResponsePayload::Submitted(SubmitOutcome {
                accepted: true,
                accepted_count: collected,
                duplicate_count,
                intent,
                target: Target::Linkgrabber,
                package,
                rejected,
                handoff_download_id: handoff.map(|h| h.browser_download_id),
                notice,
            }),
        )
    }

    fn submit_queue(
        &self,
        outcome: Outcome<'_>,
        valid_items: &[ValidatedItem],
        rejected: &mut Vec<ItemRejection>,
        media_dir: Option<&Path>,
    ) -> ResponseEnvelope {
        let Outcome {
            id,
            duplicate_count,
            intent,
            package,
            handoff,
        } = outcome;
        let mut accepted_count = 0_usize;
        for item in valid_items {
            if let Some(dir) = media_dir {
                let mut args = vec![
                    OsString::from("media"),
                    OsString::from("add"),
                    OsString::from(&item.url),
                    OsString::from("--output-dir"),
                    dir.as_os_str().to_owned(),
                ];
                if let Some(pkg) = &package {
                    args.push(OsString::from("--package"));
                    args.push(OsString::from(pkg));
                }
                match self.run_cli(&args, None) {
                    Ok(result) if result.success => accepted_count += 1,
                    Ok(result) => rejected.push(ItemRejection {
                        url: item.url.clone(),
                        reason: error_text(&result),
                    }),
                    Err(error) => return cli_error_response(id, error),
                }
                continue;
            }
            let mut args = vec![OsString::from("add"), OsString::from(&item.url)];
            if let Some(name) = item
                .filename
                .as_deref()
                .or_else(|| handoff.and_then(|h| h.filename.as_deref()))
            {
                match validate::filename(name) {
                    Ok(safe) => {
                        args.push(OsString::from("--output"));
                        args.push(OsString::from(safe));
                    }
                    Err(error) => {
                        rejected.push(ItemRejection {
                            url: item.url.clone(),
                            reason: error.to_string(),
                        });
                        continue;
                    }
                }
            }
            if let Some(pkg) = &package {
                args.push(OsString::from("--package"));
                args.push(OsString::from(pkg));
            }
            let result = match self.run_cli(&args, None) {
                Ok(out) => out,
                Err(error) => return cli_error_response(id, error),
            };
            if result.success {
                accepted_count += 1;
            } else {
                rejected.push(ItemRejection {
                    url: item.url.clone(),
                    reason: error_text(&result),
                });
            }
        }
        let accepted = if handoff.is_some() {
            accepted_count == 1 && rejected.is_empty()
        } else {
            accepted_count > 0
        };
        ResponseEnvelope::ok(
            id,
            ResponsePayload::Submitted(SubmitOutcome {
                accepted,
                accepted_count,
                duplicate_count,
                intent,
                target: Target::Queue,
                package,
                rejected: std::mem::take(rejected),
                handoff_download_id: handoff.map(|h| h.browser_download_id),
                notice: None,
            }),
        )
    }

    fn handle_control(&self, id: String, command: ControlAction) -> ResponseEnvelope {
        let args = match build_control_args(command) {
            Ok(args) => args,
            Err(message) => return ResponseEnvelope::err(id, ErrorCode::InvalidRequest, message),
        };
        let result = match self.run_cli(&args, None) {
            Ok(out) => out,
            Err(error) => return cli_error_response(id, error),
        };
        if !result.success {
            return ResponseEnvelope::err(id, ErrorCode::CommandFailed, error_text(&result));
        }
        let message = result.stdout.trim().to_owned();
        ResponseEnvelope::ok(
            id,
            ResponsePayload::Controlled(ControlOutcome {
                applied: true,
                message: if message.is_empty() {
                    "ok".to_owned()
                } else {
                    message
                },
            }),
        )
    }

    fn media_target(
        &self,
        submission: &Submission<'_>,
    ) -> Result<Option<PathBuf>, (ErrorCode, &'static str)> {
        if submission.intent != Intent::Media || submission.target != Target::Queue {
            return Ok(None);
        }
        if submission.handoff.is_some() {
            return Err((
                ErrorCode::InvalidRequest,
                "transfer handoff is only available for direct downloads",
            ));
        }
        self.media_directory().map(Some).ok_or((
            ErrorCode::CapabilityUnavailable,
            "set a default download directory in the desktop Settings before queueing media",
        ))
    }

    fn media_directory(&self) -> Option<PathBuf> {
        let path = self.config.state_dir.join("desktop-settings.json");
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() > 64 * 1024 {
            return None;
        }
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let dir = PathBuf::from(value.get("directory")?.as_str()?);
        (dir.is_absolute() && dir.is_dir()).then_some(dir)
    }

    fn run_cli(&self, args: &[OsString], stdin_data: Option<&[u8]>) -> Result<CliResult, CliError> {
        validate::cli_binary(&self.config.cli_path)
            .map_err(|error| CliError::Unavailable(error.to_string()))?;
        let mut cmd = Command::new(&self.config.cli_path);
        cmd.arg("--state").arg(&self.config.state_dir);
        cmd.args(args);
        cmd.stdin(if stdin_data.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|error| CliError::Unavailable(error.to_string()))?;
        if let Some(bytes) = stdin_data
            && let Some(mut stdin) = child.stdin.take()
        {
            stdin.write_all(bytes)?;
            stdin.flush()?;
        }
        let stdout = match child.stdout.take() {
            Some(stream) => read_bounded(stream, self.config.max_output_bytes)?,
            None => String::new(),
        };
        let stderr = match child.stderr.take() {
            Some(stream) => read_bounded(stream, self.config.max_output_bytes)?,
            None => String::new(),
        };
        let status = child.wait()?;
        Ok(CliResult {
            success: status.success(),
            stdout,
            stderr,
        })
    }
}

struct ValidatedItem {
    url: String,
    filename: Option<String>,
}

fn filter_items(items: &[SubmittedLink]) -> (Vec<ValidatedItem>, Vec<ItemRejection>, usize) {
    let mut valid = Vec::new();
    let mut rejected = Vec::new();
    let mut seen = HashSet::new();
    let mut duplicates = 0_usize;
    for item in items {
        let parsed = match validate::http_url(&item.url) {
            Ok(url) => url.to_string(),
            Err(error) => {
                rejected.push(ItemRejection {
                    url: item.url.clone(),
                    reason: error.to_string(),
                });
                continue;
            }
        };
        if let Some(desc) = item.description.as_deref()
            && let Err(error) = validate::description(desc)
        {
            rejected.push(ItemRejection {
                url: item.url.clone(),
                reason: error.to_string(),
            });
            continue;
        }
        let filename = match item.filename.as_deref() {
            Some(raw) => match validate::filename(raw) {
                Ok(safe) => Some(safe),
                Err(error) => {
                    rejected.push(ItemRejection {
                        url: item.url.clone(),
                        reason: error.to_string(),
                    });
                    continue;
                }
            },
            None => None,
        };
        if !seen.insert(parsed.clone()) {
            duplicates += 1;
            continue;
        }
        valid.push(ValidatedItem {
            url: parsed,
            filename,
        });
    }
    (valid, rejected, duplicates)
}

fn build_control_args(command: ControlAction) -> Result<Vec<OsString>, String> {
    match command {
        ControlAction::Pause { job_id } => {
            if job_id == 0 {
                return Err("job_id must be positive".to_owned());
            }
            Ok(vec![
                OsString::from("pause"),
                OsString::from(job_id.to_string()),
            ])
        }
        ControlAction::Resume { job_id } => {
            if job_id == 0 {
                return Err("job_id must be positive".to_owned());
            }
            Ok(vec![
                OsString::from("resume"),
                OsString::from(job_id.to_string()),
            ])
        }
        ControlAction::Cancel { job_id } => {
            if job_id == 0 {
                return Err("job_id must be positive".to_owned());
            }
            Ok(vec![
                OsString::from("cancel"),
                OsString::from(job_id.to_string()),
            ])
        }
        ControlAction::DaemonStop => Ok(vec![OsString::from("daemon-stop")]),
        ControlAction::PromoteLinks { selection, package } => {
            let safe_sel = validate::selection(&selection).map_err(|e| e.to_string())?;
            let mut args = vec![OsString::from("add-links"), OsString::from(safe_sel)];
            if let Some(raw_pkg) = package {
                let safe_pkg =
                    validate::cleanup_package_name(&raw_pkg).map_err(|e| e.to_string())?;
                args.push(OsString::from("--package"));
                args.push(OsString::from(safe_pkg));
            }
            Ok(args)
        }
        ControlAction::RemoveLinks { selection } => {
            let safe_sel = validate::selection(&selection).map_err(|e| e.to_string())?;
            Ok(vec![
                OsString::from("remove-links"),
                OsString::from(safe_sel),
            ])
        }
    }
}

fn read_bounded<R: Read>(reader: R, limit: usize) -> io::Result<String> {
    let mut bytes = Vec::new();
    let max_u64 = u64::try_from(limit).unwrap_or(u64::MAX);
    reader.take(max_u64).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_jobs(stdout: &str) -> Vec<JobSummary> {
    let mut jobs = Vec::new();
    for line in stdout.lines() {
        let mut parts = line.splitn(3, ' ');
        let Some(id_str) = parts.next() else {
            continue;
        };
        let Some(state) = parts.next() else {
            continue;
        };
        let Some(output) = parts.next() else {
            continue;
        };
        if let Ok(id) = id_str.parse::<u64>() {
            jobs.push(JobSummary {
                id,
                state: state.to_owned(),
                output: output.to_owned(),
            });
        }
    }
    jobs
}

fn parse_grabbed_links(stdout: &str) -> Vec<GrabbedLink> {
    let mut items = Vec::new();
    for line in stdout.lines() {
        let Some((id_str, url)) = line.split_once(' ') else {
            continue;
        };
        if let Ok(id) = id_str.parse::<u64>() {
            items.push(GrabbedLink {
                id,
                url: url.to_owned(),
            });
        }
    }
    items
}

fn parse_collected_count(stdout: &str) -> Option<usize> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Collected ")
            && let Some(num) = rest.split_whitespace().next()
            && let Ok(count) = num.parse::<usize>()
        {
            return Some(count);
        }
    }
    None
}

fn error_text(result: &CliResult) -> String {
    let stderr = result.stderr.trim();
    if !stderr.is_empty() {
        return stderr.to_owned();
    }
    let stdout = result.stdout.trim();
    if !stdout.is_empty() {
        return stdout.to_owned();
    }
    "jd-cli command failed".to_owned()
}

fn first_error(results: &[&CliResult]) -> String {
    for result in results {
        if !result.success {
            return error_text(result);
        }
    }
    "jd-cli command failed".to_owned()
}

fn cli_error_response(id: String, error: CliError) -> ResponseEnvelope {
    match error {
        CliError::Unavailable(message) => {
            ResponseEnvelope::err(id, ErrorCode::HostUnavailable, message)
        }
        CliError::Io(io_err) => {
            ResponseEnvelope::err(id, ErrorCode::CommandFailed, io_err.to_string())
        }
    }
}

#[derive(Clone, Copy)]
struct Submission<'a> {
    items: &'a [SubmittedLink],
    intent: Intent,
    target: Target,
    package: Option<&'a str>,
    page_url: Option<&'a str>,
    handoff: Option<&'a TransferHandoff>,
}

struct Outcome<'a> {
    id: String,
    duplicate_count: usize,
    intent: Intent,
    package: Option<String>,
    handoff: Option<&'a TransferHandoff>,
}
