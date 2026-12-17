use crate::Error;
use jd_download::collection::{
    CollectedLink, LinkOrigin, Priority,
    conditions::{RuleConditions, TextCondition, TextOp},
    engine::{FilterDecision, RuleEngine},
    rules::{DenyFilterRule, PackagizerAction, PackagizerRule, RuleSet},
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use url::Url;

const RULES: &str = "collection-rules.json";
const FILTERED: &str = "filtered-links.json";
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
}

pub(crate) struct Rules(Option<RuleEngine>);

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
    link.source_urls = vec![format!(
        "{}{}",
        url.host_str().unwrap_or_default(),
        url.path()
    )];
    Ok(link)
}

impl Rules {
    pub(crate) fn load(root: &Path) -> Result<Self, Error> {
        let Some(bytes) = read_bounded(&root.join(RULES))? else {
            return Ok(Self(None));
        };
        let bundle: Bundle = serde_json::from_slice(&bytes).map_err(invalid)?;
        let mut set = convert(bundle)?;
        set.deny_filters.retain(|rule| rule.enabled);
        set.packagizer.retain(|rule| rule.enabled);
        Ok(Self(Some(RuleEngine::compile(&set).map_err(invalid)?)))
    }

    pub(crate) fn filter(&self, url: &Url) -> Result<Verdict, Error> {
        let Some(engine) = &self.0 else {
            return Ok(Verdict::Allowed);
        };
        Ok(match engine.drop_by_url(&link(url)?) {
            FilterDecision::Allowed => Verdict::Allowed,
            FilterDecision::RejectedMandatory { reason } => Verdict::Rejected(reason),
            FilterDecision::Filtered {
                rule_id, rule_name, ..
            } => Verdict::Filtered(Filtered {
                url: url.to_string(),
                rule_id,
                rule_name,
            }),
        })
    }

    pub(crate) fn place(&self, url: &Url) -> Result<Placement, Error> {
        let mut link = link(url)?;
        let filename = link.filename.clone();
        if let Some(engine) = &self.0 {
            engine.run_by_url(&mut link);
        }
        Ok(Placement {
            package: link.package_name,
            folder: link.download_folder.map(PathBuf::from),
            filename: link
                .filename
                .filter(|name| Some(name) != filename.as_ref())
                .map(PathBuf::from),
            priority: link.priority.as_i32(),
        })
    }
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
