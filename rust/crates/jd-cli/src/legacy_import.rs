use crate::Error;
use jd_download::legacy_import::{
    self, ConflictPolicy, DestinationMapping, ExistingFileConfirmation, ImportOptions,
    ImportPreview,
};
use serde_json::json;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

const USAGE: &str = "Usage:\n  \
    jd-cli legacy-import preview --source PATH --state-dir DIR [--map FROM=TO ...] [--fallback-root DIR] [--json]\n  \
    jd-cli legacy-import apply --source PATH --state-dir DIR [--map FROM=TO ...] [--fallback-root DIR] [--conflict skip|rename] [--apply-preferences] [--confirm PATH=keep|skip|rename ...] [--json]\n  \
    jd-cli legacy-import rollback --state-dir DIR --run-id ID [--json]\n  \
    jd-cli legacy-import history --state-dir DIR [--json]";

enum Action {
    Preview {
        source: PathBuf,
        state_dir: PathBuf,
        options: ImportOptions,
        json: bool,
    },
    Apply {
        source: PathBuf,
        state_dir: PathBuf,
        options: ImportOptions,
        json: bool,
    },
    Rollback {
        state_dir: PathBuf,
        run_id: String,
        json: bool,
    },
    History {
        state_dir: PathBuf,
        json: bool,
    },
    Help,
}

pub fn run(args: impl Iterator<Item = OsString>) -> Result<(), Error> {
    let action = parse_args(args)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?;
    match action {
        Action::Help => {
            println!("{USAGE}");
        }
        Action::Preview {
            source,
            state_dir,
            options,
            json,
        } => {
            let preview = rt.block_on(legacy_import::preview(&source, &state_dir, &options))?;
            print_preview(&preview, json);
        }
        Action::Apply {
            source,
            state_dir,
            options,
            json,
        } => {
            let report = rt.block_on(legacy_import::apply(&source, &state_dir, &options))?;
            if json {
                println!("{}", report.to_json());
            } else {
                println!(
                    "Imported run {}: {} packages, {} paused jobs, {} inbox links, {} rules, settings_applied={}, skipped_duplicates={}, excluded={}",
                    report.run_id,
                    report.packages_imported,
                    report.jobs_imported,
                    report.inbox_links_imported,
                    report.rules_imported,
                    report.settings_applied,
                    report.skipped_duplicates,
                    report.excluded_count
                );
            }
        }
        Action::Rollback {
            state_dir,
            run_id,
            json,
        } => {
            let report = rt.block_on(legacy_import::rollback(&state_dir, &run_id))?;
            if json {
                println!("{}", report.to_json());
            } else {
                println!(
                    "Rolled back run {}: {} jobs, {} packages, {} inbox links, {} rules removed, settings_restored={}",
                    report.run_id,
                    report.jobs_removed,
                    report.packages_removed,
                    report.inbox_links_removed,
                    report.rules_removed,
                    report.settings_restored
                );
            }
        }
        Action::History { state_dir, json } => {
            let entries = rt.block_on(legacy_import::history(&state_dir))?;
            if json {
                let items: Vec<_> = entries
                    .iter()
                    .map(|e| {
                        json!({
                            "run_id": e.run_id,
                            "schema_version": e.schema_version,
                            "source_fingerprint": e.source_fingerprint,
                            "source_path": e.source_path,
                            "applied_at_ms": e.applied_at_ms,
                            "status": e.status,
                            "summary_json": e.summary_json,
                        })
                    })
                    .collect();
                println!("{}", json!({ "runs": items }));
            } else if entries.is_empty() {
                println!("No legacy import runs recorded.");
            } else {
                for e in entries {
                    println!("{} [{}] {}", e.run_id, e.status, e.source_path);
                }
            }
        }
    }
    Ok(())
}

fn parse_args(mut args: impl Iterator<Item = OsString>) -> Result<Action, Error> {
    let Some(sub) = args.next() else {
        return Ok(Action::Help);
    };
    let sub_str = sub.to_string_lossy();
    match sub_str.as_ref() {
        "--help" | "-h" | "help" => Ok(Action::Help),
        "preview" => parse_source_action(args, false),
        "apply" => parse_source_action(args, true),
        "rollback" => parse_rollback(args),
        "history" => parse_history(args),
        other => Err(Error::LegacyImportUsage(format!(
            "unknown subcommand '{other}'\n{USAGE}"
        ))),
    }
}

