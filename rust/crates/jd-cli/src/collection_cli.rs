use crate::{
    Error,
    collection::{self, Filtered, Rules, Verdict},
};
use jd_download::{
    catalog::{Catalog, State},
    collection::{
        document::{self, RuleDocument},
        engine::RuleApplication,
        facts::Facts,
        identity::{self, Evidence, Index, Lookup, Place, Record},
    },
    direct::Inbox,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    ffi::OsString,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};
use url::Url;

const STATE_SCHEMA: u32 = 1;
const CONFIRM_BATCH: usize = 500;

fn usage() -> Error {
    Error::Usage
}

fn invalid(message: impl Into<String>) -> Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into()).into()
}

fn other(error: impl std::fmt::Display) -> Error {
    io::Error::other(error.to_string()).into()
}

fn text(arg: Option<OsString>) -> Result<String, Error> {
    arg.and_then(|a| a.into_string().ok()).ok_or_else(usage)
}

pub(crate) fn history_place(state: State) -> Place {
    match state {
        State::Completed | State::Failed | State::Cancelled => Place::History,
        State::Queued | State::Running | State::Paused => Place::Queue,
    }
}

pub(crate) struct Snapshot {
    pub(crate) inbox: Vec<Url>,
    pub(crate) facts: HashMap<String, Facts>,
    pub(crate) filtered: Vec<Filtered>,
    pub(crate) index: Index,
}

fn evidence(url: &Url, facts: Option<&Facts>) -> Evidence {
    Evidence {
        url: Some(url.clone()),
        sha256: facts.and_then(|f| f.sha256.clone()),
        filename: facts.and_then(|f| f.filename.clone()),
        size: facts.and_then(|f| f.size),
    }
}

pub(crate) async fn snapshot(root: &Path) -> Result<Snapshot, Error> {
    let inbox = Inbox::open(&root.join("links.db")).await?.list().await?;
    let facts = collection::facts(root).await?.all().await.map_err(other)?;
    let filtered = collection::filtered(root)?;
    let mut index = Index::new();
    for (position, url) in inbox.iter().enumerate() {
        index.insert(Record {
            place: Place::Inbox,
            reference: position as u64 + 1,
            state: None,
            evidence: evidence(url, facts.get(url.as_str())),
        });
    }
    for (position, entry) in filtered.iter().enumerate() {
        if let Ok(url) = Url::parse(&entry.url) {
            index.insert(Record {
                place: Place::Filtered,
                reference: position as u64 + 1,
                state: entry.pass.clone(),
                evidence: evidence(&url, None),
            });
        }
    }
    let jobs = if root.join("catalog.db").exists() {
        Catalog::open(&root.join("catalog.db"))
            .await?
            .list()
            .await?
    } else {
        Vec::new()
    };
    for job in jobs {
        let Ok(url) = Url::parse(&job.url) else {
            continue;
        };
        index.insert(Record {
            place: history_place(job.state),
            reference: job.id.0,
            state: Some(format!("{:?}", job.state)),
            evidence: Evidence {
                url: Some(url),
                sha256: job.digest.map(|d| d.to_string()),
                filename: job
                    .output
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned()),
                size: None,
            },
        });
    }
    Ok(Snapshot {
        inbox,
        facts,
        filtered,
        index,
    })
}

pub(crate) enum Classified {
    Fresh(Vec<String>),
    InInbox,
    Duplicate(Filtered),
}

pub(crate) fn classify(index: &Index, url: &Url) -> Classified {
    let lookup = index.lookup(&evidence(url, None));
    if lookup.strong.iter().any(|m| m.place == Place::Inbox) {
        return Classified::InInbox;
    }
    let blocking = lookup.strong.iter().find(|m| {
        m.place == Place::Queue
            || (m.place == Place::History && m.state.as_deref() == Some("Completed"))
    });
    if let Some(found) = blocking {
        return Classified::Duplicate(Filtered {
            url: url.to_string(),
            rule_id: "duplicate".into(),
            rule_name: "Duplicate".into(),
            pass: Some("duplicate".into()),
            reason: Some(found.reason.clone()),
        });
    }
    Classified::Fresh(
        lookup
            .strong
            .iter()
            .chain(lookup.hints.iter())
            .map(|m| m.reason.clone())
            .collect(),
    )
}

