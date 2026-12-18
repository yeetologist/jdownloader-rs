use crate::{Error, commands, transfer};
use http::StatusCode;
use jd_download::{
    catalog::{Job, State},
    checkpoint::JobId,
    mirrors::{
        CandidateState, FailureKind, Group, GroupId, HashKind, MirrorHash, MirrorStore,
        Registration, SourceIdentity, now_epoch_secs, verify_published_output,
    },
    signals::{self, Signal},
};
use jd_form::cancel::CancelToken;
use serde::Serialize;
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

pub struct AddArgs {
    pub url: String,
    pub output: PathBuf,
    pub hash: Option<MirrorHash>,
    pub verified_size: Option<u64>,
    pub provider_mirror_id: Option<String>,
    pub package: Option<String>,
    pub priority: i32,
    pub manual_group: Option<GroupId>,
}

pub enum MirrorCommand {
    Add(AddArgs),
    List { json: bool },
    Show { group: GroupId, json: bool },
    Group { group: GroupId, job: JobId },
    Ungroup { job: JobId, output: PathBuf },
    Prefer { group: GroupId, job: JobId },
    Priority { job: JobId, priority: i32 },
    Control { job: JobId, state: CandidateState },
    History { group: Option<GroupId>, json: bool },
}

pub fn parse(args: &mut impl Iterator<Item = OsString>) -> Result<MirrorCommand, commands::Error> {
    let sub = next_str(args)?;
    match sub.as_str() {
        "add" => parse_add(args),
        "list" => Ok(MirrorCommand::List {
            json: parse_json_flag(args)?,
        }),
        "show" => Ok(MirrorCommand::Show {
            group: GroupId(parse_u64(args)?),
            json: parse_json_flag(args)?,
        }),
        "group" => Ok(MirrorCommand::Group {
            group: GroupId(parse_u64(args)?),
            job: JobId(parse_u64(args)?),
        }),
        "ungroup" => parse_ungroup(args),
        "prefer" => Ok(MirrorCommand::Prefer {
            group: GroupId(parse_u64(args)?),
            job: JobId(parse_u64(args)?),
        }),
        "priority" => Ok(MirrorCommand::Priority {
            job: JobId(parse_u64(args)?),
            priority: next_str(args)?
                .parse()
                .map_err(|_| commands::Error::Usage)?,
        }),
        "pause" => Ok(MirrorCommand::Control {
            job: JobId(parse_u64(args)?),
            state: CandidateState::Paused,
        }),
        "resume" => Ok(MirrorCommand::Control {
            job: JobId(parse_u64(args)?),
            state: CandidateState::Queued,
        }),
        "cancel" => Ok(MirrorCommand::Control {
            job: JobId(parse_u64(args)?),
            state: CandidateState::Cancelled,
        }),
        "history" => {
            let mut group = None;
            let mut json = false;
            for raw in args {
                let s = raw.into_string().map_err(|_| commands::Error::Usage)?;
                if s == "--json" {
                    json = true;
                } else if group.is_none() {
                    let id = s.parse::<u64>().map_err(|_| commands::Error::Id)?;
                    if id == 0 {
                        return Err(commands::Error::Id);
                    }
                    group = Some(GroupId(id));
                } else {
                    return Err(commands::Error::Usage);
                }
            }
            Ok(MirrorCommand::History { group, json })
        }
        _ => Err(commands::Error::Usage),
    }
}

fn parse_add(args: &mut impl Iterator<Item = OsString>) -> Result<MirrorCommand, commands::Error> {
    let url = next_str(args)?;
    let mut output = None;
    let mut hash = None;
    let mut verified_size = None;
    let mut provider_mirror_id = None;
    let mut package = None;
    let mut priority = 0i32;
    let mut manual_group = None;
    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--output") if output.is_none() => {
                output = Some(PathBuf::from(args.next().ok_or(commands::Error::Usage)?));
            }
            Some("--sha256") if hash.is_none() => {
                let raw = next_str(args)?;
                hash = Some(
                    MirrorHash::new(HashKind::Sha256, &raw).map_err(|_| commands::Error::Digest)?,
                );
            }
            Some("--hash") if hash.is_none() => {
                let raw = next_str(args)?;
                hash = Some(MirrorHash::parse_tagged(&raw).map_err(|_| commands::Error::Digest)?);
            }
            Some("--size") if verified_size.is_none() => {
                verified_size = Some(
                    next_str(args)?
                        .parse()
                        .map_err(|_| commands::Error::Usage)?,
                );
            }
            Some("--mirror-id") if provider_mirror_id.is_none() => {
                provider_mirror_id = Some(next_str(args)?);
            }
            Some("--package") if package.is_none() => {
                package = Some(next_str(args)?);
            }
            Some("--priority") => {
                priority = next_str(args)?
                    .parse()
                    .map_err(|_| commands::Error::Usage)?;
            }
            Some("--manual-group") if manual_group.is_none() => {
                manual_group = Some(GroupId(parse_u64(args)?));
            }
            _ => return Err(commands::Error::Usage),
        }
    }
    let output = output.ok_or(commands::Error::Usage)?;
    Ok(MirrorCommand::Add(AddArgs {
        url,
        output,
        hash,
        verified_size,
        provider_mirror_id,
        package,
        priority,
        manual_group,
    }))
}

