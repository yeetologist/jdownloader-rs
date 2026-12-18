use crate::Error;
use jd_download::{
    catalog::Catalog,
    checkpoint::JobId,
    live_queue::{PackageMoveOp, Priority},
    package_ops::{self, DeleteMode, DeleteOptions, DestinationOptions, DestinationPolicy},
    packages::Packages,
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

pub enum PackageCli {
    Tree {
        json: bool,
    },
    Rename {
        old_name: String,
        new_name: String,
    },
    Priority {
        names: Vec<String>,
        level: i32,
    },
    Move {
        op: PackageMoveOp,
        names: Vec<String>,
    },
    Assign {
        target: String,
        jobs: Vec<JobId>,
    },
    Merge {
        target: String,
        sources: Vec<String>,
    },
    Split {
        source: String,
        new_name: String,
        jobs: Vec<JobId>,
    },
    SplitHost {
        source: String,
    },
    Destination {
        folder: PathBuf,
        names: Vec<String>,
        preview: bool,
        policy: DestinationPolicy,
        pause_timeout_ms: u64,
        json: bool,
    },
    Pause {
        names: Vec<String>,
    },
    Resume {
        names: Vec<String>,
    },
    Retry {
        names: Vec<String>,
    },
    Cancel {
        names: Vec<String>,
        confirmed: bool,
    },
    Delete {
        names: Vec<String>,
        mode: DeleteMode,
        confirmed: bool,
        confirm_files: bool,
    },
}

pub fn parse_command(
    args: &mut impl Iterator<Item = OsString>,
) -> Result<Option<(Option<PathBuf>, PackageCli)>, Error> {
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
    if first != "pkg" {
        return Ok(None);
    }
    let sub = collected
        .get(idx + 1)
        .and_then(|s| s.to_str())
        .ok_or(Error::Usage)?;
    let tail = &collected[idx + 2..];
    let cmd = match sub {
        "tree" => PackageCli::Tree {
            json: tail.iter().any(|a| a == "--json"),
        },
        "rename" => parse_rename(tail)?,
        "priority" => parse_priority(tail)?,
        "move" => parse_move(tail)?,
        "assign" => parse_assign(tail)?,
        "merge" => parse_merge(tail)?,
        "split" => parse_split(tail)?,
        "split-host" => parse_split_host(tail)?,
        "destination" => parse_destination(tail)?,
        "pause" => PackageCli::Pause {
            names: parse_names(tail)?,
        },
        "resume" => PackageCli::Resume {
            names: parse_names(tail)?,
        },
        "retry" => PackageCli::Retry {
            names: parse_names(tail)?,
        },
        "cancel" => parse_cancel(tail)?,
        "delete" => parse_delete(tail)?,
        _ => return Err(Error::Usage),
    };
    Ok(Some((state, cmd)))
}

fn parse_rename(tail: &[OsString]) -> Result<PackageCli, Error> {
    if tail.len() != 2 {
        return Err(Error::Usage);
    }
    let old_name = tail[0].to_str().ok_or(Error::Usage)?.to_owned();
    let new_name = tail[1].to_str().ok_or(Error::Usage)?.to_owned();
    Ok(PackageCli::Rename { old_name, new_name })
}

fn parse_priority(tail: &[OsString]) -> Result<PackageCli, Error> {
    if tail.len() < 2 {
        return Err(Error::Usage);
    }
    let level = tail[tail.len() - 1]
        .to_str()
        .and_then(|s| s.parse::<i32>().ok())
        .ok_or(Error::Usage)?;
    let names = parse_names(&tail[..tail.len() - 1])?;
    Ok(PackageCli::Priority { names, level })
}

fn parse_move(tail: &[OsString]) -> Result<PackageCli, Error> {
    let dir = tail.first().and_then(|s| s.to_str()).ok_or(Error::Usage)?;
    let op = if let Some(target) = dir.strip_prefix("before:") {
        PackageMoveOp::Before(target.to_owned())
    } else if let Some(target) = dir.strip_prefix("after:") {
        PackageMoveOp::After(target.to_owned())
    } else {
        match dir {
            "up" => PackageMoveOp::Up,
            "down" => PackageMoveOp::Down,
            "top" => PackageMoveOp::Top,
            "bottom" => PackageMoveOp::Bottom,
            _ => return Err(Error::Usage),
        }
    };
    let names = parse_names(tail.get(1..).unwrap_or(&[]))?;
    Ok(PackageCli::Move { op, names })
}

fn parse_assign(tail: &[OsString]) -> Result<PackageCli, Error> {
    if tail.len() < 2 {
        return Err(Error::Usage);
    }
    let target = tail[0].to_str().ok_or(Error::Usage)?.to_owned();
    let jobs = parse_job_ids(&tail[1..])?;
    Ok(PackageCli::Assign { target, jobs })
}

fn parse_merge(tail: &[OsString]) -> Result<PackageCli, Error> {
    if tail.len() < 2 {
        return Err(Error::Usage);
    }
    let target = tail[0].to_str().ok_or(Error::Usage)?.to_owned();
    let sources = parse_names(&tail[1..])?;
    Ok(PackageCli::Merge { target, sources })
}

fn parse_split(tail: &[OsString]) -> Result<PackageCli, Error> {
    if tail.len() < 3 {
        return Err(Error::Usage);
    }
    let source = tail[0].to_str().ok_or(Error::Usage)?.to_owned();
    let new_name = tail[1].to_str().ok_or(Error::Usage)?.to_owned();
    let jobs = parse_job_ids(&tail[2..])?;
    Ok(PackageCli::Split {
        source,
        new_name,
        jobs,
    })
}

fn parse_split_host(tail: &[OsString]) -> Result<PackageCli, Error> {
    if tail.len() != 1 {
        return Err(Error::Usage);
    }
    let source = tail[0].to_str().ok_or(Error::Usage)?.to_owned();
    Ok(PackageCli::SplitHost { source })
}

fn parse_destination(tail: &[OsString]) -> Result<PackageCli, Error> {
    let mut folder = None;
    let mut names = Vec::new();
    let mut preview = false;
    let mut policy = DestinationPolicy::PendingOnly;
    let mut pause_timeout_ms = 5_000u64;
    let mut json = false;
    let mut idx = 0;
    while idx < tail.len() {
        let arg = tail[idx].to_str().ok_or(Error::Usage)?;
        match arg {
            "--preview" => preview = true,
            "--migrate-paused" => policy = DestinationPolicy::MigratePaused,
            "--pause-active" => policy = DestinationPolicy::SafePauseAndMigrate,
            "--json" => json = true,
            "--timeout-ms" => {
                idx += 1;
                pause_timeout_ms = tail
                    .get(idx)
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse().ok())
                    .ok_or(Error::Usage)?;
            }
            other if other.starts_with("--") => return Err(Error::Usage),
            other => {
                if folder.is_none() {
                    folder = Some(PathBuf::from(other));
                } else {
                    names.push(other.to_owned());
                }
            }
        }
        idx += 1;
    }
    let folder = folder.ok_or(Error::Usage)?;
    if names.is_empty() {
        return Err(Error::Usage);
    }
    Ok(PackageCli::Destination {
        folder,
        names,
        preview,
        policy,
        pause_timeout_ms,
        json,
    })
}