pub(crate) async fn run(root: &Path, args: Vec<OsString>) -> Result<(), Error> {
    let mut args = args.into_iter();
    let verb = text(args.next())?;
    match verb.as_str() {
        "rules" => list_rules(root, args.next().is_some_and(|a| a == "--json")),
        "export" => export(root, args.next().map(PathBuf::from)),
        "import" => {
            let path = PathBuf::from(args.next().ok_or_else(usage)?);
            import(root, &path, args.next().is_some_and(|a| a == "--dry-run"))
        }
        "rollback" => rollback(root),
        "enable" | "disable" | "remove" => {
            let id = text(args.next())?;
            edit(root, |doc| match verb.as_str() {
                "enable" => doc.set_enabled(&id, true),
                "disable" => doc.set_enabled(&id, false),
                _ => doc.remove(&id),
            })
        }
        "move" => {
            let id = text(args.next())?;
            let position = text(args.next())?.parse().map_err(|_| usage())?;
            edit(root, |doc| doc.move_to(&id, position))
        }
        "preview" => preview(root, args).await,
        "explain" => {
            let id: u64 = text(args.next())?.parse().map_err(|_| usage())?;
            explain(root, id).await
        }
        "state" => state(root).await,
        "confirm" => confirm(root, args.next().is_some_and(|a| a == "--dry-run")).await,
        _ => Err(usage()),
    }
}

fn list_rules(root: &Path, json: bool) -> Result<(), Error> {
    let doc = collection::ruleset(root)?;
    if json {
        println!("{}", serde_json::to_string(&doc.entries()).map_err(other)?);
        return Ok(());
    }
    for entry in doc.entries() {
        println!(
            "{:?} {} {} {} {} {}",
            entry.kind,
            entry.position,
            entry.id,
            if entry.enabled { "enabled" } else { "disabled" },
            if entry.match_any { "any" } else { "all" },
            entry.name
        );
    }
    Ok(())
}

fn export(root: &Path, target: Option<PathBuf>) -> Result<(), Error> {
    let json = collection::ruleset(root)?.to_json().map_err(other)?;
    match target {
        None => println!("{json}"),
        Some(path) => {
            let mut file = fs::File::options()
                .write(true)
                .create_new(true)
                .open(&path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            println!("Exported rules to {}", path.display());
        }
    }
    Ok(())
}

fn parse_any(bytes: &[u8]) -> Result<(RuleDocument, String), Error> {
    match document::parse(bytes) {
        Ok(parsed) => {
            let note = parsed
                .migrated_from
                .map_or_else(String::new, |v| format!("migrated from schema {v}"));
            Ok((parsed.document, note))
        }
        Err(error) => match collection::simple_rules(bytes) {
            Some(doc) => Ok((doc, "converted from desktop rule editor bundle".into())),
            None => Err(invalid(error.to_string())),
        },
    }
}

fn import(root: &Path, path: &Path, dry_run: bool) -> Result<(), Error> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > document::MAX_DOCUMENT_BYTES as u64 {
        return Err(invalid("rule import must be a regular file up to 1 MiB"));
    }
    let (incoming, note) = parse_any(&fs::read(path)?)?;
    let errors = incoming.validate();
    if !errors.is_empty() {
        for error in &errors {
            eprintln!("invalid: {error}");
        }
        return Err(invalid(format!("{} invalid rule entries", errors.len())));
    }
    let _guard = collection::Guard::acquire(root, collection::RULESET_LOCK)?;
    let current = collection::ruleset(root)?;
    if !note.is_empty() {
        println!("note: {note}");
    }
    for line in document::diff(&current, &incoming) {
        println!("{line}");
    }
    if dry_run {
        println!("Dry run: no changes written");
        return Ok(());
    }
    write_ruleset(root, &current, &incoming)?;
    println!("Imported {} rules", incoming.entries().len());
    Ok(())
}

