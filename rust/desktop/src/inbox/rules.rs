use crate::model::Link;
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, checkbox, column, container, pick_list, row, scrollable, text, text_input},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt, fs, io::Write, path::Path};

const FILE: &str = "collection-rules.json";
pub(crate) const SCHEMA_VERSION: u32 = 1;
const MAX_RULES: usize = 512;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RuleKind {
    #[default]
    Packagizer,
    DenyFilter,
}

impl fmt::Display for RuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Packagizer => "Packagizer",
            Self::DenyFilter => "Deny Filter",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MatchOp {
    Exact,
    #[default]
    Contains,
    StartsWith,
    EndsWith,
    Wildcard,
}

impl MatchOp {
    pub(crate) const ALL: [Self; 5] = [
        Self::Exact,
        Self::Contains,
        Self::StartsWith,
        Self::EndsWith,
        Self::Wildcard,
    ];

    pub(crate) fn matches(self, pattern: &str, value: &str) -> bool {
        let p = pattern.to_ascii_lowercase();
        let v = value.to_ascii_lowercase();
        match self {
            Self::Exact => v == p,
            Self::Contains => v.contains(&p),
            Self::StartsWith => v.starts_with(&p),
            Self::EndsWith => v.ends_with(&p),
            Self::Wildcard => wildcard_match(&p, &v),
        }
    }
}

impl fmt::Display for MatchOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Exact => "Exact",
            Self::Contains => "Contains",
            Self::StartsWith => "Starts with",
            Self::EndsWith => "Ends with",
            Self::Wildcard => "Wildcard (* ?)",
        })
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut match_idx) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct UiRule {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) kind: RuleKind,
    pub(crate) enabled: bool,
    pub(crate) op: MatchOp,
    pub(crate) pattern: String,
    pub(crate) package_name: String,
    pub(crate) folder: String,
    pub(crate) rename: String,
    pub(crate) priority: i32,
}

