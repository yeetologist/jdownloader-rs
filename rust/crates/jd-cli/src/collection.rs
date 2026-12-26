use crate::Error;
use jd_download::collection::{
    AutoConfirmMode, AvailabilityStatus, CollectedLink, ExtractionPref, LinkOrigin, Priority,
    SizeInfo, TrustState,
    conditions::{RuleConditions, TextCondition, TextOp},
    document::{self, RuleDocument},
    engine::{FilterDecision, RuleApplication, RuleEngine},
    facts::{FactStore, Facts},
    rules::{DenyFilterRule, PackagizerAction, PackagizerRule, RuleSet},
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use url::Url;

const RULES: &str = "collection-rules.json";
const LEGACY: &str = "legacy-import.db";
const FILTERED: &str = "filtered-links.json";
const FILTERED_LOCK: &str = "filtered-links.lock";
pub(crate) const RULESET: &str = "collection-ruleset.json";
pub(crate) const RULESET_PREV: &str = "collection-ruleset.prev.json";
const FACTS: &str = "collection.db";
const RULES_VERSION: u32 = 1;
const MAX_FILTERED: usize = 2_000;
const MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    schema_version: u32,
    rules: Vec<UiRule>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Packagizer,
    DenyFilter,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Op {
    Exact,
    Contains,
    StartsWith,
    EndsWith,
    Wildcard,
}

#[derive(Deserialize)]
struct UiRule {
    id: String,
    name: String,
    kind: Kind,
    enabled: bool,
    op: Op,
    pattern: String,
    package_name: String,
    folder: String,
    rename: String,
    priority: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Filtered {
    pub(crate) url: String,
    pub(crate) rule_id: String,
    pub(crate) rule_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pass: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) reason: Option<String>,
}

pub(crate) struct Rules {
    engine: Option<RuleEngine>,
    accept: Option<RuleEngine>,
}

pub(crate) enum Verdict {
    Allowed,
    Filtered(Filtered),
    Rejected(String),
}

pub(crate) struct Placement {
    pub(crate) package: Option<String>,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) filename: Option<PathBuf>,
    pub(crate) priority: i32,
    pub(crate) extraction: Option<bool>,
    pub(crate) auto_confirm: bool,
    pub(crate) trace: Vec<RuleApplication>,
}

fn invalid(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::from(io::Error::new(io::ErrorKind::InvalidData, error))
}

fn read_bounded(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(meta) if !meta.is_file() || meta.len() > MAX_BYTES => {
            Err(io::ErrorKind::InvalidData.into())
        }
        Ok(_) => fs::read(path).map(Some),
    }
}

fn condition(op: Op, pattern: &str) -> TextCondition {
    match op {
        Op::Exact => TextCondition::new(TextOp::Exact, pattern),
        Op::Contains => TextCondition::new(TextOp::Contains, pattern),
        Op::StartsWith => TextCondition::new(TextOp::StartsWith, pattern),
        Op::EndsWith => TextCondition::new(TextOp::EndsWith, pattern),
        Op::Wildcard => {
            let mut expr = String::from("^");
            for c in pattern.chars() {
                match c {
                    '*' => expr.push_str(".*"),
                    '?' => expr.push('.'),
                    other => expr.push_str(&regex_escape(other)),
                }
            }
            expr.push('$');
            TextCondition::new(TextOp::Regex, expr)
        }
    }
}

fn regex_escape(c: char) -> String {
    if c.is_ascii_alphanumeric() || !c.is_ascii() {
        c.to_string()
    } else {
        format!("\\{c}")
    }
}

fn convert(bundle: Bundle) -> Result<RuleSet, Error> {
    if bundle.schema_version != RULES_VERSION {
        return Err(io::Error::from(io::ErrorKind::InvalidData).into());
    }
    let mut set = RuleSet::default();
    for rule in bundle.rules {
        let enabled = rule.enabled && !rule.pattern.trim().is_empty();
        let conditions = RuleConditions {
            source_url: Some(condition(rule.op, &rule.pattern)),
            ..RuleConditions::default()
        };
        match rule.kind {
            Kind::DenyFilter => set.deny_filters.push(DenyFilterRule {
                id: rule.id,
                name: rule.name,
                enabled,
                conditions,
            }),
            Kind::Packagizer => {
                let text = |value: String| (!value.trim().is_empty()).then_some(value);
                set.packagizer.push(PackagizerRule {
                    id: rule.id,
                    name: rule.name,
                    enabled,
                    stop_after_this_rule: false,
                    conditions,
                    action: PackagizerAction {
                        package_name: text(rule.package_name),
                        download_folder: text(rule.folder),
                        filename: text(rule.rename),
                        priority: (rule.priority != 0).then(|| Priority::from_i32(rule.priority)),
                        ..PackagizerAction::default()
                    },
                });
            }
        }
    }
    Ok(set)
}