fn write_ruleset(root: &Path, previous: &RuleDocument, next: &RuleDocument) -> Result<(), Error> {
    let stage = |name: &str, doc: &RuleDocument| -> Result<(), Error> {
        let mut file = tempfile::NamedTempFile::new_in(root)?;
        file.write_all(doc.to_json().map_err(other)?.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(root.join(name)).map_err(|e| e.error)?;
        Ok(())
    };
    stage(collection::RULESET_PREV, previous)?;
    stage(collection::RULESET, next)
}

fn rollback(root: &Path) -> Result<(), Error> {
    let _guard = collection::Guard::acquire(root, collection::RULESET_LOCK)?;
    let prev = root.join(collection::RULESET_PREV);
    if !prev.exists() {
        return Err(invalid("no previous rule document to restore"));
    }
    let (restored, _) = parse_any(&fs::read(&prev)?)?;
    let errors = restored.validate();
    if !errors.is_empty() {
        return Err(invalid(errors.join("; ")));
    }
    let current = collection::ruleset(root)?;
    for line in document::diff(&current, &restored) {
        println!("{line}");
    }
    write_ruleset(root, &current, &restored)?;
    println!("Restored previous rules");
    Ok(())
}

fn edit(
    root: &Path,
    change: impl FnOnce(&mut RuleDocument) -> Result<(), jd_download::collection::CollectionError>,
) -> Result<(), Error> {
    let _guard = collection::Guard::acquire(root, collection::RULESET_LOCK)?;
    let current = collection::ruleset(root)?;
    let mut next = current.clone();
    change(&mut next).map_err(other)?;
    let errors = next.validate();
    if !errors.is_empty() {
        return Err(invalid(errors.join("; ")));
    }
    for line in document::diff(&current, &next) {
        println!("{line}");
    }
    write_ruleset(root, &current, &next)
}

fn verdict_line(pass: &str, verdict: &Verdict) -> String {
    match verdict {
        Verdict::Allowed => format!("{pass}: allowed"),
        Verdict::Rejected(reason) => format!("{pass}: rejected ({reason})"),
        Verdict::Filtered(entry) => format!(
            "{pass}: filtered by {} [{}]{}",
            entry.rule_name,
            entry.rule_id,
            entry
                .reason
                .as_deref()
                .map_or_else(String::new, |r| format!(" ({r})"))
        ),
    }
}

fn trace_lines(trace: &[RuleApplication]) -> Vec<String> {
    trace
        .iter()
        .map(|app| {
            let checks = app
                .checks
                .iter()
                .map(|c| format!("{} {:?} {}", c.field, c.verdict, c.detail))
                .collect::<Vec<_>>()
                .join("; ");
            let actions = app
                .actions
                .iter()
                .filter(|a| a.applied)
                .map(|a| format!("{}={}", a.field, a.value))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "packagizer {} [{}]: {}{}{} ({checks})",
                app.rule_name,
                app.rule_id,
                if app.matched {
                    "matched"
                } else {
                    "not matched"
                },
                if actions.is_empty() {
                    String::new()
                } else {
                    format!(" -> {actions}")
                },
                if app.stopped_after { ", stop" } else { "" }
            )
        })
        .collect()
}

pub(crate) fn describe(placement: &collection::Placement) -> String {
    let show = |p: &Option<PathBuf>| {
        p.as_ref()
            .map_or_else(|| "-".into(), |p| p.display().to_string())
    };
    format!(
        "result package={} folder={} filename={} priority={} extraction={} auto_confirm={}",
        placement.package.as_deref().unwrap_or("-"),
        show(&placement.folder),
        show(&placement.filename),
        placement.priority,
        placement
            .extraction
            .map_or("default", |on| if on { "on" } else { "off" }),
        placement.auto_confirm
    )
}

fn explanation(
    rules: &Rules,
    url: &Url,
    known: Option<&Facts>,
    bypass: Option<&str>,
) -> Result<Vec<String>, Error> {
    let mut lines = vec![format!("url {url}")];
    if let Some(f) = known {
        lines.push(format!(
            "facts name={} size={} available={}",
            f.filename.as_deref().unwrap_or("?"),
            f.size.map_or_else(|| "?".into(), |s| s.to_string()),
            f.available
        ));
    } else {
        lines.push("facts unknown (run check for the file pass)".into());
    }
    let url_verdict = rules.filter(url)?;
    lines.push(verdict_line("url pass", &url_verdict));
    if !matches!(url_verdict, Verdict::Allowed) {
        return Ok(lines);
    }
    if known.is_some() {
        let link = collection::known_link(url, known, bypass)?;
        let file_verdict = rules.filter_file(&link);
        lines.push(verdict_line("file pass", &file_verdict));
        if !matches!(file_verdict, Verdict::Allowed) {
            return Ok(lines);
        }
    }
    let placement = rules.place_known(url, known)?;
    lines.extend(trace_lines(&placement.trace));
    lines.push(describe(&placement));
    Ok(lines)
}

fn lookup_lines(lookup: &Lookup, own: Option<u64>) -> Vec<String> {
    let skip = |m: &identity::Match| m.place == Place::Inbox && Some(m.reference) == own;
    let mut out = Vec::new();
    for m in lookup.strong.iter().filter(|m| !skip(m)) {
        out.push(format!("duplicate {}", m.reason));
    }
    for m in lookup.hints.iter().filter(|m| !skip(m)) {
        out.push(format!("hint {}", m.reason));
    }
    out
}

async fn preview(root: &Path, mut args: impl Iterator<Item = OsString>) -> Result<(), Error> {
    let url = Url::parse(&text(args.next())?).map_err(|_| Error::Url)?;
    let mut known = Facts {
        available: true,
        ..Facts::default()
    };
    let mut any = false;
    while let Some(flag) = args.next() {
        let value = text(args.next())?;
        any = true;
        match flag.to_str() {
            Some("--name") => known.filename = Some(value),
            Some("--size") => known.size = Some(value.parse().map_err(|_| usage())?),
            Some("--available") => known.available = value == "true",
            _ => return Err(usage()),
        }
    }
    let rules = Rules::load(root).await?;
    let known = any.then_some(known);
    for line in explanation(&rules, &url, known.as_ref(), None)? {
        println!("{line}");
    }
    let snapshot = snapshot(root).await?;
    for line in lookup_lines(
        &snapshot.index.lookup(&evidence(&url, known.as_ref())),
        None,
    ) {
        println!("{line}");
    }
    Ok(())
}