fn parse_ungroup(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<MirrorCommand, commands::Error> {
    let job = JobId(parse_u64(args)?);
    if args.next().and_then(|s| s.into_string().ok()).as_deref() != Some("--output") {
        return Err(commands::Error::Usage);
    }
    let output = PathBuf::from(args.next().ok_or(commands::Error::Usage)?);
    Ok(MirrorCommand::Ungroup { job, output })
}

fn parse_json_flag(args: &mut impl Iterator<Item = OsString>) -> Result<bool, commands::Error> {
    match args.next() {
        None => Ok(false),
        Some(flag) if flag.to_str() == Some("--json") => Ok(true),
        Some(_) => Err(commands::Error::Usage),
    }
}

fn next_str(args: &mut impl Iterator<Item = OsString>) -> Result<String, commands::Error> {
    args.next()
        .and_then(|s| s.into_string().ok())
        .ok_or(commands::Error::Usage)
}

fn parse_u64(args: &mut impl Iterator<Item = OsString>) -> Result<u64, commands::Error> {
    let id = next_str(args)?
        .parse::<u64>()
        .map_err(|_| commands::Error::Id)?;
    if id == 0 {
        return Err(commands::Error::Id);
    }
    Ok(id)
}

async fn execute_add(store: &MirrorStore, now: u64, args: AddArgs) -> Result<(), Error> {
    let abs = absolutize(&args.output)?;
    let filename = abs
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::Path)?
        .to_owned();
    let (group_id, job_id) = store
        .register(
            &Registration {
                job: None,
                target_output: abs.clone(),
                source: SourceIdentity {
                    url: args.url,
                    package: args.package,
                    filename,
                    verified_size: args.verified_size,
                    unverified_size: None,
                    hash: args.hash,
                    provider_mirror_id: args.provider_mirror_id,
                    provider_flagged: false,
                },
                user_priority: args.priority,
                manual_group: args.manual_group,
            },
            now,
        )
        .await?;
    println!(
        "group={} job={} output={}",
        group_id.0,
        job_id.0,
        abs.display()
    );
    Ok(())
}