fn parse_cancel(tail: &[OsString]) -> Result<PackageCli, Error> {
    let mut names = Vec::new();
    let mut confirmed = false;
    for arg in tail {
        let s = arg.to_str().ok_or(Error::Usage)?;
        if s == "--confirm" {
            confirmed = true;
        } else if s.starts_with("--") {
            return Err(Error::Usage);
        } else {
            names.push(s.to_owned());
        }
    }
    if names.is_empty() {
        return Err(Error::Usage);
    }
    Ok(PackageCli::Cancel { names, confirmed })
}

fn parse_delete(tail: &[OsString]) -> Result<PackageCli, Error> {
    let mut names = Vec::new();
    let mut mode = DeleteMode::PackageOnly;
    let mut confirmed = false;
    let mut confirm_files = false;
    for arg in tail {
        let s = arg.to_str().ok_or(Error::Usage)?;
        match s {
            "--confirm" => confirmed = true,
            "--with-jobs" => {
                if mode == DeleteMode::PackageOnly {
                    mode = DeleteMode::PackageAndJobs;
                }
            }
            "--delete-files" => mode = DeleteMode::PackageJobsAndFiles,
            "--confirm-files" => confirm_files = true,
            other if other.starts_with("--") => return Err(Error::Usage),
            other => names.push(other.to_owned()),
        }
    }
    if names.is_empty() {
        return Err(Error::Usage);
    }
    Ok(PackageCli::Delete {
        names,
        mode,
        confirmed,
        confirm_files,
    })
}