async fn explain(root: &Path, id: u64) -> Result<(), Error> {
    let snapshot = snapshot(root).await?;
    let index = usize::try_from(id.saturating_sub(1)).map_err(|_| usage())?;
    let url = snapshot
        .inbox
        .get(index)
        .filter(|_| id > 0)
        .ok_or_else(|| invalid("unknown link"))?;
    let known = snapshot.facts.get(url.as_str());
    let bypasses = collection::facts(root)
        .await?
        .bypasses()
        .await
        .map_err(other)?;
    for entry in snapshot.filtered.iter().filter(|e| e.url == url.as_str()) {
        println!(
            "listed in filtered ({}) by {}",
            entry.pass.as_deref().unwrap_or("url"),
            entry.rule_name
        );
    }
    let rules = Rules::load(root).await?;
    let bypass = bypasses.get(url.as_str()).map(String::as_str);
    for line in explanation(&rules, url, known, bypass)? {
        println!("{line}");
    }
    let lookup = snapshot.index.lookup(&evidence(url, known));
    for line in lookup_lines(&lookup, Some(id)) {
        println!("{line}");
    }
    Ok(())
}

#[derive(Serialize)]
struct InboxRow<'a> {
    id: u64,
    url: &'a str,
    facts: Option<&'a Facts>,
    filtered: Option<&'a Filtered>,
    identities: Vec<identity::Identity>,
    duplicates: Vec<identity::Match>,
    hints: Vec<identity::Match>,
}

#[derive(Serialize)]
struct StateView<'a> {
    schema: u32,
    inbox: Vec<InboxRow<'a>>,
    filtered: &'a [Filtered],
    records: &'a [Record],
    rules: Vec<document::Entry>,
}

async fn state(root: &Path) -> Result<(), Error> {
    let snapshot = snapshot(root).await?;
    let mut inbox = Vec::with_capacity(snapshot.inbox.len());
    for (position, url) in snapshot.inbox.iter().enumerate() {
        let id = position as u64 + 1;
        let known = snapshot.facts.get(url.as_str());
        let ev = evidence(url, known);
        let lookup = snapshot.index.lookup(&ev);
        let own = |m: &identity::Match| !(m.place == Place::Inbox && m.reference == id);
        inbox.push(InboxRow {
            id,
            url: url.as_str(),
            facts: known,
            filtered: snapshot.filtered.iter().find(|e| e.url == url.as_str()),
            identities: identity::identities(&ev),
            duplicates: lookup.strong.into_iter().filter(own).collect(),
            hints: lookup.hints.into_iter().filter(own).collect(),
        });
    }
    let view = StateView {
        schema: STATE_SCHEMA,
        inbox,
        filtered: &snapshot.filtered,
        records: snapshot.index.records(),
        rules: collection::ruleset(root)?.entries(),
    };
    println!("{}", serde_json::to_string(&view).map_err(other)?);
    Ok(())
}

async fn confirm(root: &Path, dry_run: bool) -> Result<(), Error> {
    let snapshot = snapshot(root).await?;
    let rules = Rules::load(root).await?;
    let blocked = collection::filtered_urls(&snapshot.filtered);
    let mut eligible = Vec::new();
    for (position, url) in snapshot.inbox.iter().enumerate() {
        let id = position as u64 + 1;
        let Some(known) = snapshot.facts.get(url.as_str()).filter(|f| f.available) else {
            continue;
        };
        if blocked.contains(url.as_str()) {
            continue;
        }
        let lookup = snapshot.index.lookup(&evidence(url, Some(known)));
        if lookup
            .strong
            .iter()
            .any(|m| !(m.place == Place::Inbox && m.reference == id))
        {
            continue;
        }
        if rules.place_known(url, Some(known))?.auto_confirm {
            eligible.push(id);
        }
    }
    println!("Auto-confirm eligible {}", eligible.len());
    if dry_run || eligible.is_empty() {
        return Ok(());
    }
    for chunk in eligible.chunks(CONFIRM_BATCH) {
        let selection = chunk
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        Box::pin(crate::queued::locked_with(
            root,
            crate::commands::Command::Promote {
                selection,
                package: None,
            },
            None,
        ))
        .await?;
    }
    Ok(())
}