pub async fn execute(root: &Path, command: MirrorCommand) -> Result<(), Error> {
    let store = MirrorStore::open(&root.join("mirrors.db")).await?;
    let now = now_epoch_secs();
    match command {
        MirrorCommand::Add(args) => {
            execute_add(&store, now, args).await?;
        }
        MirrorCommand::List { json } => {
            let groups = store.list_groups().await?;
            if json {
                let views: Vec<GroupView> = groups.iter().map(GroupView::from_group).collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&views).map_err(|_| Error::Path)?
                );
            } else {
                for g in &groups {
                    print_group_summary(g);
                }
            }
        }
        MirrorCommand::Show { group, json } => {
            let g = store
                .group(group)
                .await?
                .ok_or(jd_download::mirrors::Error::GroupNotFound)?;
            if json {
                let view = GroupView::from_group(&g);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&view).map_err(|_| Error::Path)?
                );
            } else {
                print_group_detail(&g);
            }
        }
        MirrorCommand::Group { group, job } => {
            store.group_manual(group, job, now).await?;
            println!("grouped job={} into group={}", job.0, group.0);
        }
        MirrorCommand::Ungroup { job, output } => {
            let abs = absolutize(&output)?;
            let new_group = store.ungroup(job, &abs, now).await?;
            println!(
                "ungrouped job={} into group={} output={}",
                job.0,
                new_group.0,
                abs.display()
            );
        }
        MirrorCommand::Prefer { group, job } => {
            store.set_preferred(group, job, now).await?;
            println!("preferred group={} job={}", group.0, job.0);
        }
        MirrorCommand::Priority { job, priority } => {
            store.set_priority(job, priority, now).await?;
            println!("priority job={} value={priority}", job.0);
        }
        MirrorCommand::Control { job, state } => {
            let label = state.label();
            store.set_member_control(job, state, now).await?;
            println!("job={} state={label}", job.0);
        }
        MirrorCommand::History { group, json } => {
            print_history(&store, group, json).await?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct HistoryItem {
    sequence: u64,
    group_id: u64,
    job_id: u64,
    event: String,
    detail: Option<String>,
    recorded_at: u64,
}

async fn print_history(
    store: &MirrorStore,
    group: Option<GroupId>,
    json: bool,
) -> Result<(), Error> {
    let entries = store.history(group).await?;
    if json {
        let view: Vec<HistoryItem> = entries
            .into_iter()
            .map(|e| HistoryItem {
                sequence: e.sequence,
                group_id: e.group.0,
                job_id: e.job.0,
                event: e.event,
                detail: e.detail,
                recorded_at: e.recorded_at,
            })
            .collect();
        let text = serde_json::to_string_pretty(&view)
            .map_err(|err| Error::from(std::io::Error::other(err.to_string())))?;
        println!("{text}");
    } else {
        for entry in entries {
            let detail = entry.detail.as_deref().unwrap_or("-");
            println!(
                "{} group={} job={} event={} detail={detail}",
                entry.sequence, entry.group.0, entry.job.0, entry.event
            );
        }
    }
    Ok(())
}

pub async fn run_groups(root: &Path, runtime: &transfer::Runtime) -> Result<(), Error> {
    let store = MirrorStore::open(&root.join("mirrors.db")).await?;
    let report = store
        .recover_after_restart(now_epoch_secs(), verify_published_output)
        .await?;
    for (group_id, job_id) in report.completed_groups {
        println!(
            "mirror group={} job={} RecoveredCompleted",
            group_id.0, job_id.0
        );
    }
    let mut failed = false;
    let groups = store.list_groups().await?;
    for group in groups {
        if group.winner.is_some() {
            continue;
        }
        if !run_single_group(root, &store, group.id, runtime).await? {
            failed = true;
        }
    }
    if failed {
        return Err(Error::Failed);
    }
    Ok(())
}

async fn run_single_group(
    root: &Path,
    store: &MirrorStore,
    group_id: GroupId,
    runtime: &transfer::Runtime,
) -> Result<bool, Error> {
    let Some(initial) = store.group(group_id).await? else {
        return Ok(true);
    };
    let had_runnable = initial
        .members
        .iter()
        .any(|m| !m.provider_flagged && m.state.is_eligible_at(now_epoch_secs()));
    if !had_runnable {
        return Ok(initial.winner.is_some()
            || initial
                .members
                .iter()
                .all(|m| matches!(m.state, CandidateState::Paused | CandidateState::Cancelled)));
    }
    while let Some(member) = store
        .claim_next_for_group(group_id, now_epoch_secs())
        .await?
    {
        let group = store
            .group(group_id)
            .await?
            .ok_or(jd_download::mirrors::Error::GroupNotFound)?;
        let dir = root.join(format!("mirror-{}", member.job.0));
        fs::create_dir_all(&dir)?;
        let digest = group
            .hash
            .as_ref()
            .or(member.hash.as_ref())
            .and_then(MirrorHash::to_sha256);
        let job = Job {
            id: member.job,
            url: member.url.clone(),
            output: group.target_output.clone(),
            digest,
            state: State::Running,
        };
        let token = CancelToken::default();
        let outcome =
            std::thread::scope(|scope| scope.spawn(|| runtime.execute(&job, &dir, &token)).join())
                .unwrap_or(Err(Error::Parallel(
                    jd_download::parallel::Error::WorkerPanicked,
                )));
        let now = now_epoch_secs();
        match outcome {
            Ok(()) => {
                if let Some(expected_size) = group.verified_size.or(member.verified_size)
                    && fs::metadata(&group.target_output).is_ok_and(|m| m.len() != expected_size)
                {
                    let _ = fs::remove_file(&group.target_output);
                    store
                        .fail_active(
                            member.job,
                            &FailureKind::IntegrityMismatch {
                                reason: "published size differs from verified size".to_owned(),
                            },
                            now,
                        )
                        .await?;
                    continue;
                }
                let siblings = store.complete_active(member.job, now).await?;
                let _ = jd_download::segments::cleanup(&dir);
                println!(
                    "mirror group={} job={} Completed siblings={}",
                    group_id.0,
                    member.job.0,
                    siblings.len()
                );
                return Ok(true);
            }
            Err(error) => {
                let failure = classify_error(&dir, &error);
                eprintln!(
                    "mirror group={} job={} failed: {error}",
                    group_id.0, member.job.0
                );
                let can_fallback = store.fail_active(member.job, &failure, now).await?;
                let _ = signals::clear(&dir);
                if !can_fallback {
                    return Ok(true);
                }
            }
        }
    }
    let final_group = store
        .group(group_id)
        .await?
        .ok_or(jd_download::mirrors::Error::GroupNotFound)?;
    Ok(final_group.winner.is_some())
}

fn classify_status(status: StatusCode, reason: String) -> FailureKind {
    match status {
        StatusCode::NOT_FOUND | StatusCode::GONE => FailureKind::Unavailable { reason },
        StatusCode::TOO_MANY_REQUESTS
        | StatusCode::SERVICE_UNAVAILABLE
        | StatusCode::BAD_GATEWAY
        | StatusCode::GATEWAY_TIMEOUT => FailureKind::Transient {
            cooldown_secs: 60,
            reason,
        },
        _ => FailureKind::Permanent { reason },
    }
}

fn classify_error(dir: &Path, error: &Error) -> FailureKind {
    if let Ok(Some(sig)) = signals::pending(dir) {
        return match sig {
            Signal::Pause => FailureKind::UserPaused,
            Signal::Cancel => FailureKind::UserCancelled,
        };
    }
    match error {
        Error::Integrity(_)
        | Error::Expected(_)
        | Error::Size
        | Error::Probe(jd_download::probe::Error::Integrity)
        | Error::Range(jd_download::rangeget::Error::Integrity) => FailureKind::IntegrityMismatch {
            reason: error.to_string(),
        },
        Error::Status(status)
        | Error::Probe(
            jd_download::probe::Error::UnexpectedStatus(status)
            | jd_download::probe::Error::Range(jd_download::contentrange::Error::Status(status)),
        ) => classify_status(*status, error.to_string()),
        Error::Probe(jd_download::probe::Error::Fetch | jd_download::probe::Error::Transfer)
        | Error::Range(
            jd_download::rangeget::Error::Fetch | jd_download::rangeget::Error::Transfer,
        )
        | Error::Get(_)
        | Error::Run(_) => FailureKind::Transient {
            cooldown_secs: 60,
            reason: error.to_string(),
        },
        _ => FailureKind::Permanent {
            reason: error.to_string(),
        },
    }
}

fn absolutize(path: &Path) -> Result<PathBuf, Error> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    Ok(std::env::current_dir()?.join(path))
}

