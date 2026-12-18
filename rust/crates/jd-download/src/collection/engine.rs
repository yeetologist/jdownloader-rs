use crate::collection::{
    AutoConfirmMode, AvailabilityStatus, CollectedLink, CollectionError, OverrideField, TrustState,
    conditions::{CaptureContext, CompiledConditions, ConditionExplanation},
    extract_extension, filename_without_extension,
    rules::{DenyFilterRule, PackagizerRule, RuleSet},
    validate_safe_filename, validate_safe_folder,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pass {
    ByUrl,
    ByFile,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FilterDecision {
    Allowed,
    RejectedMandatory {
        reason: String,
    },
    Filtered {
        rule_id: String,
        rule_name: String,
        checks: Vec<ConditionExplanation>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionExplanation {
    pub field: String,
    pub value: String,
    pub applied: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleApplication {
    pub rule_id: String,
    pub rule_name: String,
    pub matched: bool,
    pub stopped_after: bool,
    pub checks: Vec<ConditionExplanation>,
    pub actions: Vec<ActionExplanation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DryRunEntry {
    pub sanitized_url: String,
    pub filter_decision: FilterDecision,
    pub rule_applications: Vec<RuleApplication>,
    pub resulting_link: CollectedLink,
}

#[derive(Clone, Debug)]
struct CompiledPackagizer {
    rule: PackagizerRule,
    conditions: CompiledConditions,
}

#[derive(Clone, Debug)]
struct CompiledDenyFilter {
    rule: DenyFilterRule,
    conditions: CompiledConditions,
}

#[derive(Clone, Debug, Default)]
pub struct RuleEngine {
    packagizer: Vec<CompiledPackagizer>,
    deny_filters: Vec<CompiledDenyFilter>,
}

impl RuleEngine {
    pub fn compile(rules: &RuleSet) -> Result<Self, CollectionError> {
        let mut packagizer = Vec::with_capacity(rules.packagizer.len());
        for rule in &rules.packagizer {
            if !rule.enabled {
                continue;
            }
            rule.validate()?;
            let conditions = CompiledConditions::compile(&rule.conditions)?;
            packagizer.push(CompiledPackagizer {
                rule: rule.clone(),
                conditions,
            });
        }
        let mut deny_filters = Vec::with_capacity(rules.deny_filters.len());
        for rule in &rules.deny_filters {
            if !rule.enabled {
                continue;
            }
            rule.validate()?;
            let conditions = CompiledConditions::compile(&rule.conditions)?;
            deny_filters.push(CompiledDenyFilter {
                rule: rule.clone(),
                conditions,
            });
        }
        Ok(Self {
            packagizer,
            deny_filters,
        })
    }

    #[must_use]
    pub fn check_mandatory_safety(link: &CollectedLink) -> Option<String> {
        if link.trust == TrustState::Malicious {
            return Some("file flagged as malicious".into());
        }
        let Ok(parsed) = Url::parse(&link.sanitized_url) else {
            return Some("invalid URL".into());
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return Some("unsupported URL scheme".into());
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Some("credentials in URL are forbidden".into());
        }
        if let Some(folder) = &link.download_folder
            && validate_safe_folder(folder).is_err()
        {
            return Some("unsafe destination folder".into());
        }
        if let Some(name) = &link.filename
            && validate_safe_filename(name).is_err()
        {
            return Some("unsafe filename".into());
        }
        None
    }

    #[must_use]
    pub fn drop_by_url(&self, link: &CollectedLink) -> FilterDecision {
        self.evaluate_deny(link, Pass::ByUrl)
    }

    #[must_use]
    pub fn drop_by_file(&self, link: &CollectedLink) -> FilterDecision {
        self.evaluate_deny(link, Pass::ByFile)
    }

    fn evaluate_deny(&self, link: &CollectedLink, pass: Pass) -> FilterDecision {
        if let Some(reason) = Self::check_mandatory_safety(link) {
            return FilterDecision::RejectedMandatory { reason };
        }
        for compiled in &self.deny_filters {
            if link.restored_bypass_filter.as_deref() == Some(compiled.rule.id.as_str()) {
                continue;
            }
            if pass == Pass::ByUrl
                && link.status != AvailabilityStatus::Online
                && (compiled.conditions.raw.size.is_some()
                    || compiled.conditions.raw.category.is_some())
            {
                continue;
            }
            let (matched, checks, _) = compiled.conditions.evaluate(link);
            if matched {
                return FilterDecision::Filtered {
                    rule_id: compiled.rule.id.clone(),
                    rule_name: compiled.rule.name.clone(),
                    checks,
                };
            }
        }
        FilterDecision::Allowed
    }

    pub fn run_by_url(&self, link: &mut CollectedLink) -> Vec<RuleApplication> {
        self.apply_packagizer(link, Pass::ByUrl)
    }

    pub fn run_by_file(&self, link: &mut CollectedLink) -> Vec<RuleApplication> {
        self.apply_packagizer(link, Pass::ByFile)
    }

    fn apply_packagizer(&self, link: &mut CollectedLink, _pass: Pass) -> Vec<RuleApplication> {
        let mut trace = Vec::new();
        for compiled in &self.packagizer {
            let (matched, checks, captures) = compiled.conditions.evaluate(link);
            if !matched {
                trace.push(RuleApplication {
                    rule_id: compiled.rule.id.clone(),
                    rule_name: compiled.rule.name.clone(),
                    matched: false,
                    stopped_after: false,
                    checks,
                    actions: Vec::new(),
                });
                continue;
            }
            let actions = apply_action(link, &compiled.rule, &captures);
            let stopped_after = compiled.rule.stop_after_this_rule;
            trace.push(RuleApplication {
                rule_id: compiled.rule.id.clone(),
                rule_name: compiled.rule.name.clone(),
                matched: true,
                stopped_after,
                checks,
                actions,
            });
            if stopped_after {
                break;
            }
        }
        trace
    }

    #[must_use]
    pub fn dry_run(&self, links: &[CollectedLink], pass: Pass) -> Vec<DryRunEntry> {
        links
            .iter()
            .map(|original| {
                let mut simulated = original.clone();
                let filter_decision = self.evaluate_deny(&simulated, pass);
                let rule_applications = if matches!(filter_decision, FilterDecision::Allowed) {
                    self.apply_packagizer(&mut simulated, pass)
                } else {
                    Vec::new()
                };
                DryRunEntry {
                    sanitized_url: original.sanitized_url.clone(),
                    filter_decision,
                    rule_applications,
                    resulting_link: simulated,
                }
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
enum ReplaceField {
    PackageName,
    PackageKey,
    Directory,
    Filename,
    Comment,
}

fn apply_action(
    link: &mut CollectedLink,
    rule: &PackagizerRule,
    captures: &CaptureContext,
) -> Vec<ActionExplanation> {
    let mut log = Vec::new();
    let act = &rule.action;

    let pkg_name = act
        .package_name
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|tpl| replace_variables(ReplaceField::PackageName, tpl, link, captures));
    let pkg_key = act
        .package_key
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|tpl| replace_variables(ReplaceField::PackageKey, tpl, link, captures));
    let folder = act
        .download_folder
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|tpl| replace_variables(ReplaceField::Directory, tpl, link, captures));
    let filename = act
        .filename
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|tpl| replace_variables(ReplaceField::Filename, tpl, link, captures));
    let comment = act
        .comment
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|tpl| replace_variables(ReplaceField::Comment, tpl, link, captures));

    apply_text_field(
        &mut log,
        "filename",
        filename,
        link.overrides.contains(OverrideField::Filename),
        |val| {
            validate_safe_filename(&val)?;
            link.extension = extract_extension(&val);
            link.filename = Some(val);
            Ok(())
        },
    );
    apply_text_field(
        &mut log,
        "package_key",
        pkg_key,
        link.overrides.contains(OverrideField::PackageName),
        |val| {
            link.package_key = Some(val);
            Ok(())
        },
    );
    apply_text_field(
        &mut log,
        "package_name",
        pkg_name,
        link.overrides.contains(OverrideField::PackageName),
        |val| {
            link.package_name = Some(val);
            Ok(())
        },
    );
    apply_text_field(
        &mut log,
        "download_folder",
        folder,
        link.overrides.contains(OverrideField::Folder),
        |val| {
            validate_safe_folder(&val)?;
            link.download_folder = Some(val);
            Ok(())
        },
    );
    apply_text_field(
        &mut log,
        "comment",
        comment,
        link.overrides.contains(OverrideField::Comment),
        |val| {
            link.comment = Some(val);
            Ok(())
        },
    );
    apply_scalar_actions(link, rule, &mut log);
    log
}

fn apply_scalar_actions(
    link: &mut CollectedLink,
    rule: &PackagizerRule,
    log: &mut Vec<ActionExplanation>,
) {
    let act = &rule.action;
    if let Some(priority) = act.priority {
        let applied = !link.overrides.contains(OverrideField::Priority);
        if applied {
            link.priority = priority;
        }
        log.push(ActionExplanation {
            field: "priority".into(),
            value: format!("{priority:?}"),
            applied,
            note: override_note(applied),
        });
    }
    if let Some(enabled) = act.enabled {
        let applied = !link.overrides.contains(OverrideField::Enabled);
        if applied {
            link.enabled = enabled;
        }
        log.push(ActionExplanation {
            field: "enabled".into(),
            value: enabled.to_string(),
            applied,
            note: override_note(applied),
        });
    }
    if let Some(extraction) = act.extraction {
        let applied = !link.overrides.contains(OverrideField::Extraction);
        if applied {
            link.extraction = extraction;
        }
        log.push(ActionExplanation {
            field: "extraction".into(),
            value: format!("{extraction:?}"),
            applied,
            note: override_note(applied),
        });
    }
    if let Some(preset) = &act.media_preset {
        let applied = !link.overrides.contains(OverrideField::MediaPreset);
        if applied {
            link.media_preset = Some(preset.clone());
        }
        log.push(ActionExplanation {
            field: "media_preset".into(),
            value: format!("{preset:?}"),
            applied,
            note: override_note(applied),
        });
    }
    if let Some(auto_confirm) = act.auto_confirm {
        let allowed = !auto_confirm || link.trust == TrustState::Trusted;
        if allowed {
            link.auto_confirm = if auto_confirm {
                match link.auto_confirm {
                    AutoConfirmMode::ConfirmAndStart => AutoConfirmMode::ConfirmAndStart,
                    _ => AutoConfirmMode::ConfirmOnly,
                }
            } else {
                AutoConfirmMode::Disabled
            };
        }
        log.push(ActionExplanation {
            field: "auto_confirm".into(),
            value: auto_confirm.to_string(),
            applied: allowed,
            note: if allowed {
                "applied".into()
            } else {
                "blocked: requires trusted non-malicious link".into()
            },
        });
    }
    if let Some(auto_start) = act.auto_start {
        let allowed = !auto_start || link.trust == TrustState::Trusted;
        if allowed {
            link.auto_confirm = if auto_start {
                AutoConfirmMode::ConfirmAndStart
            } else if link.auto_confirm == AutoConfirmMode::ConfirmAndStart {
                AutoConfirmMode::ConfirmOnly
            } else {
                link.auto_confirm
            };
        }
        log.push(ActionExplanation {
            field: "auto_start".into(),
            value: auto_start.to_string(),
            applied: allowed,
            note: if allowed {
                "applied".into()
            } else {
                "blocked: requires trusted non-malicious link".into()
            },
        });
    }
}

fn apply_text_field(
    log: &mut Vec<ActionExplanation>,
    field: &'static str,
    candidate: Option<String>,
    overridden: bool,
    mut setter: impl FnMut(String) -> Result<(), CollectionError>,
) {
    let Some(val) = candidate else {
        return;
    };
    if val.is_empty() {
        log.push(ActionExplanation {
            field: field.into(),
            value: val,
            applied: false,
            note: "skipped: empty replacement preserves existing value".into(),
        });
        return;
    }
    if overridden {
        log.push(ActionExplanation {
            field: field.into(),
            value: val,
            applied: false,
            note: "skipped: user override active".into(),
        });
        return;
    }
    match setter(val.clone()) {
        Ok(()) => log.push(ActionExplanation {
            field: field.into(),
            value: val,
            applied: true,
            note: "applied".into(),
        }),
        Err(err) => log.push(ActionExplanation {
            field: field.into(),
            value: val,
            applied: false,
            note: format!("rejected by validation: {err}"),
        }),
    }
}

fn override_note(applied: bool) -> String {
    if applied {
        "applied".into()
    } else {
        "skipped: user override active".into()
    }
}

fn replace_variables(
    field: ReplaceField,
    template: &str,
    link: &CollectedLink,
    captures: &CaptureContext,
) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("<jd:") {
        out.push_str(&rest[..start]);
        let after_prefix = &rest[start + 4..];
        let Some(end) = after_prefix.find('>') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let raw_tag = after_prefix[..end].trim().trim_end_matches('/').trim();
        let (key, modifier) = raw_tag
            .split_once(':')
            .map_or((raw_tag, None), |(k, m)| (k.trim(), Some(m.trim())));
        if let Some(replacement) = resolve_tag(field, key, modifier, link, captures) {
            out.push_str(&replacement);
        } else {
            out.push_str(&rest[start..=(start + 4 + end)]);
        }
        rest = &after_prefix[end + 1..];
    }
    out.push_str(rest);
    out
}

fn resolve_tag(
    field: ReplaceField,
    key: &str,
    modifier: Option<&str>,
    link: &CollectedLink,
    captures: &CaptureContext,
) -> Option<String> {
    let lower = key.to_ascii_lowercase();
    let value = match lower.as_str() {
        "orgfilename" => {
            if let Some(idx) = modifier.and_then(|m| m.parse::<usize>().ok()) {
                idx.checked_sub(1)
                    .and_then(|i| captures.filename_groups.get(i))
                    .cloned()
                    .unwrap_or_default()
            } else {
                link.filename.clone().unwrap_or_default()
            }
        }
        "orgfilenamewithoutext" => link
            .filename
            .as_deref()
            .map_or("", filename_without_extension)
            .to_owned(),
        "orgfiletype" => link.extension.clone().unwrap_or_default(),
        "orgpackagename" => {
            if let Some(idx) = modifier.and_then(|m| m.parse::<usize>().ok()) {
                idx.checked_sub(1)
                    .and_then(|i| captures.package_groups.get(i))
                    .cloned()
                    .unwrap_or_default()
            } else {
                link.package_name.clone().unwrap_or_default()
            }
        }
        "hoster" => match modifier.and_then(|m| m.parse::<isize>().ok()) {
            Some(-1) => link.host.clone(),
            Some(idx) if idx > 0 => usize::try_from(idx - 1)
                .ok()
                .and_then(|i| captures.host_groups.get(i))
                .cloned()
                .unwrap_or_default(),
            _ => return None,
        },
        "source" => {
            let idx = modifier.and_then(|m| m.parse::<usize>().ok())?;
            idx.checked_sub(1)
                .and_then(|i| captures.source_groups.get(i))
                .cloned()
                .unwrap_or_default()
        }
        "prop" => {
            let prop_key = modifier?;
            link.properties.get(prop_key).cloned().unwrap_or_default()
        }
        "append" => match field {
            ReplaceField::Comment => link.comment.clone().unwrap_or_default(),
            ReplaceField::Directory => link.download_folder.clone().unwrap_or_default(),
            ReplaceField::Filename => link.filename.clone().unwrap_or_default(),
            ReplaceField::PackageName => link.package_name.clone().unwrap_or_default(),
            ReplaceField::PackageKey => link.package_key.clone().unwrap_or_default(),
        },
        _ => return None,
    };
    Some(match field {
        ReplaceField::Directory => sanitize_path_part(&value),
        _ => value,
    })
}

fn sanitize_path_part(value: &str) -> String {
    value
        .replace("..", "_")
        .replace(['\0', '\\'], "_")
        .trim()
        .to_owned()
}

pub fn resolve_dynamic_folder(folder: &str, package_name: &str) -> Result<String, CollectionError> {
    let clean_pkg = sanitize_path_part(package_name).replace('/', "_");
    let resolved = folder.replace("<jd:packagename>", &clean_pkg);
    validate_safe_folder(&resolved)?;
    Ok(resolved)
}

#[must_use]
pub fn group_package_name(link: &CollectedLink) -> String {
    if let Some(pkg) = link.package_name.as_deref().map(str::trim)
        && !pkg.is_empty()
    {
        return pkg.to_owned();
    }
    if let Some(playlist) = link.media.playlist.as_deref().map(str::trim)
        && !playlist.is_empty()
    {
        return playlist.to_owned();
    }
    if let Some(folder) = link.provider_folder.as_deref().map(str::trim)
        && !folder.is_empty()
    {
        return folder.to_owned();
    }
    "Various".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collection::{
        ExtractionPref, LinkOrigin, Priority, SizeInfo,
        conditions::{RuleConditions, SizeCondition, TextCondition, TextOp},
        rules::{DenyFilterRule, PackagizerAction, PackagizerRule, RuleSet, default_templates},
    };
    use serde_json::Value;

    fn make_link(
        url: &str,
        filename: &str,
        size: SizeInfo,
        status: AvailabilityStatus,
    ) -> CollectedLink {
        let mut link =
            CollectedLink::from_url(&Url::parse(url).unwrap(), LinkOrigin::ManualPaste).unwrap();
        link.filename = Some(filename.into());
        link.extension = extract_extension(filename);
        link.size = size;
        link.status = status;
        link
    }

    fn replay_pattern_case(row: &Value) {
        let pat = row["pattern"].as_str().unwrap();
        let use_regex = row["use_regex"].as_bool().unwrap();
        let mt = row["match_type"].as_str().unwrap();
        let input = row["input"].as_str().unwrap();
        let expected = row["matched"].as_bool().unwrap();
        let (op, negate) = match (use_regex, mt) {
            (true, "CONTAINS") => (TextOp::Regex, false),
            (false, "CONTAINS") => (
                if pat.contains(['*', '?']) {
                    TextOp::Wildcard
                } else {
                    TextOp::Contains
                },
                false,
            ),
            (false, "CONTAINS_NOT") => (TextOp::Contains, true),
            (false, "EQUALS") => (
                if pat.contains(['*', '?']) {
                    TextOp::Wildcard
                } else {
                    TextOp::Exact
                },
                false,
            ),
            (false, "EQUALS_NOT") => (TextOp::Exact, true),
            other => panic!("unexpected fixture pattern mode: {other:?}"),
        };
        let mut cond = TextCondition::new(op, pat);
        cond.negate = negate;
        let compiled = cond.compile().unwrap();
        assert_eq!(compiled.matches(input).0, expected, "row: {row}");
    }

    fn java_packagizer_engine() -> RuleEngine {
        let mut set = RuleSet::default();
        set.add_packagizer(PackagizerRule {
            id: "r1".into(),
            name: "Archive package".into(),
            enabled: true,
            stop_after_this_rule: false,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Regex, "(.*)\\.zip$")),
                ..RuleConditions::default()
            },
            action: PackagizerAction {
                package_name: Some("Archives-<jd:orgfilename:1>".into()),
                download_folder: Some("/downloads/<jd:packagename>".into()),
                priority: Some(Priority::High),
                extraction: Some(ExtractionPref::Enable),
                comment: Some("matched-r1".into()),
                ..PackagizerAction::default()
            },
        })
        .unwrap();
        set.add_packagizer(PackagizerRule {
            id: "r2".into(),
            name: "Override package and append comment".into(),
            enabled: true,
            stop_after_this_rule: false,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Contains, "special")),
                ..RuleConditions::default()
            },
            action: PackagizerAction {
                package_name: Some("Special-<jd:orgpackagename>".into()),
                comment: Some("<jd:append>+r2".into()),
                filename: Some("<jd:orgfilenamewithoutext>_clean.<jd:orgfiletype>".into()),
                priority: Some(Priority::Highest),
                ..PackagizerAction::default()
            },
        })
        .unwrap();
        set.add_packagizer(PackagizerRule {
            id: "r3".into(),
            name: "Stop rule".into(),
            enabled: true,
            stop_after_this_rule: true,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Contains, "stopme")),
                ..RuleConditions::default()
            },
            action: PackagizerAction {
                package_name: Some("Stopped".into()),
                ..PackagizerAction::default()
            },
        })
        .unwrap();
        set.add_packagizer(PackagizerRule {
            id: "r4".into(),
            name: "After stop rule".into(),
            enabled: true,
            stop_after_this_rule: false,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Contains, "stopme")),
                ..RuleConditions::default()
            },
            action: PackagizerAction {
                package_name: Some("ShouldNotApply".into()),
                ..PackagizerAction::default()
            },
        })
        .unwrap();
        RuleEngine::compile(&set).unwrap()
    }

    fn replay_packagizer_case(row: &Value) {
        let engine = java_packagizer_engine();
        match row["case"].as_str().unwrap() {
            "multi_rule_override" => {
                let mut link = make_link(
                    "https://files.example.test/special_pack.zip",
                    "special_pack.zip",
                    SizeInfo::Verified(4096),
                    AvailabilityStatus::Online,
                );
                link.package_name = Some("InitialPkg".into());
                engine.run_by_file(&mut link);
                assert_eq!(link.filename.as_deref(), row["filename"].as_str());
                assert_eq!(link.package_name.as_deref(), row["package"].as_str());
                assert_eq!(link.download_folder.as_deref(), row["folder"].as_str());
                assert_eq!(link.priority, Priority::Highest);
                assert_eq!(link.comment.as_deref(), row["comment"].as_str());
                assert_eq!(link.extraction, ExtractionPref::Enable);
            }
            "stop_after_rule" => {
                let mut link = make_link(
                    "https://files.example.test/stopme.bin",
                    "stopme.bin",
                    SizeInfo::Verified(512),
                    AvailabilityStatus::Online,
                );
                engine.run_by_file(&mut link);
                assert_eq!(link.filename.as_deref(), row["filename"].as_str());
                assert_eq!(link.package_name.as_deref(), row["package"].as_str());
                assert_eq!(link.priority, Priority::Default);
            }
            other => panic!("unexpected packagizer case: {other}"),
        }
    }

    fn replay_filter_case(row: &Value) {
        let mut set = RuleSet::default();
        set.add_deny_filter(DenyFilterRule {
            id: "deny-small".into(),
            name: "Deny small files".into(),
            enabled: true,
            conditions: RuleConditions {
                size: Some(SizeCondition::Between { min: 0, max: 1024 }),
                ..RuleConditions::default()
            },
        })
        .unwrap();
        set.add_deny_filter(DenyFilterRule {
            id: "deny-thumb".into(),
            name: "Deny thumbnails".into(),
            enabled: true,
            conditions: RuleConditions {
                filename: Some(TextCondition::new(TextOp::Wildcard, "*thumb*")),
                ..RuleConditions::default()
            },
        })
        .unwrap();
        let engine = RuleEngine::compile(&set).unwrap();
        match row["case"].as_str().unwrap() {
            "unknown_size" => {
                let link = make_link(
                    "https://files.example.test/unknown.bin",
                    "unknown.bin",
                    SizeInfo::Unknown,
                    AvailabilityStatus::Unknown,
                );
                assert_eq!(
                    matches!(engine.drop_by_url(&link), FilterDecision::Filtered { .. }),
                    row["drop_by_url"].as_bool().unwrap()
                );
                assert_eq!(
                    matches!(engine.drop_by_file(&link), FilterDecision::Filtered { .. }),
                    row["drop_by_file"].as_bool().unwrap()
                );
            }
            "small_and_restore" => {
                let mut link = make_link(
                    "https://files.example.test/tiny.bin",
                    "tiny.bin",
                    SizeInfo::Verified(512),
                    AvailabilityStatus::Online,
                );
                let decision = engine.drop_by_file(&link);
                assert_eq!(
                    matches!(decision, FilterDecision::Filtered { .. }),
                    row["dropped"].as_bool().unwrap()
                );
                if let FilterDecision::Filtered { rule_id, .. } = decision {
                    assert_eq!(Some(rule_id.as_str()), row["matched_id"].as_str());
                    link.restored_bypass_filter = Some(rule_id);
                }
                assert_eq!(
                    matches!(engine.drop_by_file(&link), FilterDecision::Filtered { .. }),
                    row["dropped_after_restore"].as_bool().unwrap()
                );
            }
            "thumb_filename" => {
                let link = make_link(
                    "https://files.example.test/preview_thumb.jpg",
                    "preview_thumb.jpg",
                    SizeInfo::Verified(50_000),
                    AvailabilityStatus::Online,
                );
                let decision = engine.drop_by_file(&link);
                assert_eq!(
                    matches!(decision, FilterDecision::Filtered { .. }),
                    row["dropped"].as_bool().unwrap()
                );
                if let FilterDecision::Filtered { rule_id, .. } = decision {
                    assert_eq!(Some(rule_id.as_str()), row["matched_id"].as_str());
                }
            }
            other => panic!("unexpected filter case: {other}"),
        }
    }

    #[test]
    fn replays_recorded_java_fixtures() {
        let raw = include_str!("../../../../fixtures/daily-collection.jsonl");
        let mut checked = 0usize;
        for line in raw.lines().filter(|l| !l.trim().is_empty()) {
            let row: Value = serde_json::from_str(line).unwrap();
            match row["kind"].as_str().unwrap() {
                "pattern" => replay_pattern_case(&row),
                "packagizer" => replay_packagizer_case(&row),
                "filter" => replay_filter_case(&row),
                other => panic!("unexpected fixture kind: {other}"),
            }
            checked += 1;
        }
        assert_eq!(checked, 15);
    }

    #[test]
    fn restore_never_bypasses_mandatory_safety_and_dry_run_has_no_side_effects() {
        let mut set = default_templates();
        assert!(set.packagizer.iter().all(|r| !r.enabled));
        assert!(set.deny_filters.iter().all(|r| !r.enabled));
        set.set_packagizer_enabled("tpl-archives-extract", true)
            .unwrap();
        let engine = RuleEngine::compile(&set).unwrap();

        let original = make_link(
            "https://files.example.test/data.zip",
            "data.zip",
            SizeInfo::Verified(2048),
            AvailabilityStatus::Online,
        );
        let dry = engine.dry_run(std::slice::from_ref(&original), Pass::ByFile);
        assert_eq!(original.package_name, None);
        assert_eq!(
            dry[0].resulting_link.package_name.as_deref(),
            Some("Archives")
        );
        assert_eq!(dry[0].resulting_link.extraction, ExtractionPref::Enable);

        let mut malicious = original;
        malicious.trust = TrustState::Malicious;
        malicious.restored_bypass_filter = Some("deny-any".into());
        assert!(matches!(
            engine.drop_by_file(&malicious),
            FilterDecision::RejectedMandatory { .. }
        ));
    }

    #[test]
    fn user_overrides_and_json_import_export_rollback_work() {
        let mut set = default_templates();
        let json = set.export_json().unwrap();
        let mut fresh = RuleSet::default();
        let (preview, rollback) = fresh.apply_import_json(&json).unwrap();
        assert!(!preview.has_errors());
        assert_eq!(preview.packagizer_to_add.len(), set.packagizer.len());
        assert_eq!(preview.deny_to_add.len(), set.deny_filters.len());
        fresh.rollback_import(rollback);
        assert_eq!(fresh.packagizer.len(), 0);
        assert_eq!(fresh.deny_filters.len(), 0);

        set.set_packagizer_enabled("tpl-archives-extract", true)
            .unwrap();
        let engine = RuleEngine::compile(&set).unwrap();
        let mut link = make_link(
            "https://files.example.test/release.zip",
            "release.zip",
            SizeInfo::Verified(4096),
            AvailabilityStatus::Online,
        );
        link.package_name = Some("UserCustomPkg".into());
        link.overrides.mark(OverrideField::PackageName);
        let trace = engine.run_by_file(&mut link);
        assert_eq!(link.package_name.as_deref(), Some("UserCustomPkg"));
        assert!(
            trace[0]
                .actions
                .iter()
                .any(|a| a.field == "package_name" && !a.applied)
        );
    }
    #[test]
    fn match_any_needs_one_known_match_and_ignores_unknown_metadata() {
        let rule = DenyFilterRule {
            id: "any".into(),
            name: "Any".into(),
            enabled: true,
            conditions: RuleConditions {
                match_any: true,
                filename: Some(TextCondition::new(TextOp::EndsWith, ".exe")),
                size: Some(SizeCondition::Max { bytes: 10 }),
                ..RuleConditions::default()
            },
        };
        let engine = RuleEngine::compile(&RuleSet {
            packagizer: Vec::new(),
            deny_filters: vec![rule.clone()],
        })
        .unwrap();
        let exe = make_link(
            "https://x.test/a.exe",
            "a.exe",
            SizeInfo::Unknown,
            AvailabilityStatus::Online,
        );
        assert!(matches!(
            engine.drop_by_file(&exe),
            FilterDecision::Filtered { .. }
        ));
        let unknown = make_link(
            "https://x.test/a.zip",
            "a.zip",
            SizeInfo::Unknown,
            AvailabilityStatus::Online,
        );
        assert_eq!(engine.drop_by_file(&unknown), FilterDecision::Allowed);
        let small = make_link(
            "https://x.test/a.zip",
            "a.zip",
            SizeInfo::Verified(4),
            AvailabilityStatus::Online,
        );
        assert!(matches!(
            engine.drop_by_file(&small),
            FilterDecision::Filtered { .. }
        ));
        let mut all = rule;
        all.conditions.match_any = false;
        let strict = RuleEngine::compile(&RuleSet {
            packagizer: Vec::new(),
            deny_filters: vec![all],
        })
        .unwrap();
        assert_eq!(strict.drop_by_file(&exe), FilterDecision::Allowed);
    }
}