fn parse_names(args: &[OsString]) -> Result<Vec<String>, Error> {
    let mut names = Vec::with_capacity(args.len());
    for raw in args {
        let s = raw.to_str().ok_or(Error::Usage)?;
        if s.is_empty() {
            return Err(Error::Usage);
        }
        names.push(s.to_owned());
    }
    if names.is_empty() {
        return Err(Error::Usage);
    }
    Ok(names)
}

fn parse_job_ids(args: &[OsString]) -> Result<Vec<JobId>, Error> {
    let mut ids = Vec::with_capacity(args.len());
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

pub async fn run_command(root: &Path, cmd: PackageCli) -> Result<(), Error> {
    std::fs::create_dir_all(root)?;
    let packages = Packages::open(&root.join("packages.db")).await?;
    let catalog = Catalog::open(&root.join("catalog.db")).await?;
    let live_db = root.join("live_queue.db");
    let live_opt = live_db.exists().then_some(live_db.as_path());
    match cmd {
        PackageCli::Destination {
            folder,
            names,
            preview,
            policy,
            pause_timeout_ms,
            json,
        } => {
            run_destination(
                root,
                &packages,
                &catalog,
                live_opt,
                &folder,
                &names,
                preview,
                policy,
                Duration::from_millis(pause_timeout_ms),
                json,
            )
            .await
        }
        PackageCli::Pause { .. }
        | PackageCli::Resume { .. }
        | PackageCli::Retry { .. }
        | PackageCli::Cancel { .. }
        | PackageCli::Delete { .. } => {
            run_lifecycle(root, &packages, &catalog, live_opt, cmd).await
        }
        other => run_structure(&packages, &catalog, &live_db, live_opt, other).await,
    }
}

async fn run_structure(
    packages: &Packages,
    catalog: &Catalog,
    live_db: &Path,
    live_opt: Option<&Path>,
    cmd: PackageCli,
) -> Result<(), Error> {
    match cmd {
        PackageCli::Tree { json } => {
            let tree = package_ops::build_tree(packages, catalog, live_opt).await?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string(&tree).map_err(|e| Error::Media(e.to_string()))?
                );
            } else {
                for node in &tree.packages {
                    println!(
                        "{} {} {} jobs={}",
                        node.priority,
                        node.name,
                        node.folder.display(),
                        node.jobs.len()
                    );
                }
                if !tree.unassigned.is_empty() {
                    println!("unassigned={}", tree.unassigned.len());
                }
            }
        }
        PackageCli::Rename { old_name, new_name } => {
            package_ops::rename_package_immediate(packages, live_opt, &old_name, &new_name).await?;
            println!("renamed {old_name} -> {new_name}");
        }
        PackageCli::Priority { names, level } => {
            let count = package_ops::set_package_priority_immediate(
                packages,
                live_opt,
                &names,
                Priority::from_signed(level),
            )
            .await?;
            println!("priority updated={count} level={level}");
        }
        PackageCli::Move { op, names } => {
            package_ops::move_packages_order(packages, live_db, &names, &op).await?;
            println!("moved packages={}", names.len());
        }
        PackageCli::Assign { target, jobs } => {
            let count =
                package_ops::assign_jobs_to_package(packages, live_opt, &jobs, &target).await?;
            println!("assigned jobs={count} target={target}");
        }
        PackageCli::Merge { target, sources } => {
            let moved =
                package_ops::merge_packages_now(packages, live_opt, &sources, &target).await?;
            println!("merged moved={moved} target={target}");
        }
        PackageCli::Split {
            source,
            new_name,
            jobs,
        } => {
            let moved =
                package_ops::split_package_now(packages, live_opt, &source, &jobs, &new_name)
                    .await?;
            println!("split moved={moved} target={new_name}");
        }
        PackageCli::SplitHost { source } => {
            let created =
                package_ops::split_package_by_host(packages, catalog, live_opt, &source).await?;
            println!("split_host created={}", created.len());
        }
        _ => return Err(Error::Usage),
    }
    Ok(())
}