fn link(url: &Url) -> Result<CollectedLink, Error> {
    let mut link = CollectedLink::from_url(url, LinkOrigin::ManualPaste).map_err(invalid)?;
    link.source_urls = vec![
        format!("{}{}", url.host_str().unwrap_or_default(), url.path()),
        url.to_string(),
    ];
    Ok(link)
}

impl Rules {
    pub(crate) async fn load(root: &Path) -> Result<Self, Error> {
        let mut set = match read_bounded(&root.join(RULES))? {
            Some(bytes) => convert(serde_json::from_slice(&bytes).map_err(invalid)?)?,
            None => RuleSet::default(),
        };
        let mut accept = RuleSet::default();
        if root.join(LEGACY).exists() {
            let stored = jd_download::legacy_import::list_rules(root)
                .await
                .map_err(|e| io::Error::other(format!("{e:?}")))?;
            for rule in stored.into_iter().filter(|r| r.enabled) {
                imported(&rule, &mut set, &mut accept)?;
            }
        }
        let (advanced, exceptions) = ruleset(root)?.rule_sets();
        set.packagizer.extend(advanced.packagizer);
        set.deny_filters.extend(advanced.deny_filters);
        accept.deny_filters.extend(exceptions.deny_filters);
        set.deny_filters.retain(|rule| rule.enabled);
        set.packagizer.retain(|rule| rule.enabled);
        let compile = |set: &RuleSet| -> Result<Option<RuleEngine>, Error> {
            if set.deny_filters.is_empty() && set.packagizer.is_empty() {
                return Ok(None);
            }
            RuleEngine::compile(set).map(Some).map_err(invalid)
        };
        Ok(Self {
            engine: compile(&set)?,
            accept: compile(&accept)?,
        })
    }

    pub(crate) fn filter(&self, url: &Url) -> Result<Verdict, Error> {
        let Some(engine) = &self.engine else {
            return Ok(Verdict::Allowed);
        };
        let link = link(url)?;
        if let Some(accept) = &self.accept
            && matches!(accept.drop_by_url(&link), FilterDecision::Filtered { .. })
        {
            return Ok(Verdict::Allowed);
        }
        Ok(match engine.drop_by_url(&link) {
            FilterDecision::Allowed => Verdict::Allowed,
            FilterDecision::RejectedMandatory { reason } => Verdict::Rejected(reason),
            FilterDecision::Filtered {
                rule_id, rule_name, ..
            } => Verdict::Filtered(Filtered {
                url: url.to_string(),
                rule_id,
                rule_name,
                pass: None,
                reason: None,
            }),
        })
    }

    pub(crate) fn place_known(&self, url: &Url, known: Option<&Facts>) -> Result<Placement, Error> {
        let mut link = known_link(url, known, None)?;
        let filename = link.filename.clone();
        let mut trace = Vec::new();
        if let Some(engine) = &self.engine {
            trace = engine.run_by_url(&mut link);
            if known.is_some() {
                trace.extend(engine.run_by_file(&mut link));
            }
        }
        Ok(Placement {
            package: link.package_name,
            folder: link.download_folder.map(PathBuf::from),
            filename: link
                .filename
                .filter(|name| Some(name) != filename.as_ref())
                .map(PathBuf::from),
            priority: link.priority.as_i32(),
            extraction: match link.extraction {
                ExtractionPref::Enable => Some(true),
                ExtractionPref::Disable => Some(false),
                ExtractionPref::Inherit => None,
            },
            auto_confirm: link.auto_confirm != AutoConfirmMode::Disabled,
            trace,
        })
    }