fn print_group_summary(group: &Group) {
    let agg = group.aggregate();
    let winner = agg
        .winner
        .map_or_else(|| "-".to_owned(), |id| id.0.to_string());
    println!(
        "group={} origin={} reason={} members={} finished={} winner={} output={}",
        group.id.0,
        group.origin.as_str(),
        group.reason.as_str(),
        agg.member_count,
        agg.finished,
        winner,
        group.target_output.display()
    );
}

fn print_group_detail(group: &Group) {
    print_group_summary(group);
    for m in &group.members {
        println!(
            "  job={} host={} state={} priority={} preferred={} attempts={} url={}",
            m.job.0,
            m.host,
            m.state.label(),
            m.user_priority,
            m.preferred,
            m.attempts,
            m.url
        );
    }
}

#[derive(Serialize)]
struct GroupView {
    id: u64,
    target_output: String,
    origin: &'static str,
    reason: &'static str,
    verified_size: Option<u64>,
    hash: Option<String>,
    winner: Option<u64>,
    members: Vec<MemberView>,
}

#[derive(Serialize)]
struct MemberView {
    job: u64,
    host: String,
    url: String,
    state: &'static str,
    user_priority: i32,
    preferred: bool,
    attempts: u32,
    last_error: Option<String>,
}

impl GroupView {
    fn from_group(group: &Group) -> Self {
        Self {
            id: group.id.0,
            target_output: group.target_output.display().to_string(),
            origin: group.origin.as_str(),
            reason: group.reason.as_str(),
            verified_size: group.verified_size,
            hash: group.hash.as_ref().map(ToString::to_string),
            winner: group.winner.map(|id| id.0),
            members: group
                .members
                .iter()
                .map(|m| MemberView {
                    job: m.job.0,
                    host: m.host.clone(),
                    url: m.url.clone(),
                    state: m.state.label(),
                    user_priority: m.user_priority,
                    preferred: m.preferred,
                    attempts: m.attempts,
                    last_error: m.last_error.clone(),
                })
                .collect(),
        }
    }
}
