use crate::Error;
use jd_download::{
    catalog::{self, Catalog, Job, State},
    checkpoint::JobId,
    conflicts::{self, Conflict, Conflicts, Decision, Existing, Identity, IfExists, Policy},
    integrity, reconcile,
    waits::now_ms,
};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    collections::HashSet,
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
};

pub enum Prepared {
    Proceed(Option<Identity>),
    Reused(PathBuf),
    Skipped(PathBuf),
    Blocked(Conflict),
}

enum Action {
    Ask(&'static str),
    Skip,
    Rename,
    Reuse,
    Replace(Identity),
}

pub fn policy(root: &Path) -> Result<Policy, Error> {
    Ok(Policy::load(root)?)
}

fn record(
    root: &Path,
    job: &Job,
    existing: Option<Identity>,
    detail: &str,
) -> Result<Conflict, Error> {
    Ok(Conflicts::update(root, |list| {
        list.record(job.id.0, &job.output, existing, detail, now_ms())
    })?)
}

pub fn clear(root: &Path, job: JobId) -> Result<(), Error> {
    if root.join(conflicts::FILE).exists() {
        Conflicts::update(root, |list| list.remove(job.0))?;
    }
    Ok(())
}

fn action(root: &Path, job: &Job, found: Identity) -> Result<Action, Error> {
    let list = if root.join(conflicts::FILE).exists() {
        Conflicts::load(root)?
    } else {
        Conflicts::default()
    };
    let decided = list
        .get(job.id.0)
        .filter(|c| c.path == job.output && c.existing == Some(found))
        .and_then(|c| c.decision);
    Ok(match decided {
        Some(Decision::Skip) => Action::Skip,
        Some(Decision::Rename) => Action::Rename,
        Some(Decision::Reuse) => Action::Reuse,
        Some(Decision::Replace) => Action::Replace(found),
        None => match policy(root)?.if_exists {
            IfExists::Ask => Action::Ask("file exists"),
            IfExists::Skip => Action::Skip,
            IfExists::Rename => Action::Rename,
            IfExists::Reuse => Action::Reuse,
        },
    })
}

pub async fn prepare(
    root: &Path,
    catalog: &Catalog,
    job: &mut Job,
    dir: &Path,
    token: &CancelToken,
) -> Result<Prepared, Error> {
    if reconcile::proven(dir) {
        return Ok(Prepared::Proceed(None));
    }
    let found = match Existing::of(&job.output)? {
        Existing::File(found) => found,
        Existing::Absent | Existing::Unsafe => {
            clear(root, job.id)?;
            return Ok(Prepared::Proceed(None));
        }
    };
    let blocked = |detail| record(root, job, Some(found), detail).map(Prepared::Blocked);
    match action(root, job, found)? {
        Action::Ask(detail) => blocked(detail),
        Action::Skip => {
            clear(root, job.id)?;
            Ok(Prepared::Skipped(job.output.clone()))
        }
        Action::Replace(identity) => Ok(Prepared::Proceed(Some(identity))),
        Action::Rename => match rename(catalog, job).await? {
            Some(path) => {
                clear(root, job.id)?;
                job.output = path;
                Ok(Prepared::Proceed(None))
            }
            None => blocked("no free name"),
        },
        Action::Reuse => match reuse(job, found, dir, token)? {
            Ok(path) => {
                clear(root, job.id)?;
                Ok(Prepared::Reused(path))
            }
            Err(detail) => blocked(detail),
        },
    }
}

async fn rename(catalog: &Catalog, job: &Job) -> Result<Option<PathBuf>, Error> {
    let (Some(parent), Some(name)) = (
        job.output.parent(),
        job.output.file_name().and_then(|n| n.to_str()),
    ) else {
        return Ok(None);
    };
    let mut taken = HashSet::new();
    loop {
        let free = |candidate: &str| {
            !taken.contains(candidate)
                && jd_download::publish::validate_name(candidate).is_ok()
                && matches!(Existing::of(&parent.join(candidate)), Ok(Existing::Absent))
        };
        let Some(candidate) = conflicts::renamed(name, free) else {
            return Ok(None);
        };
        let path = parent.join(&candidate);
        match catalog.update_output(job.id, &path).await {
            Ok(path) => return Ok(Some(path)),
            Err(catalog::Error::Duplicate) => {
                taken.insert(candidate);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn reuse(
    job: &Job,
    found: Identity,
    dir: &Path,
    token: &CancelToken,
) -> Result<Result<PathBuf, &'static str>, Error> {
    let Some(digest) = job.digest else {
        return Ok(Err("no trusted sha256 to verify"));
    };
    let file = File::open(&job.output)?;
    let verified = integrity::verify(
        &mut Cancellable::new(file, token.clone()),
        found.len,
        digest,
    );
    if token.is_cancelled() {
        return Err(std::io::Error::other("transfer stopped").into());
    }
    if verified.is_err() {
        return Ok(Err("existing file differs"));
    }
    if Existing::of(&job.output)? != Existing::File(found) {
        return Ok(Err("file changed during verification"));
    }
    reconcile::record(dir, found.len, digest)?;
    Ok(Ok(job.output.clone()))
}

pub fn after_failure(root: &Path, job: &Job, error: &Error) -> Result<(), Error> {
    let detail = match error {
        Error::Destination(jd_download::destination::Error::Occupied { .. }) => {
            "appeared during download"
        }
        Error::Destination(jd_download::destination::Error::Replaced(_)) => {
            "changed before replacement"
        }
        _ => return Ok(()),
    };
    let existing = match Existing::of(&job.output)? {
        Existing::File(found) => Some(found),
        _ => None,
    };
    record(root, job, existing, detail).map(|_| ())
}

#[must_use]
pub fn line(conflict: &Conflict) -> String {
    format!(
        "{} Conflict {} {}",
        conflict.job,
        conflict.detail.replace(' ', "-"),
        conflict.path.display()
    )
}

pub enum Request {
    List { json: bool },
    Decide { job: u64, decision: Decision },
    Policy { json: bool },
    IfExists(IfExists),
    Forced(u16),
}

pub fn parse_command(args: &[OsString]) -> Result<Option<(Option<PathBuf>, Request)>, Error> {
    let mut idx = 0;
    let mut state = None;
    if args.first().is_some_and(|a| a == "--state") {
        state = Some(PathBuf::from(args.get(1).ok_or(Error::Usage)?));
        idx = 2;
    }
    let words: Vec<&str> = args[idx.min(args.len())..]
        .iter()
        .map(|a| a.to_str().ok_or(Error::Usage))
        .collect::<Result<_, _>>()?;
    let id = |raw: &str| {
        raw.parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or(Error::Usage)
    };
    let request = match words.as_slice() {
        ["conflicts"] => Request::List { json: false },
        ["conflicts", "--json"] => Request::List { json: true },
        ["conflicts", job, "replace", "--confirm"] => Request::Decide {
            job: id(job)?,
            decision: Decision::Replace,
        },
        ["conflicts", job, choice] if *choice != "replace" => Request::Decide {
            job: id(job)?,
            decision: Decision::parse(choice).ok_or(Error::Usage)?,
        },
        ["policy"] => Request::Policy { json: false },
        ["policy", "--json"] => Request::Policy { json: true },
        ["policy", "if-exists", value] => {
            Request::IfExists(IfExists::parse(value).ok_or(Error::Usage)?)
        }
        ["policy", "forced", value] => {
            Request::Forced(value.parse().map_err(|_| conflicts::Error::Forced)?)
        }
        ["conflicts" | "policy", ..] => return Err(Error::Usage),
        _ => return Ok(None),
    };
    Ok(Some((state, request)))
}

fn json(conflict: &Conflict) -> serde_json::Value {
    serde_json::json!({
        "job": conflict.job,
        "path": conflict.path,
        "size": conflict.existing.map(|e| e.len),
        "modified_ms": conflict.existing.map(|e| e.modified_ns / 1_000_000),
        "since_ms": conflict.since_ms,
        "decision": conflict.decision.map(Decision::name),
        "detail": conflict.detail,
    })
}

fn show_policy(policy: Policy, as_json: bool) {
    if as_json {
        println!(
            "{}",
            serde_json::json!({
                "version": conflicts::VERSION,
                "if_exists": policy.if_exists.name(),
                "max_forced": policy.max_forced,
            })
        );
    } else {
        println!("if-exists {}", policy.if_exists.name());
        println!("forced {}", policy.max_forced);
    }
}

async fn open(root: &Path) -> Result<Catalog, Error> {
    Ok(Catalog::open(&root.join("catalog.db")).await?)
}

async fn list(root: &Path, as_json: bool) -> Result<(), Error> {
    let mut rows = Conflicts::load(root)?.entries().to_vec();
    if !rows.is_empty() {
        let live: HashSet<u64> = open(root)
            .await?
            .list()
            .await?
            .into_iter()
            .filter(|job| matches!(job.state, State::Queued | State::Paused | State::Failed))
            .map(|job| job.id.0)
            .collect();
        rows.retain(|c| live.contains(&c.job));
    }
    if as_json {
        let rows: Vec<_> = rows.iter().map(json).collect();
        println!(
            "{}",
            serde_json::json!({ "version": conflicts::VERSION, "conflicts": rows })
        );
        return Ok(());
    }
    for conflict in &rows {
        let decision = conflict.decision.map_or("pending", Decision::name);
        println!("{} {decision}", line(conflict));
    }
    Ok(())
}

async fn decide(root: &Path, job: u64, decision: Decision) -> Result<(), Error> {
    let catalog = open(root).await?;
    let current = catalog
        .list()
        .await?
        .into_iter()
        .find(|j| j.id.0 == job)
        .ok_or(Error::Conflict("no such job"))?;
    if !matches!(current.state, State::Queued | State::Paused | State::Failed) {
        return Err(Error::Conflict("the job is not waiting"));
    }
    let decided = Conflicts::update(root, |list| list.decide(job, decision))?;
    let Some(conflict) = decided else {
        return Err(Error::Conflict(if decision == Decision::Replace {
            "nothing confirmable to replace for this job"
        } else {
            "no pending conflict for this job"
        }));
    };
    let mut state = current.state;
    if state == State::Failed {
        catalog
            .transition(current.id, State::Failed, State::Queued)
            .await?;
        crate::engine::release(root, current.id, State::Queued)?;
        state = State::Queued;
    }
    println!("{} {state:?} {}", conflict.job, decision.name());
    Ok(())
}

pub async fn run_command(root: &Path, request: Request) -> Result<(), Error> {
    match request {
        Request::List { json } => list(root, json).await,
        Request::Decide { job, decision } => decide(root, job, decision).await,
        Request::Policy { json } => {
            show_policy(policy(root)?, json);
            Ok(())
        }
        Request::IfExists(value) => {
            show_policy(Policy::set_if_exists(root, value)?, false);
            Ok(())
        }
        Request::Forced(value) => {
            show_policy(Policy::set_forced(root, value)?, false);
            Ok(())
        }
    }
}