    pub(crate) fn filter_file(&self, link: &CollectedLink) -> Verdict {
        let Some(engine) = &self.engine else {
            return Verdict::Allowed;
        };
        if let Some(accept) = &self.accept
            && matches!(accept.drop_by_file(link), FilterDecision::Filtered { .. })
        {
            return Verdict::Allowed;
        }
        match engine.drop_by_file(link) {
            FilterDecision::Allowed => Verdict::Allowed,
            FilterDecision::RejectedMandatory { reason } => Verdict::Rejected(reason),
            FilterDecision::Filtered {
                rule_id,
                rule_name,
                checks,
            } => Verdict::Filtered(Filtered {
                url: link.sanitized_url.clone(),
                rule_id,
                rule_name,
                pass: Some("file".into()),
                reason: Some(
                    checks
                        .iter()
                        .map(|c| format!("{} {:?}: {}", c.field, c.verdict, c.detail))
                        .collect::<Vec<_>>()
                        .join("; "),
                ),
            }),
        }
    }
}

pub(crate) fn known_link(
    url: &Url,
    known: Option<&Facts>,
    bypass: Option<&str>,
) -> Result<CollectedLink, Error> {
    let mut link = link(url)?;
    link.sanitized_url = url.to_string();
    link.restored_bypass_filter = bypass.map(str::to_owned);
    if let Some(facts) = known {
        if let Some(name) = facts.filename.as_deref().filter(|n| !n.trim().is_empty()) {
            link.filename = Some(name.to_owned());
            link.extension = jd_download::collection::extract_extension(name);
        }
        link.size = facts.size.map_or(SizeInfo::Unknown, SizeInfo::Verified);
        (link.status, link.trust) = if facts.available {
            (AvailabilityStatus::Online, TrustState::Trusted)
        } else {
            (AvailabilityStatus::Offline, TrustState::Untrusted)
        };
    }
    Ok(link)
}

pub(crate) fn ruleset(root: &Path) -> Result<RuleDocument, Error> {
    let Some(bytes) = read_bounded(&root.join(RULESET))? else {
        return Ok(RuleDocument::new());
    };
    let parsed = document::parse(&bytes).map_err(invalid)?;
    let errors = parsed.document.validate();
    if !errors.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, errors.join("; ")).into());
    }
    Ok(parsed.document)
}

pub(crate) async fn facts(root: &Path) -> Result<FactStore, Error> {
    FactStore::open(&root.join(FACTS))
        .await
        .map_err(|e| io::Error::other(e.to_string()).into())
}

pub(crate) const FILTERED_LOCK_NAME: &str = FILTERED_LOCK;
pub(crate) const RULESET_LOCK: &str = "collection-ruleset.lock";

pub(crate) async fn extraction_prefs(root: &Path) -> std::collections::HashMap<u64, bool> {
    if !root.join(FACTS).exists() {
        return std::collections::HashMap::new();
    }
    match facts(root).await {
        Ok(store) => store.extractions().await.unwrap_or_default(),
        Err(_) => std::collections::HashMap::new(),
    }
}

pub(crate) async fn extraction_pref(root: &Path, job: u64) -> Option<bool> {
    if !root.join(FACTS).exists() {
        return None;
    }
    facts(root).await.ok()?.extraction(job).await.ok().flatten()
}

pub(crate) struct Guard {
    _lock: fs::File,
}

impl Guard {
    pub(crate) fn acquire(root: &Path, name: &str) -> Result<Self, Error> {
        let file = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(name))?;
        file.lock()?;
        Ok(Self { _lock: file })
    }
}

pub(crate) fn simple_rules(bytes: &[u8]) -> Option<RuleDocument> {
    let set = convert(serde_json::from_slice(bytes).ok()?).ok()?;
    Some(RuleDocument {
        packagizer: set.packagizer,
        deny_filters: set.deny_filters,
        ..RuleDocument::new()
    })
}

pub(crate) fn filtered_urls(entries: &[Filtered]) -> std::collections::HashSet<&str> {
    entries.iter().map(|e| e.url.as_str()).collect()
}

fn now_secs() -> u64 {
    std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(0, |d| d.as_secs())
}

