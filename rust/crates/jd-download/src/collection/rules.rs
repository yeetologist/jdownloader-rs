use crate::collection::{
    CollectionError, ExtractionPref, FileCategory, MediaPreset, Priority, ProviderKind,
    conditions::{CompiledConditions, RuleConditions, SizeCondition, TextCondition, TextOp},
    validate_safe_folder,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const RULE_BUNDLE_VERSION: u32 = 1;
const MAX_RULES_PER_KIND: usize = 512;
const MAX_IMPORT_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackagizerAction {
    pub package_name: Option<String>,
    pub package_key: Option<String>,
    pub download_folder: Option<String>,
    pub filename: Option<String>,
    pub priority: Option<Priority>,
    pub enabled: Option<bool>,
    pub auto_confirm: Option<bool>,
    pub auto_start: Option<bool>,
    pub extraction: Option<ExtractionPref>,
    pub comment: Option<String>,
    pub media_preset: Option<MediaPreset>,
}

impl PackagizerAction {
    pub fn validate(&self) -> Result<(), CollectionError> {
        if let Some(folder) = &self.download_folder
            && !folder.trim().is_empty()
        {
            validate_safe_folder(folder)?;
        }
        if let Some(name) = &self.filename
            && (name.contains('/') || name.contains('\\') || name.contains('\0'))
        {
            return Err(CollectionError::InvalidFilename(name.clone()));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackagizerRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub stop_after_this_rule: bool,
    #[serde(default)]
    pub conditions: RuleConditions,
    #[serde(default)]
    pub action: PackagizerAction,
}

impl PackagizerRule {
    pub fn validate(&self) -> Result<(), CollectionError> {
        validate_id(&self.id)?;
        validate_rule_name(&self.name)?;
        CompiledConditions::compile(&self.conditions)?;
        self.action.validate()?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DenyFilterRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub conditions: RuleConditions,
}

impl DenyFilterRule {
    pub fn validate(&self) -> Result<(), CollectionError> {
        validate_id(&self.id)?;
        validate_rule_name(&self.name)?;
        CompiledConditions::compile(&self.conditions)?;
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSet {
    pub packagizer: Vec<PackagizerRule>,
    pub deny_filters: Vec<DenyFilterRule>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleBundle {
    pub schema_version: u32,
    #[serde(default)]
    pub packagizer: Vec<PackagizerRule>,
    #[serde(default)]
    pub deny_filters: Vec<DenyFilterRule>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportPreview {
    pub packagizer_to_add: Vec<String>,
    pub packagizer_skipped_duplicates: Vec<String>,
    pub deny_to_add: Vec<String>,
    pub deny_skipped_duplicates: Vec<String>,
    pub invalid_entries: Vec<String>,
}

impl ImportPreview {
    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.invalid_entries.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRollback {
    previous: RuleSet,
}

impl RuleSet {
    pub fn add_packagizer(&mut self, rule: PackagizerRule) -> Result<(), CollectionError> {
        if self.packagizer.len() >= MAX_RULES_PER_KIND {
            return Err(CollectionError::LimitExceeded("packagizer rules"));
        }
        rule.validate()?;
        if self.packagizer.iter().any(|r| r.id == rule.id) {
            return Err(CollectionError::DuplicateRuleId(rule.id));
        }
        self.packagizer.push(rule);
        Ok(())
    }

    pub fn update_packagizer(&mut self, rule: PackagizerRule) -> Result<(), CollectionError> {
        rule.validate()?;
        let slot = self
            .packagizer
            .iter_mut()
            .find(|r| r.id == rule.id)
            .ok_or_else(|| CollectionError::RuleNotFound(rule.id.clone()))?;
        *slot = rule;
        Ok(())
    }

    pub fn remove_packagizer(&mut self, id: &str) -> Result<PackagizerRule, CollectionError> {
        let pos = self
            .packagizer
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        Ok(self.packagizer.remove(pos))
    }

    pub fn set_packagizer_enabled(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<(), CollectionError> {
        let slot = self
            .packagizer
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        slot.enabled = enabled;
        Ok(())
    }

    pub fn duplicate_packagizer(
        &mut self,
        id: &str,
        new_id: String,
    ) -> Result<PackagizerRule, CollectionError> {
        let pos = self
            .packagizer
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        let mut copy = self.packagizer[pos].clone();
        copy.id = new_id;
        copy.name = format!("{} (Copy)", copy.name);
        copy.validate()?;
        if self.packagizer.iter().any(|r| r.id == copy.id) {
            return Err(CollectionError::DuplicateRuleId(copy.id));
        }
        if self.packagizer.len() >= MAX_RULES_PER_KIND {
            return Err(CollectionError::LimitExceeded("packagizer rules"));
        }
        self.packagizer.insert(pos + 1, copy.clone());
        Ok(copy)
    }

    pub fn reorder_packagizer(
        &mut self,
        id: &str,
        new_index: usize,
    ) -> Result<(), CollectionError> {
        let pos = self
            .packagizer
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        let target = new_index.min(self.packagizer.len().saturating_sub(1));
        let item = self.packagizer.remove(pos);
        self.packagizer.insert(target, item);
        Ok(())
    }

    pub fn add_deny_filter(&mut self, rule: DenyFilterRule) -> Result<(), CollectionError> {
        if self.deny_filters.len() >= MAX_RULES_PER_KIND {
            return Err(CollectionError::LimitExceeded("deny filter rules"));
        }
        rule.validate()?;
        if self.deny_filters.iter().any(|r| r.id == rule.id) {
            return Err(CollectionError::DuplicateRuleId(rule.id));
        }
        self.deny_filters.push(rule);
        Ok(())
    }

    pub fn update_deny_filter(&mut self, rule: DenyFilterRule) -> Result<(), CollectionError> {
        rule.validate()?;
        let slot = self
            .deny_filters
            .iter_mut()
            .find(|r| r.id == rule.id)
            .ok_or_else(|| CollectionError::RuleNotFound(rule.id.clone()))?;
        *slot = rule;
        Ok(())
    }

    pub fn remove_deny_filter(&mut self, id: &str) -> Result<DenyFilterRule, CollectionError> {
        let pos = self
            .deny_filters
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        Ok(self.deny_filters.remove(pos))
    }

    pub fn set_deny_filter_enabled(
        &mut self,
        id: &str,
        enabled: bool,
    ) -> Result<(), CollectionError> {
        let slot = self
            .deny_filters
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        slot.enabled = enabled;
        Ok(())
    }

    pub fn duplicate_deny_filter(
        &mut self,
        id: &str,
        new_id: String,
    ) -> Result<DenyFilterRule, CollectionError> {
        let pos = self
            .deny_filters
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        let mut copy = self.deny_filters[pos].clone();
        copy.id = new_id;
        copy.name = format!("{} (Copy)", copy.name);
        copy.validate()?;
        if self.deny_filters.iter().any(|r| r.id == copy.id) {
            return Err(CollectionError::DuplicateRuleId(copy.id));
        }
        if self.deny_filters.len() >= MAX_RULES_PER_KIND {
            return Err(CollectionError::LimitExceeded("deny filter rules"));
        }
        self.deny_filters.insert(pos + 1, copy.clone());
        Ok(copy)
    }

    pub fn reorder_deny_filter(
        &mut self,
        id: &str,
        new_index: usize,
    ) -> Result<(), CollectionError> {
        let pos = self
            .deny_filters
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CollectionError::RuleNotFound(id.to_owned()))?;
        let target = new_index.min(self.deny_filters.len().saturating_sub(1));
        let item = self.deny_filters.remove(pos);
        self.deny_filters.insert(target, item);
        Ok(())
    }

    pub fn export_json(&self) -> Result<String, CollectionError> {
        let bundle = RuleBundle {
            schema_version: RULE_BUNDLE_VERSION,
            packagizer: self.packagizer.clone(),
            deny_filters: self.deny_filters.clone(),
        };
        serde_json::to_string_pretty(&bundle)
            .map_err(|e| CollectionError::InvalidJson(e.to_string()))
    }

    pub fn preview_import_json(
        &self,
        json: &str,
    ) -> Result<(RuleBundle, ImportPreview), CollectionError> {
        if json.len() > MAX_IMPORT_BYTES {
            return Err(CollectionError::LimitExceeded("import JSON size"));
        }
        let bundle: RuleBundle =
            serde_json::from_str(json).map_err(|e| CollectionError::InvalidJson(e.to_string()))?;
        if bundle.schema_version != RULE_BUNDLE_VERSION {
            return Err(CollectionError::UnsupportedSchemaVersion(
                bundle.schema_version,
            ));
        }
        let mut preview = ImportPreview::default();
        let mut existing_pkg: HashSet<&str> =
            self.packagizer.iter().map(|r| r.id.as_str()).collect();
        for rule in &bundle.packagizer {
            if let Err(err) = rule.validate() {
                preview
                    .invalid_entries
                    .push(format!("packagizer {}: {err}", rule.id));
            } else if !existing_pkg.insert(rule.id.as_str()) {
                preview.packagizer_skipped_duplicates.push(rule.id.clone());
            } else {
                preview.packagizer_to_add.push(rule.id.clone());
            }
        }
        let mut existing_deny: HashSet<&str> =
            self.deny_filters.iter().map(|r| r.id.as_str()).collect();
        for rule in &bundle.deny_filters {
            if let Err(err) = rule.validate() {
                preview
                    .invalid_entries
                    .push(format!("deny_filter {}: {err}", rule.id));
            } else if !existing_deny.insert(rule.id.as_str()) {
                preview.deny_skipped_duplicates.push(rule.id.clone());
            } else {
                preview.deny_to_add.push(rule.id.clone());
            }
        }
        Ok((bundle, preview))
    }

    pub fn apply_import_json(
        &mut self,
        json: &str,
    ) -> Result<(ImportPreview, ImportRollback), CollectionError> {
        let (bundle, preview) = self.preview_import_json(json)?;
        if preview.has_errors() {
            return Err(CollectionError::InvalidJson(
                preview.invalid_entries.join("; "),
            ));
        }
        let rollback = ImportRollback {
            previous: self.clone(),
        };
        let add_pkg: HashSet<&str> = preview
            .packagizer_to_add
            .iter()
            .map(String::as_str)
            .collect();
        let add_deny: HashSet<&str> = preview.deny_to_add.iter().map(String::as_str).collect();
        for rule in bundle.packagizer {
            if add_pkg.contains(rule.id.as_str())
                && let Err(err) = self.add_packagizer(rule)
            {
                self.rollback_import(rollback);
                return Err(err);
            }
        }
        for rule in bundle.deny_filters {
            if add_deny.contains(rule.id.as_str())
                && let Err(err) = self.add_deny_filter(rule)
            {
                self.rollback_import(rollback);
                return Err(err);
            }
        }
        Ok((preview, rollback))
    }

    pub fn rollback_import(&mut self, rollback: ImportRollback) {
        *self = rollback.previous;
    }
}

#[must_use]
pub fn default_templates() -> RuleSet {
    RuleSet {
        packagizer: vec![
            PackagizerRule {
                id: "tpl-media-1080p".into(),
                name: "Media: prefer 1080p MP4 by creator".into(),
                enabled: false,
                stop_after_this_rule: false,
                conditions: RuleConditions {
                    provider: Some(ProviderKind::Media),
                    ..RuleConditions::default()
                },
                action: PackagizerAction {
                    package_name: Some("Media - <jd:orgpackagename>".into()),
                    media_preset: Some(MediaPreset::Max1080p),
                    ..PackagizerAction::default()
                },
            },
            PackagizerRule {
                id: "tpl-archives-extract".into(),
                name: "Archives: group and enable extraction".into(),
                enabled: false,
                stop_after_this_rule: false,
                conditions: RuleConditions {
                    category: Some(FileCategory::Archive),
                    ..RuleConditions::default()
                },
                action: PackagizerAction {
                    package_name: Some("Archives".into()),
                    extraction: Some(ExtractionPref::Enable),
                    ..PackagizerAction::default()
                },
            },
            PackagizerRule {
                id: "tpl-gofile-package".into(),
                name: "GoFile: preserve share folder".into(),
                enabled: false,
                stop_after_this_rule: false,
                conditions: RuleConditions {
                    provider: Some(ProviderKind::GoFile),
                    ..RuleConditions::default()
                },
                action: PackagizerAction {
                    package_name: Some("GoFile - <jd:orgpackagename>".into()),
                    ..PackagizerAction::default()
                },
            },
            PackagizerRule {
                id: "tpl-bunkr-album".into(),
                name: "Bunkr: group album items".into(),
                enabled: false,
                stop_after_this_rule: false,
                conditions: RuleConditions {
                    provider: Some(ProviderKind::Bunkr),
                    ..RuleConditions::default()
                },
                action: PackagizerAction {
                    package_name: Some("Bunkr - <jd:orgpackagename>".into()),
                    ..PackagizerAction::default()
                },
            },
            PackagizerRule {
                id: "tpl-trusted-autoconfirm".into(),
                name: "Trusted links: eligible for auto-confirm".into(),
                enabled: false,
                stop_after_this_rule: false,
                conditions: RuleConditions {
                    host: Some(TextCondition::new(TextOp::EndsWith, ".example.test")),
                    ..RuleConditions::default()
                },
                action: PackagizerAction {
                    auto_confirm: Some(true),
                    priority: Some(Priority::High),
                    ..PackagizerAction::default()
                },
            },
        ],
        deny_filters: vec![
            DenyFilterRule {
                id: "tpl-deny-tiny-files".into(),
                name: "Size: filter files under 64 KiB".into(),
                enabled: false,
                conditions: RuleConditions {
                    size: Some(SizeCondition::Max { bytes: 65_536 }),
                    ..RuleConditions::default()
                },
            },
            DenyFilterRule {
                id: "tpl-deny-thumbnails".into(),
                name: "Thumbnails: filter *thumb* images".into(),
                enabled: false,
                conditions: RuleConditions {
                    category: Some(FileCategory::Image),
                    filename: Some(TextCondition::new(TextOp::Wildcard, "*thumb*")),
                    ..RuleConditions::default()
                },
            },
        ],
    }
}

fn validate_id(id: &str) -> Result<(), CollectionError> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(CollectionError::InvalidRuleId);
    }
    Ok(())
}

fn validate_rule_name(name: &str) -> Result<(), CollectionError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 256 || trimmed.contains('\0') {
        return Err(CollectionError::InvalidRuleName);
    }
    Ok(())
}