fn parse_source_action(
    mut args: impl Iterator<Item = OsString>,
    is_apply: bool,
) -> Result<Action, Error> {
    let mut source: Option<PathBuf> = None;
    let mut state_dir: Option<PathBuf> = None;
    let mut options = ImportOptions::default();
    let mut json = false;

    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--source" => source = Some(next_path(&mut args, "--source")?),
            "--state-dir" => state_dir = Some(next_path(&mut args, "--state-dir")?),
            "--fallback-root" => {
                options.fallback_root = Some(next_path(&mut args, "--fallback-root")?);
            }
            "--map" => {
                let raw = next_string(&mut args, "--map")?;
                let (from, to) = raw
                    .split_once('=')
                    .ok_or_else(|| Error::LegacyImportUsage("--map expects FROM=TO".to_owned()))?;
                options.mappings.push(DestinationMapping {
                    from_prefix: from.to_owned(),
                    to_dir: PathBuf::from(to),
                });
            }
            "--conflict" => {
                let raw = next_string(&mut args, "--conflict")?;
                options.conflict_policy = match raw.as_str() {
                    "skip" => ConflictPolicy::Skip,
                    "rename" => ConflictPolicy::Rename,
                    _ => {
                        return Err(Error::LegacyImportUsage(
                            "--conflict expects skip or rename".to_owned(),
                        ));
                    }
                };
            }
            "--apply-preferences" => options.apply_preferences = true,
            "--confirm" => {
                let raw = next_string(&mut args, "--confirm")?;
                let (path_str, mode) = raw.rsplit_once('=').ok_or_else(|| {
                    Error::LegacyImportUsage("--confirm expects PATH=keep|skip|rename".to_owned())
                })?;
                let action = match mode {
                    "keep" => ExistingFileConfirmation::KeepExisting,
                    "skip" => ExistingFileConfirmation::Skip,
                    "rename" => ExistingFileConfirmation::Rename,
                    _ => {
                        return Err(Error::LegacyImportUsage(
                            "--confirm mode must be keep, skip, or rename".to_owned(),
                        ));
                    }
                };
                options
                    .confirmations
                    .insert(PathBuf::from(path_str), action);
            }
            "--json" => json = true,
            other => {
                return Err(Error::LegacyImportUsage(format!(
                    "unexpected flag '{other}'\n{USAGE}"
                )));
            }
        }
    }

    let source =
        source.ok_or_else(|| Error::LegacyImportUsage(format!("missing --source\n{USAGE}")))?;
    let state_dir = state_dir
        .ok_or_else(|| Error::LegacyImportUsage(format!("missing --state-dir\n{USAGE}")))?;
    if is_apply {
        Ok(Action::Apply {
            source,
            state_dir,
            options,
            json,
        })
    } else {
        Ok(Action::Preview {
            source,
            state_dir,
            options,
            json,
        })
    }
}

fn parse_rollback(mut args: impl Iterator<Item = OsString>) -> Result<Action, Error> {
    let mut state_dir = None;
    let mut run_id = None;
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--state-dir" => state_dir = Some(next_path(&mut args, "--state-dir")?),
            "--run-id" => run_id = Some(next_string(&mut args, "--run-id")?),
            "--json" => json = true,
            other => {
                return Err(Error::LegacyImportUsage(format!(
                    "unexpected flag '{other}'\n{USAGE}"
                )));
            }
        }
    }
    Ok(Action::Rollback {
        state_dir: state_dir
            .ok_or_else(|| Error::LegacyImportUsage(format!("missing --state-dir\n{USAGE}")))?,
        run_id: run_id
            .ok_or_else(|| Error::LegacyImportUsage(format!("missing --run-id\n{USAGE}")))?,
        json,
    })
}

fn parse_history(mut args: impl Iterator<Item = OsString>) -> Result<Action, Error> {
    let mut state_dir = None;
    let mut json = false;
    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--state-dir" => state_dir = Some(next_path(&mut args, "--state-dir")?),
            "--json" => json = true,
            other => {
                return Err(Error::LegacyImportUsage(format!(
                    "unexpected flag '{other}'\n{USAGE}"
                )));
            }
        }
    }
    Ok(Action::History {
        state_dir: state_dir
            .ok_or_else(|| Error::LegacyImportUsage(format!("missing --state-dir\n{USAGE}")))?,
        json,
    })
}

fn next_path(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<PathBuf, Error> {
    let val = args
        .next()
        .ok_or_else(|| Error::LegacyImportUsage(format!("missing value for {flag}")))?;
    let path = PathBuf::from(val);
    if path.as_os_str().is_empty() || path == Path::new("") {
        return Err(Error::LegacyImportUsage(format!("empty path for {flag}")));
    }
    Ok(path)
}

fn next_string(args: &mut impl Iterator<Item = OsString>, flag: &str) -> Result<String, Error> {
    let val = args
        .next()
        .ok_or_else(|| Error::LegacyImportUsage(format!("missing value for {flag}")))?;
    Ok(val.to_string_lossy().into_owned())
}

fn print_preview(preview: &ImportPreview, json: bool) {
    if json {
        println!("{}", preview.to_json());
        return;
    }
    println!("Source: {}", preview.source_path.display());
    println!(
        "Fingerprint: {} (already_imported={})",
        preview.source_fingerprint, preview.already_imported_fingerprint
    );
    println!(
        "Counts: {} packages, {} download jobs, {} inbox links, {} packagizer rules, {} filter rules",
        preview.counts.packages,
        preview.counts.download_jobs,
        preview.counts.inbox_links,
        preview.counts.packagizer_rules,
        preview.counts.filter_rules
    );
    println!(
        "Safety: {} excluded, {} unsupported fields, {} conflicts, {} verified existing, {} confirmations required",
        preview.counts.excluded,
        preview.counts.unsupported_fields,
        preview.counts.duplicates_and_conflicts,
        preview.counts.verified_existing_files,
        preview.counts.confirmations_required
    );
}
