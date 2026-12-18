use crate::collection::{
    CollectionError,
    rules::{
        DenyFilterRule, PackagizerAction, PackagizerRule, RULE_BUNDLE_VERSION, RuleBundle, RuleSet,
    },
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const DOCUMENT_VERSION: u32 = 2;
pub const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;
pub const MAX_RULES: usize = 512;
const MAX_TEMPLATE_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    Packagizer,
    Deny,
    Accept,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleDocument {
    pub schema_version: u32,
    #[serde(default)]
    pub packagizer: Vec<PackagizerRule>,
    #[serde(default)]
    pub deny_filters: Vec<DenyFilterRule>,
    #[serde(default)]
    pub accept_filters: Vec<DenyFilterRule>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    pub document: RuleDocument,
    pub migrated_from: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub kind: RuleKind,
    pub position: usize,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub match_any: bool,
}

#[derive(Deserialize)]
struct Version {
    schema_version: u32,
}

fn json_error(error: &serde_json::Error) -> CollectionError {
    CollectionError::InvalidJson(error.to_string())
}

pub fn parse(bytes: &[u8]) -> Result<Parsed, CollectionError> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(CollectionError::LimitExceeded("rule document size"));
    }
    let version: Version = serde_json::from_slice(bytes).map_err(|e| json_error(&e))?;
    match version.schema_version {
        DOCUMENT_VERSION => Ok(Parsed {
            document: serde_json::from_slice(bytes).map_err(|e| json_error(&e))?,
            migrated_from: None,
        }),
        RULE_BUNDLE_VERSION => {
            let old: RuleBundle = serde_json::from_slice(bytes).map_err(|e| json_error(&e))?;
            Ok(Parsed {
                document: RuleDocument {
                    schema_version: DOCUMENT_VERSION,
                    packagizer: old.packagizer,
                    deny_filters: old.deny_filters,
                    accept_filters: Vec::new(),
                },
                migrated_from: Some(RULE_BUNDLE_VERSION),
            })
        }
        other => Err(CollectionError::UnsupportedSchemaVersion(other)),
    }
}

fn template_errors(rule: &PackagizerRule, errors: &mut Vec<String>) {
    let action: &PackagizerAction = &rule.action;
    for (field, value) in [
        ("package_name", &action.package_name),
        ("package_key", &action.package_key),
        ("download_folder", &action.download_folder),
        ("filename", &action.filename),
        ("comment", &action.comment),
    ] {
        if value.as_ref().is_some_and(|v| v.len() > MAX_TEMPLATE_BYTES) {
            errors.push(format!("packagizer {}: {field} template too long", rule.id));
        }
    }
}

