use crate::Error;
use jd_download::{
    checkpoint::JobId,
    live_queue::{LiveQueueStore, MoveOp, Priority, QueueCommand, StopMarkInput},
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub enum LiveQueueCli {
    Submit(QueueCommand),
    Status { json: bool },
}

pub fn parse_command(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<Option<(Option<PathBuf>, LiveQueueCli)>, Error> {
    let collected: Vec<OsString> = args.collect();
    let mut idx = 0;
    let mut state = None;
    if collected.get(idx).is_some_and(|a| a == "--state") {
        let dir = collected.get(idx + 1).ok_or(Error::Usage)?;
        state = Some(PathBuf::from(dir));
        idx += 2;
    }
    let Some(first) = collected.get(idx).and_then(|s| s.to_str()) else {
        return Ok(None);
    };
    if first != "queue" {
        return Ok(None);
    }
    let sub = collected
        .get(idx + 1)
        .and_then(|s| s.to_str())
        .ok_or(Error::Usage)?;
    let tail = &collected[idx + 2..];
    let cmd = match sub {
        "status" => LiveQueueCli::Status {
            json: tail.iter().any(|a| a == "--json"),
        },
        "start" => LiveQueueCli::Submit(QueueCommand::GlobalStart),
        "pause" => LiveQueueCli::Submit(QueueCommand::GlobalPause),
        "resume" => LiveQueueCli::Submit(QueueCommand::GlobalResume),
        "stop-graceful" => LiveQueueCli::Submit(QueueCommand::GlobalGracefulStop),
        "stop-safe" => LiveQueueCli::Submit(QueueCommand::GlobalSafeStop),
        "force-start" => LiveQueueCli::Submit(QueueCommand::ForceStart {
            jobs: parse_job_ids(tail)?,
        }),
        "priority" => parse_priority(tail)?,
        "move" => parse_move(tail)?,
        "stop-mark" => parse_stop_mark(tail)?,
        _ => return Err(Error::Usage),
    };
    Ok(Some((state, cmd)))
}

fn parse_job_ids(args: &[OsString]) -> Result<Vec<JobId>, Error> {
    let mut ids = Vec::new();
    for raw in args {
        let s = raw.to_str().ok_or(Error::Usage)?;
        let id = s.parse::<u64>().map_err(|_| Error::Usage)?;
        if id == 0 {
            return Err(Error::Usage);
        }
        ids.push(JobId(id));
    }
    if ids.is_empty() {
        return Err(Error::Usage);
    }
    Ok(ids)
}

fn parse_priority(tail: &[OsString]) -> Result<LiveQueueCli, Error> {
    let id = tail
        .first()
        .and_then(|s| s.to_str())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&v| v > 0)
        .ok_or(Error::Usage)?;
    let level = tail
        .get(1)
        .and_then(|s| s.to_str())
        .and_then(|s| s.parse::<i32>().ok())
        .ok_or(Error::Usage)?;
    Ok(LiveQueueCli::Submit(QueueCommand::SetPriority {
        jobs: vec![JobId(id)],
        priority: Priority::from_signed(level),
    }))
}

fn parse_move(tail: &[OsString]) -> Result<LiveQueueCli, Error> {
    let dir = tail.first().and_then(|s| s.to_str()).ok_or(Error::Usage)?;
    let op = match dir {
        "up" => MoveOp::Up,
        "down" => MoveOp::Down,
        "top" => MoveOp::Top,
        "bottom" => MoveOp::Bottom,
        _ => return Err(Error::Usage),
    };
    let jobs = parse_job_ids(tail.get(1..).unwrap_or(&[]))?;
    Ok(LiveQueueCli::Submit(QueueCommand::MoveJobs { jobs, op }))
}

fn parse_stop_mark(tail: &[OsString]) -> Result<LiveQueueCli, Error> {
    let kind = tail.first().and_then(|s| s.to_str()).ok_or(Error::Usage)?;
    let input = match kind {
        "clear" | "none" => StopMarkInput::None,
        "random" => StopMarkInput::Random,
        "job" => {
            let id = tail
                .get(1)
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&v| v > 0)
                .ok_or(Error::Usage)?;
            StopMarkInput::Job(JobId(id))
        }
        "package" => {
            let pkg = tail
                .get(1)
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .ok_or(Error::Usage)?;
            StopMarkInput::Package(pkg.to_owned())
        }
        _ => return Err(Error::Usage),
    };
    Ok(LiveQueueCli::Submit(QueueCommand::SetStopMark { input }))
}

pub async fn run_command(root: &Path, cmd: LiveQueueCli) -> Result<(), Error> {
    let db = root.join("live_queue.db");
    match cmd {
        LiveQueueCli::Submit(command) => {
            let seq = LiveQueueStore::submit(&db, &command)
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            println!("{seq}");
            Ok(())
        }
        LiveQueueCli::Status { json } => {
            if !db.exists() {
                if json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "initialized": false,
                            "jobs": [],
                            "pending_commands": 0
                        })
                    );
                } else {
                    println!("live-queue uninitialized");
                }
                return Ok(());
            }
            let (store, _guard) = LiveQueueStore::open_exclusive(&db)
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            let stop_mark = store
                .stop_mark()
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            let jobs = store
                .list_jobs()
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            let pending = store
                .pending_commands(100)
                .await
                .map_err(|e| Error::Media(e.to_string()))?;
            if json {
                let payload = serde_json::json!({
                    "initialized": true,
                    "stop_mark": format!("{stop_mark:?}"),
                    "jobs": jobs.len(),
                    "pending_commands": pending.len()
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&payload)
                        .map_err(|e| Error::Media(e.to_string()))?
                );
            } else {
                println!(
                    "stop_mark={stop_mark:?} jobs={} pending={}",
                    jobs.len(),
                    pending.len()
                );
            }
            Ok(())
        }
    }
}