pub(crate) async fn file_pass(
    root: &Path,
    url: &Url,
    info: &jd_download::metadata::Metadata,
) -> Result<Vec<String>, Error> {
    let store = facts(root).await?;
    let known = Facts {
        filename: info.filename().map(str::to_owned),
        size: info.length,
        available: info.available,
        sha256: None,
        checked_at: now_secs(),
    };
    let fail = |e: jd_download::collection::facts::Error| io::Error::other(e.to_string());
    store.record(url.as_str(), &known).await.map_err(fail)?;
    let bypass = store.bypasses().await.map_err(fail)?.remove(url.as_str());
    let rules = Rules::load(root).await?;
    let link = known_link(url, Some(&known), bypass.as_deref())?;
    let mut lines = Vec::new();
    match rules.filter_file(&link) {
        Verdict::Filtered(entry) => {
            lines.push(format!(
                "filtered pass=file rule={} reason={}",
                entry.rule_name,
                entry.reason.as_deref().unwrap_or_default()
            ));
            let _guard = Guard::acquire(root, FILTERED_LOCK)?;
            let mut entries = filtered(root)?;
            if !entries.iter().any(|e| e.url == entry.url) {
                entries.push(entry);
                save_filtered(root, &entries)?;
            }
        }
        Verdict::Rejected(reason) => lines.push(format!("rejected pass=file {reason}")),
        Verdict::Allowed => {
            let placement = rules.place_known(url, Some(&known))?;
            if placement.trace.iter().any(|t| t.matched) {
                lines.push(crate::collection_cli::describe(&placement));
            }
        }
    }
    Ok(lines)
}

pub(crate) fn filtered(root: &Path) -> Result<Vec<Filtered>, Error> {
    Ok(match read_bounded(&root.join(FILTERED))? {
        Some(bytes) => serde_json::from_slice(&bytes).map_err(invalid)?,
        None => Vec::new(),
    })
}

pub(crate) fn save_filtered(root: &Path, entries: &[Filtered]) -> Result<(), Error> {
    let start = entries.len().saturating_sub(MAX_FILTERED);
    let bytes = serde_json::to_vec(&entries[start..]).map_err(invalid)?;
    let path = root.join(FILTERED);
    let staged = root.join(format!("{FILTERED}.tmp"));
    fs::write(&staged, bytes)?;
    fs::rename(staged, path)?;
    Ok(())
}

#[derive(Deserialize)]
struct ImportedCondition {
    pattern: String,
    regex: bool,
    #[serde(rename = "match")]
    kind: String,
}

#[derive(Deserialize)]
struct ImportedRule {
    #[serde(default)]
    accept: bool,
    #[serde(default)]
    stop_after: bool,
    filename: Option<ImportedCondition>,
    host: Option<ImportedCondition>,
    source: Option<ImportedCondition>,
    package_name: Option<String>,
    priority: Option<i32>,
}

fn java_condition(condition: Option<ImportedCondition>) -> Option<TextCondition> {
    let c = condition?;
    let equals = c.kind.starts_with("equals");
    let expr = if c.regex {
        if equals {
            format!("^(?:{})$", c.pattern)
        } else {
            c.pattern
        }
    } else {
        jd_download::collection::conditions::wildcard_to_regex(&c.pattern, equals)
    };
    let mut text = TextCondition::new(TextOp::Regex, expr);
    text.negate = c.kind.ends_with("_not");
    Some(text)
}

fn imported(
    stored: &jd_download::legacy_import::StoredRule,
    set: &mut RuleSet,
    accept: &mut RuleSet,
) -> Result<(), Error> {
    let rule: ImportedRule = serde_json::from_str(&stored.rule_json).map_err(invalid)?;
    let conditions = RuleConditions {
        filename: java_condition(rule.filename),
        host: java_condition(rule.host),
        source_url: java_condition(rule.source),
        ..RuleConditions::default()
    };
    if conditions.filename.is_none() && conditions.host.is_none() && conditions.source_url.is_none()
    {
        return Ok(());
    }
    let id = format!("legacy-{}", stored.id);
    match stored.rule_kind.as_str() {
        "filter" => {
            let filter = DenyFilterRule {
                id,
                name: stored.name.clone(),
                enabled: true,
                conditions,
            };
            if rule.accept {
                accept.deny_filters.push(filter);
            } else {
                set.deny_filters.push(filter);
            }
        }
        _ => set.packagizer.push(PackagizerRule {
            id,
            name: stored.name.clone(),
            enabled: true,
            stop_after_this_rule: rule.stop_after,
            conditions,
            action: PackagizerAction {
                package_name: rule.package_name.filter(|n| !n.trim().is_empty()),
                priority: rule.priority.filter(|p| *p != 0).map(Priority::from_i32),
                ..PackagizerAction::default()
            },
        }),
    }
    Ok(())
}