impl RuleDocument {
    #[must_use]
    pub fn new() -> Self {
        Self {
            schema_version: DOCUMENT_VERSION,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.schema_version != DOCUMENT_VERSION {
            errors.push(format!(
                "unsupported schema_version {}",
                self.schema_version
            ));
        }
        for (kind, len) in [
            ("packagizer", self.packagizer.len()),
            ("deny_filters", self.deny_filters.len()),
            ("accept_filters", self.accept_filters.len()),
        ] {
            if len > MAX_RULES {
                errors.push(format!("{kind}: more than {MAX_RULES} rules"));
            }
        }
        let mut ids = HashSet::new();
        for rule in &self.packagizer {
            if let Err(error) = rule.validate() {
                errors.push(format!("packagizer {}: {error}", rule.id));
            }
            template_errors(rule, &mut errors);
            if !ids.insert(rule.id.as_str()) {
                errors.push(format!("duplicate rule id {}", rule.id));
            }
        }
        for (kind, list) in [
            ("deny", &self.deny_filters),
            ("accept", &self.accept_filters),
        ] {
            for rule in list {
                if let Err(error) = rule.validate() {
                    errors.push(format!("{kind} {}: {error}", rule.id));
                }
                if !ids.insert(rule.id.as_str()) {
                    errors.push(format!("duplicate rule id {}", rule.id));
                }
            }
        }
        errors
    }

    #[must_use]
    pub fn entries(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        for (position, rule) in self.packagizer.iter().enumerate() {
            out.push(Entry {
                kind: RuleKind::Packagizer,
                position: position + 1,
                id: rule.id.clone(),
                name: rule.name.clone(),
                enabled: rule.enabled,
                match_any: rule.conditions.match_any,
            });
        }
        for (kind, list) in [
            (RuleKind::Deny, &self.deny_filters),
            (RuleKind::Accept, &self.accept_filters),
        ] {
            for (position, rule) in list.iter().enumerate() {
                out.push(Entry {
                    kind,
                    position: position + 1,
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    enabled: rule.enabled,
                    match_any: rule.conditions.match_any,
                });
            }
        }
        out
    }

    #[must_use]
    pub fn rule_sets(&self) -> (RuleSet, RuleSet) {
        let active = |list: &[DenyFilterRule]| -> Vec<DenyFilterRule> {
            list.iter().filter(|r| r.enabled).cloned().collect()
        };
        (
            RuleSet {
                packagizer: self
                    .packagizer
                    .iter()
                    .filter(|r| r.enabled)
                    .cloned()
                    .collect(),
                deny_filters: active(&self.deny_filters),
            },
            RuleSet {
                packagizer: Vec::new(),
                deny_filters: active(&self.accept_filters),
            },
        )
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), CollectionError> {
        if let Some(rule) = self.packagizer.iter_mut().find(|r| r.id == id) {
            rule.enabled = enabled;
            return Ok(());
        }
        let rule = self
            .deny_filters
            .iter_mut()
            .chain(self.accept_filters.iter_mut())
            .find(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        rule.enabled = enabled;
        Ok(())
    }

    pub fn move_to(&mut self, id: &str, position: usize) -> Result<(), CollectionError> {
        fn shift<T>(list: &mut Vec<T>, from: usize, position: usize) {
            let item = list.remove(from);
            let to = position.saturating_sub(1).min(list.len());
            list.insert(to, item);
        }
        if let Some(from) = self.packagizer.iter().position(|r| r.id == id) {
            shift(&mut self.packagizer, from, position);
            return Ok(());
        }
        for list in [&mut self.deny_filters, &mut self.accept_filters] {
            if let Some(from) = list.iter().position(|r| r.id == id) {
                shift(list, from, position);
                return Ok(());
            }
        }
        Err(CollectionError::RuleNotFound(id.to_owned()))
    }

    pub fn remove(&mut self, id: &str) -> Result<(), CollectionError> {
        let before = self.packagizer.len() + self.deny_filters.len() + self.accept_filters.len();
        self.packagizer.retain(|r| r.id != id);
        self.deny_filters.retain(|r| r.id != id);
        self.accept_filters.retain(|r| r.id != id);
        if before == self.packagizer.len() + self.deny_filters.len() + self.accept_filters.len() {
            return Err(CollectionError::RuleNotFound(id.to_owned()));
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, CollectionError> {
        serde_json::to_string_pretty(self).map_err(|e| json_error(&e))
    }
}

#[must_use]
pub fn diff(old: &RuleDocument, new: &RuleDocument) -> Vec<String> {
    let before = old.entries();
    let after = new.entries();
    let mut lines = Vec::new();
    for entry in &after {
        match before
            .iter()
            .find(|b| b.id == entry.id && b.kind == entry.kind)
        {
            None => lines.push(format!("+ {:?} {} {}", entry.kind, entry.id, entry.name)),
            Some(previous) if previous != entry => lines.push(format!(
                "~ {:?} {} {} (position {} -> {}, enabled {} -> {})",
                entry.kind,
                entry.id,
                entry.name,
                previous.position,
                entry.position,
                previous.enabled,
                entry.enabled
            )),
            Some(_) => {}
        }
    }
    for entry in &before {
        if !after
            .iter()
            .any(|a| a.id == entry.id && a.kind == entry.kind)
        {
            lines.push(format!("- {:?} {} {}", entry.kind, entry.id, entry.name));
        }
    }
    let changed_bodies = |kind: RuleKind| match kind {
        RuleKind::Packagizer => old
            .packagizer
            .iter()
            .filter(|r| new.packagizer.iter().any(|n| n.id == r.id && n != *r))
            .map(|r| r.id.clone())
            .collect::<Vec<_>>(),
        RuleKind::Deny | RuleKind::Accept => {
            let (a, b) = if kind == RuleKind::Deny {
                (&old.deny_filters, &new.deny_filters)
            } else {
                (&old.accept_filters, &new.accept_filters)
            };
            a.iter()
                .filter(|r| {
                    b.iter()
                        .any(|n| n.id == r.id && n.conditions != r.conditions)
                })
                .map(|r| r.id.clone())
                .collect()
        }
    };
    for kind in [RuleKind::Packagizer, RuleKind::Deny, RuleKind::Accept] {
        for id in changed_bodies(kind) {
            lines.push(format!("* {kind:?} {id} conditions or actions changed"));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collection::conditions::{RuleConditions, TextCondition, TextOp};

    fn deny(id: &str, pattern: &str) -> DenyFilterRule {
        DenyFilterRule {
            id: id.into(),
            name: format!("rule {id}"),
            enabled: true,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Regex, pattern)),
                ..RuleConditions::default()
            },
        }
    }

    #[test]
    fn migrates_v1_bundle_and_rejects_unknown_versions() {
        let parsed = parse(br#"{"schema_version":1,"deny_filters":[]}"#).unwrap();
        assert_eq!(parsed.migrated_from, Some(1));
        assert_eq!(parsed.document.schema_version, DOCUMENT_VERSION);
        assert!(matches!(
            parse(br#"{"schema_version":9}"#),
            Err(CollectionError::UnsupportedSchemaVersion(9))
        ));
        assert!(parse(br#"{"schema_version":2,"surprise":1}"#).is_err());
    }

    #[test]
    fn validation_reports_every_problem() {
        let mut doc = RuleDocument::new();
        doc.deny_filters.push(deny("a", "(unclosed"));
        doc.accept_filters.push(deny("a", "ok"));
        let errors = doc.validate();
        assert!(errors.iter().any(|e| e.contains("invalid regex")));
        assert!(errors.iter().any(|e| e.contains("duplicate rule id a")));
    }

    #[test]
    fn edits_reorder_toggle_and_diff() {
        let mut doc = RuleDocument::new();
        doc.deny_filters.push(deny("a", "x"));
        doc.deny_filters.push(deny("b", "y"));
        let old = doc.clone();
        doc.move_to("b", 1).unwrap();
        doc.set_enabled("a", false).unwrap();
        assert_eq!(doc.deny_filters[0].id, "b");
        let lines = diff(&old, &doc);
        assert!(
            lines
                .iter()
                .any(|l| l.contains('b') && l.contains("2 -> 1"))
        );
        assert!(lines.iter().any(|l| l.contains("enabled true -> false")));
        assert_eq!(doc.rule_sets().0.deny_filters.len(), 1);
        assert!(doc.remove("zz").is_err());
    }
}