impl UiRule {
    fn validate(&self) -> Result<(), &'static str> {
        if self.id.trim().is_empty() || self.name.trim().is_empty() {
            return Err("Rule id and name are required.");
        }
        if self.folder.contains("..") || self.folder.contains('\0') {
            return Err("Folder cannot contain parent traversal.");
        }
        if self.rename.contains('/') || self.rename.contains('\\') || self.rename.contains('\0') {
            return Err("Rename template cannot contain path separators.");
        }
        Ok(())
    }

    pub(crate) fn matches_link(&self, link: &Link) -> bool {
        if !self.enabled || self.pattern.trim().is_empty() {
            return false;
        }
        self.op.matches(&self.pattern, &link.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct UiRuleBundle {
    pub(crate) schema_version: u32,
    pub(crate) rules: Vec<UiRule>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DryRunLine {
    pub(crate) link_id: u64,
    pub(crate) link_name: String,
    pub(crate) matched_rules: Vec<String>,
    pub(crate) decision: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RulesState {
    pub(crate) rules: Vec<UiRule>,
    pub(crate) draft_name: String,
    pub(crate) draft_kind: RuleKind,
    pub(crate) draft_op: MatchOp,
    pub(crate) draft_pattern: String,
    pub(crate) draft_package: String,
    pub(crate) draft_folder: String,
    pub(crate) json_buffer: String,
    pub(crate) import_preview: Option<String>,
    pub(crate) rollback: Option<Vec<UiRule>>,
    pub(crate) dry_run_lines: Vec<DryRunLine>,
    pub(crate) notice: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) enum RulesMsg {
    DraftName(String),
    DraftKind(RuleKind),
    DraftOp(MatchOp),
    DraftPattern(String),
    DraftPackage(String),
    DraftFolder(String),
    AddRule,
    Toggle(String, bool),
    Duplicate(String),
    MoveUp(String),
    MoveDown(String),
    Delete(String),
    LoadTemplates,
    DryRun,
    JsonInput(String),
    ExportJson,
    PreviewImport,
    ApplyImport,
    RollbackImport,
}

pub(crate) fn default_templates() -> Vec<UiRule> {
    vec![
        UiRule {
            id: "tpl-media".into(),
            name: "Media: group video links".into(),
            kind: RuleKind::Packagizer,
            enabled: false,
            op: MatchOp::Wildcard,
            pattern: "*.mp4".into(),
            package_name: "Media".into(),
            folder: String::new(),
            rename: String::new(),
            priority: 1,
        },
        UiRule {
            id: "tpl-archives".into(),
            name: "Archives: group zip/rar/7z".into(),
            kind: RuleKind::Packagizer,
            enabled: false,
            op: MatchOp::Wildcard,
            pattern: "*.zip".into(),
            package_name: "Archives".into(),
            folder: String::new(),
            rename: String::new(),
            priority: 1,
        },
        UiRule {
            id: "tpl-gofile".into(),
            name: "GoFile: group share entries".into(),
            kind: RuleKind::Packagizer,
            enabled: false,
            op: MatchOp::Contains,
            pattern: "gofile.io".into(),
            package_name: "GoFile".into(),
            folder: String::new(),
            rename: String::new(),
            priority: 0,
        },
        UiRule {
            id: "tpl-bunkr".into(),
            name: "Bunkr: group album entries".into(),
            kind: RuleKind::Packagizer,
            enabled: false,
            op: MatchOp::Contains,
            pattern: "bunkr".into(),
            package_name: "Bunkr".into(),
            folder: String::new(),
            rename: String::new(),
            priority: 0,
        },
        UiRule {
            id: "tpl-thumbnails".into(),
            name: "Thumbnails: deny *thumb*".into(),
            kind: RuleKind::DenyFilter,
            enabled: false,
            op: MatchOp::Wildcard,
            pattern: "*thumb*".into(),
            package_name: String::new(),
            folder: String::new(),
            rename: String::new(),
            priority: 0,
        },
    ]
}

impl RulesState {
    #[allow(dead_code)]
    pub(crate) fn load(state_dir: &Path) -> Self {
        let rules = fs::read(state_dir.join(FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<UiRuleBundle>(&b).ok())
            .filter(|b| b.schema_version == SCHEMA_VERSION)
            .map_or_else(default_templates, |b| b.rules);
        Self {
            rules,
            ..Self::default()
        }
    }

    pub(crate) fn save(&self, state_dir: &Path) -> Result<(), &'static str> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .recursive(true)
            .create(state_dir)
            .map_err(|_| "Cannot create state directory")?;
        let bundle = UiRuleBundle {
            schema_version: SCHEMA_VERSION,
            rules: self.rules.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&bundle).map_err(|_| "Cannot serialize rules")?;
        let mut file =
            tempfile::NamedTempFile::new_in(state_dir).map_err(|_| "Cannot write rules")?;
        file.write_all(&bytes).map_err(|_| "Cannot write rules")?;
        file.as_file().sync_all().map_err(|_| "Cannot sync rules")?;
        file.persist(state_dir.join(FILE))
            .map_err(|_| "Cannot persist rules")?;
        Ok(())
    }

    pub(crate) fn dry_run(&self, links: &[Link]) -> Vec<DryRunLine> {
        links
            .iter()
            .map(|link| {
                let mut matched = Vec::new();
                let mut denied_by = None;
                let mut target_pkg = None;
                for rule in &self.rules {
                    if !rule.matches_link(link) {
                        continue;
                    }
                    matched.push(format!("{} ({})", rule.name, rule.kind));
                    match rule.kind {
                        RuleKind::DenyFilter if denied_by.is_none() => {
                            denied_by = Some(rule.name.clone());
                        }
                        RuleKind::Packagizer if !rule.package_name.trim().is_empty() => {
                            target_pkg = Some(rule.package_name.clone());
                        }
                        _ => {}
                    }
                }
                let decision = if let Some(filter) = denied_by {
                    format!("Filtered by '{filter}'")
                } else if let Some(pkg) = target_pkg {
                    format!("Accept -> package '{pkg}'")
                } else {
                    "Accept (unchanged)".into()
                };
                DryRunLine {
                    link_id: link.id,
                    link_name: link.name.clone(),
                    matched_rules: matched,
                    decision,
                }
            })
            .collect()
    }

    pub(crate) fn handle(&mut self, msg: RulesMsg, links: &[Link], state_dir: Option<&Path>) {
        self.notice = None;
        let mut modified = false;
        match msg {
            RulesMsg::DraftName(v) => self.draft_name = v,
            RulesMsg::DraftKind(v) => self.draft_kind = v,
            RulesMsg::DraftOp(v) => self.draft_op = v,
            RulesMsg::DraftPattern(v) => self.draft_pattern = v,
            RulesMsg::DraftPackage(v) => self.draft_package = v,
            RulesMsg::DraftFolder(v) => self.draft_folder = v,
            RulesMsg::AddRule => modified = self.add_draft(),
            RulesMsg::Toggle(id, enabled) => {
                if let Some(r) = self.rules.iter_mut().find(|r| r.id == id) {
                    r.enabled = enabled;
                    modified = true;
                }
            }
            RulesMsg::Duplicate(id) => modified = self.duplicate_rule(&id),
            RulesMsg::MoveUp(id) => modified = self.move_rule(&id, -1),
            RulesMsg::MoveDown(id) => modified = self.move_rule(&id, 1),
            RulesMsg::Delete(id) => {
                let before = self.rules.len();
                self.rules.retain(|r| r.id != id);
                modified = self.rules.len() != before;
            }
            RulesMsg::LoadTemplates => modified = self.insert_missing_templates(),
            RulesMsg::DryRun => {
                self.dry_run_lines = self.dry_run(links);
                self.notice = Some(format!(
                    "Dry-run evaluated {} link(s) with no side effects.",
                    self.dry_run_lines.len()
                ));
            }
            RulesMsg::JsonInput(v) => self.json_buffer = v,
            RulesMsg::ExportJson => self.export_to_buffer(),
            RulesMsg::PreviewImport => self.preview_import(),
            RulesMsg::ApplyImport => modified = self.apply_import(),
            RulesMsg::RollbackImport => {
                if let Some(prev) = self.rollback.take() {
                    self.rules = prev;
                    self.notice = Some("Rolled back last rule import.".into());
                    modified = true;
                }
            }
        }
        if modified
            && let Some(dir) = state_dir
            && let Err(err) = self.save(dir)
        {
            self.notice = Some(err.to_owned());
        }
    }

    fn add_draft(&mut self) -> bool {
        if self.rules.len() >= MAX_RULES {
            self.notice = Some("Rule limit reached.".into());
            return false;
        }
        let id = format!("rule-{}", self.rules.len() + 1);
        let rule = UiRule {
            id,
            name: self.draft_name.trim().to_owned(),
            kind: self.draft_kind,
            enabled: true,
            op: self.draft_op,
            pattern: self.draft_pattern.trim().to_owned(),
            package_name: self.draft_package.trim().to_owned(),
            folder: self.draft_folder.trim().to_owned(),
            rename: String::new(),
            priority: 0,
        };
        if let Err(err) = rule.validate() {
            self.notice = Some(err.to_owned());
            return false;
        }
        self.rules.push(rule);
        self.draft_name.clear();
        self.draft_pattern.clear();
        self.draft_package.clear();
        self.draft_folder.clear();
        true
    }

    fn duplicate_rule(&mut self, id: &str) -> bool {
        let Some(pos) = self.rules.iter().position(|r| r.id == id) else {
            return false;
        };
        if self.rules.len() >= MAX_RULES {
            return false;
        }
        let mut copy = self.rules[pos].clone();
        copy.id = format!("{}-copy-{}", copy.id, self.rules.len() + 1);
        copy.name = format!("{} (Copy)", copy.name);
        self.rules.insert(pos + 1, copy);
        true
    }

    fn move_rule(&mut self, id: &str, delta: isize) -> bool {
        let Some(pos) = self.rules.iter().position(|r| r.id == id) else {
            return false;
        };
        let target = if delta < 0 {
            pos.saturating_sub(1)
        } else {
            (pos + 1).min(self.rules.len().saturating_sub(1))
        };
        if target == pos {
            return false;
        }
        let item = self.rules.remove(pos);
        self.rules.insert(target, item);
        true
    }

    fn insert_missing_templates(&mut self) -> bool {
        let existing: HashSet<String> = self.rules.iter().map(|r| r.id.clone()).collect();
        let mut added = 0usize;
        for tpl in default_templates() {
            if !existing.contains(&tpl.id) {
                self.rules.push(tpl);
                added += 1;
            }
        }
        self.notice = Some(format!("Added {added} disabled template(s)."));
        added > 0
    }

    fn export_to_buffer(&mut self) {
        let bundle = UiRuleBundle {
            schema_version: SCHEMA_VERSION,
            rules: self.rules.clone(),
        };
        match serde_json::to_string_pretty(&bundle) {
            Ok(json) => {
                self.json_buffer = json;
                self.notice = Some("Exported versioned JSON rule bundle.".into());
            }
            Err(_) => self.notice = Some("Failed to serialize rules.".into()),
        }
    }

    fn parse_bundle(&self) -> Result<UiRuleBundle, String> {
        let bundle: UiRuleBundle = serde_json::from_str(&self.json_buffer)
            .map_err(|e| format!("Invalid JSON bundle: {e}"))?;
        if bundle.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "Unsupported schema_version: {}",
                bundle.schema_version
            ));
        }
        for rule in &bundle.rules {
            rule.validate().map_err(str::to_owned)?;
        }
        Ok(bundle)
    }

    fn preview_import(&mut self) {
        match self.parse_bundle() {
            Ok(bundle) => {
                let existing: HashSet<&str> = self.rules.iter().map(|r| r.id.as_str()).collect();
                let new_count = bundle
                    .rules
                    .iter()
                    .filter(|r| !existing.contains(r.id.as_str()))
                    .count();
                let skipped = bundle.rules.len().saturating_sub(new_count);
                self.import_preview = Some(format!(
                    "Preview: +{new_count} new rule(s), {skipped} duplicate(s) skipped."
                ));
            }
            Err(err) => self.import_preview = Some(err),
        }
    }

    fn apply_import(&mut self) -> bool {
        let bundle = match self.parse_bundle() {
            Ok(b) => b,
            Err(err) => {
                self.notice = Some(err);
                return false;
            }
        };
        self.rollback = Some(self.rules.clone());
        let mut existing: HashSet<String> = self.rules.iter().map(|r| r.id.clone()).collect();
        let mut added = 0usize;
        for rule in bundle.rules {
            if self.rules.len() < MAX_RULES && existing.insert(rule.id.clone()) {
                self.rules.push(rule);
                added += 1;
            }
        }
        self.import_preview = None;
        self.notice = Some(format!("Imported {added} rule(s). Rollback available."));
        added > 0
    }

    pub(crate) fn view<M: Clone + 'static>(
        &self,
        map: impl Fn(RulesMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        let mut body = column![self.view_builder(map), self.view_json_bar(map)].spacing(8);
        if let Some(preview) = &self.import_preview {
            body = body.push(text(preview.as_str()).size(13));
        }
        if let Some(note) = &self.notice {
            body = body.push(text(note.as_str()).size(13));
        }
        body = body.push(scrollable(self.view_rule_list(map)).height(Fill));
        if !self.dry_run_lines.is_empty() {
            let mut dry =
                column![text("Dry-run explanations (no side effects):").size(14)].spacing(4);
            for line in self.dry_run_lines.iter().take(25) {
                dry = dry.push(
                    text(format!(
                        "#{} {} => {} [{}]",
                        line.link_id,
                        line.link_name,
                        line.decision,
                        line.matched_rules.join(", ")
                    ))
                    .size(13),
                );
            }
            body = body.push(container(dry).padding(8).style(container::bordered_box));
        }
        body.into()
    }

    fn view_builder<M: Clone + 'static>(
        &self,
        map: impl Fn(RulesMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        column![
            text("Rule Builder (Packagizer & Deny Filters)").size(16),
            row![
                text_input("Rule name", &self.draft_name)
                    .on_input(move |v| map(RulesMsg::DraftName(v)))
                    .padding(6),
                pick_list(
                    [RuleKind::Packagizer, RuleKind::DenyFilter],
                    Some(self.draft_kind),
                    move |k| map(RulesMsg::DraftKind(k))
                )
                .padding(6),
                pick_list(MatchOp::ALL, Some(self.draft_op), move |o| {
                    map(RulesMsg::DraftOp(o))
                })
                .padding(6),
                text_input("Match pattern (e.g. *.zip)", &self.draft_pattern)
                    .on_input(move |v| map(RulesMsg::DraftPattern(v)))
                    .padding(6),
            ]
            .spacing(8),
            row![
                text_input("Target package (Packagizer)", &self.draft_package)
                    .on_input(move |v| map(RulesMsg::DraftPackage(v)))
                    .padding(6),
                text_input("Target folder (optional)", &self.draft_folder)
                    .on_input(move |v| map(RulesMsg::DraftFolder(v)))
                    .padding(6),
                button("Add rule")
                    .style(button::primary)
                    .on_press(map(RulesMsg::AddRule)),
                button("Templates")
                    .style(button::secondary)
                    .on_press(map(RulesMsg::LoadTemplates)),
                button("Dry-run on inbox")
                    .style(button::secondary)
                    .on_press(map(RulesMsg::DryRun)),
            ]
            .spacing(8)
            .align_y(Center),
        ]
        .spacing(6)
        .into()
    }

    fn view_rule_list<M: Clone + 'static>(
        &self,
        map: impl Fn(RulesMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        let mut list = column![].spacing(6);
        for rule in &self.rules {
            let id = rule.id.clone();
            let copy_target = id.clone();
            let move_up_target = id.clone();
            let move_down_target = id.clone();
            let delete_target = id.clone();
            list = list.push(
                container(
                    row![
                        checkbox(rule.enabled)
                            .label(format!(
                                "[{}] {}  ({}: '{}')",
                                rule.kind, rule.name, rule.op, rule.pattern
                            ))
                            .width(Fill)
                            .on_toggle(move |v| map(RulesMsg::Toggle(id.clone(), v))),
                        button("Up")
                            .style(button::secondary)
                            .on_press(map(RulesMsg::MoveUp(move_up_target))),
                        button("Down")
                            .style(button::secondary)
                            .on_press(map(RulesMsg::MoveDown(move_down_target))),
                        button("Dup")
                            .style(button::secondary)
                            .on_press(map(RulesMsg::Duplicate(copy_target))),
                        button("Del")
                            .style(button::danger)
                            .on_press(map(RulesMsg::Delete(delete_target))),
                    ]
                    .spacing(6)
                    .align_y(Center),
                )
                .padding(8)
                .style(container::rounded_box),
            );
        }
        list.into()
    }

    fn view_json_bar<M: Clone + 'static>(
        &self,
        map: impl Fn(RulesMsg) -> M + Copy + 'static,
    ) -> Element<'_, M> {
        let mut bar = row![
            text_input("Versioned JSON rule bundle", &self.json_buffer)
                .on_input(move |v| map(RulesMsg::JsonInput(v)))
                .padding(6),
            button("Export")
                .style(button::secondary)
                .on_press(map(RulesMsg::ExportJson)),
            button("Preview import")
                .style(button::secondary)
                .on_press(map(RulesMsg::PreviewImport)),
            button("Apply import")
                .style(button::primary)
                .on_press(map(RulesMsg::ApplyImport)),
        ]
        .spacing(6)
        .align_y(Center);
        if self.rollback.is_some() {
            bar = bar.push(
                button("Rollback")
                    .style(button::danger)
                    .on_press(map(RulesMsg::RollbackImport)),
            );
        }
        bar.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn crud_reorder_duplicate_dry_run_and_json_rollback() {
        let dir = tempdir().unwrap();
        let mut state = RulesState::load(dir.path());
        assert!(state.rules.iter().all(|r| !r.enabled));

        let links = vec![
            Link::parse("1 https://files.example.test/sample_thumb.jpg").unwrap(),
            Link::parse("2 https://files.example.test/archive.zip").unwrap(),
        ];

        state.handle(
            RulesMsg::Toggle("tpl-thumbnails".into(), true),
            &links,
            Some(dir.path()),
        );
        state.handle(
            RulesMsg::Toggle("tpl-archives".into(), true),
            &links,
            Some(dir.path()),
        );
        state.handle(RulesMsg::DryRun, &links, None);
        assert_eq!(state.dry_run_lines.len(), 2);
        assert!(state.dry_run_lines[0].decision.contains("Filtered"));
        assert!(state.dry_run_lines[1].decision.contains("Archives"));

        let count_before = state.rules.len();
        state.handle(
            RulesMsg::Duplicate("tpl-archives".into()),
            &links,
            Some(dir.path()),
        );
        assert_eq!(state.rules.len(), count_before + 1);
        state.handle(
            RulesMsg::MoveUp("tpl-thumbnails".into()),
            &links,
            Some(dir.path()),
        );

        state.handle(RulesMsg::ExportJson, &links, None);
        let exported = state.json_buffer.clone();
        let mut fresh = RulesState::default();
        fresh.handle(RulesMsg::JsonInput(exported), &links, None);
        fresh.handle(RulesMsg::PreviewImport, &links, None);
        assert!(
            fresh
                .import_preview
                .as_deref()
                .unwrap()
                .contains("Preview:")
        );
        fresh.handle(RulesMsg::ApplyImport, &links, None);
        assert_eq!(fresh.rules.len(), count_before + 1);
        fresh.handle(RulesMsg::RollbackImport, &links, None);
        assert_eq!(fresh.rules.len(), 0);
    }
}