async fn run_lifecycle(
    root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_opt: Option<&Path>,
    cmd: PackageCli,
) -> Result<(), Error> {
    match cmd {
        PackageCli::Pause { names } => {
            let report =
                package_ops::pause_packages(root, packages, catalog, live_opt, &names).await?;
            println!(
                "paused affected={} signaled={} transitioned={}",
                report.affected_jobs, report.signaled_running, report.transitioned
            );
        }
        PackageCli::Resume { names } => {
            let report =
                package_ops::resume_packages(root, packages, catalog, live_opt, &names).await?;
            println!("resumed affected={}", report.affected_jobs);
        }
        PackageCli::Retry { names } => {
            let report =
                package_ops::retry_packages(root, packages, catalog, live_opt, &names).await?;
            println!(
                "retried affected={} transitioned={}",
                report.affected_jobs, report.transitioned
            );
        }
        PackageCli::Cancel { names, confirmed } => {
            let report =
                package_ops::cancel_packages(root, packages, catalog, live_opt, &names, confirmed)
                    .await?;
            println!(
                "cancelled affected={} signaled={} transitioned={}",
                report.affected_jobs, report.signaled_running, report.transitioned
            );
        }
        PackageCli::Delete {
            names,
            mode,
            confirmed,
            confirm_files,
        } => {
            let report = package_ops::delete_packages(
                root,
                packages,
                catalog,
                live_opt,
                &names,
                DeleteOptions {
                    mode,
                    confirmed,
                    confirm_files,
                },
            )
            .await?;
            println!(
                "deleted packages={} unbound={} jobs={} files={}",
                report.packages_removed,
                report.jobs_unbound,
                report.jobs_removed,
                report.files_deleted
            );
        }
        _ => return Err(Error::Usage),
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn run_destination(
    root: &Path,
    packages: &Packages,
    catalog: &Catalog,
    live_opt: Option<&Path>,
    folder: &Path,
    names: &[String],
    preview: bool,
    policy: DestinationPolicy,
    pause_timeout: Duration,
    json: bool,
) -> Result<(), Error> {
    if preview {
        let plan = package_ops::preview_destination(root, packages, catalog, names, folder, policy)
            .await?;
        if json {
            println!(
                "{}",
                serde_json::to_string(&plan).map_err(|e| Error::Media(e.to_string()))?
            );
        } else {
            println!(
                "preview target={} movable={} conflicts={} skipped_active={} skipped_paused={} skipped_terminal={}",
                plan.target_folder.display(),
                plan.movable,
                plan.conflicts,
                plan.skipped_active,
                plan.skipped_paused,
                plan.skipped_terminal
            );
        }
        return Ok(());
    }
    let report = package_ops::apply_destination(
        root,
        packages,
        catalog,
        live_opt,
        names,
        folder,
        DestinationOptions {
            policy,
            pause_timeout,
        },
    )
    .await?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&report).map_err(|e| Error::Media(e.to_string()))?
        );
    } else {
        println!(
            "destination target={} packages={} pending={} partials={} paused_active={} skipped_active={}",
            report.target_folder.display(),
            report.packages_updated,
            report.pending_moved,
            report.partials_migrated,
            report.paused_active,
            report.skipped_active
        );
    }
    Ok(())
}
