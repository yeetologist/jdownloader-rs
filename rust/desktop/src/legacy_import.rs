use iced::{
    Element, Length,
    widget::{button, checkbox, column, row, scrollable, text, text_input},
};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use tokio::process::Command;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Step {
    SelectCopy,
    ReviewPreview,
    Applied,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictMode {
    Skip,
    Rename,
}

impl ConflictMode {
    #[must_use]
    pub const fn as_cli_arg(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Rename => "rename",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileDecision {
    KeepExisting,
    Skip,
    Rename,
}

impl FileDecision {
    #[must_use]
    pub const fn as_cli_arg(self) -> &'static str {
        match self {
            Self::KeepExisting => "keep",
            Self::Skip => "skip",
            Self::Rename => "rename",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq)]
pub struct PreviewCounts {
    pub packages: usize,
    pub download_jobs: usize,
    pub inbox_links: usize,
    pub packagizer_rules: usize,
    pub filter_rules: usize,
    pub excluded: usize,
    pub unsupported_fields: usize,
    pub duplicates_and_conflicts: usize,
    pub verified_existing_files: usize,
    pub confirmations_required: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PreviewExcluded {
    pub category: String,
    pub source: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PreviewUnsupported {
    pub source: String,
    pub field: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PreviewConflict {
    pub kind: String,
    pub key: String,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct PreviewData {
    pub source_path: String,
    pub source_fingerprint: String,
    pub already_imported_fingerprint: bool,
    pub counts: PreviewCounts,
    #[serde(default)]
    pub excluded_items: Vec<PreviewExcluded>,
    #[serde(default)]
    pub unsupported_fields: Vec<PreviewUnsupported>,
    #[serde(default)]
    pub conflicts: Vec<PreviewConflict>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ApplyData {
    pub run_id: String,
    pub source_fingerprint: String,
    pub packages_imported: usize,
    pub jobs_imported: usize,
    pub inbox_links_imported: usize,
    pub rules_imported: usize,
    pub settings_applied: bool,
    pub skipped_duplicates: usize,
    pub excluded_count: usize,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct RollbackData {
    pub run_id: String,
    pub jobs_removed: usize,
    pub packages_removed: usize,
    pub inbox_links_removed: usize,
    pub rules_removed: usize,
    pub settings_restored: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Msg {
    SourceChanged(String),
    MappingChanged(String),
    FallbackChanged(String),
    ConflictChanged(ConflictMode),
    ApplyPreferencesToggled(bool),
    ConfirmFile(String, FileDecision),
    PreviewRequested,
    PreviewLoaded(Result<PreviewData, String>),
    ApplyRequested,
    ApplyCompleted(Result<ApplyData, String>),
    RollbackRequested,
    RollbackCompleted(Result<RollbackData, String>),
    Reset,
}

#[derive(Clone, Debug)]
pub struct Wizard {
    pub step: Step,
    pub source_path: String,
    pub mapping_spec: String,
    pub fallback_root: String,
    pub conflict_mode: ConflictMode,
    pub apply_preferences: bool,
    pub confirmations: BTreeMap<String, FileDecision>,
    pub busy: bool,
    pub preview: Option<PreviewData>,
    pub applied: Option<ApplyData>,
    pub rolled_back: Option<RollbackData>,
    pub error: Option<String>,
}

impl Default for Wizard {
    fn default() -> Self {
        Self {
            step: Step::SelectCopy,
            source_path: String::new(),
            mapping_spec: String::new(),
            fallback_root: String::new(),
            conflict_mode: ConflictMode::Skip,
            apply_preferences: false,
            confirmations: BTreeMap::new(),
            busy: false,
            preview: None,
            applied: None,
            rolled_back: None,
            error: None,
        }
    }
}

impl Wizard {
    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::SourceChanged(v) => self.source_path = v,
            Msg::MappingChanged(v) => self.mapping_spec = v,
            Msg::FallbackChanged(v) => self.fallback_root = v,
            Msg::ConflictChanged(mode) => self.conflict_mode = mode,
            Msg::ApplyPreferencesToggled(flag) => self.apply_preferences = flag,
            Msg::ConfirmFile(path, decision) => {
                self.confirmations.insert(path, decision);
            }
            Msg::PreviewRequested | Msg::ApplyRequested | Msg::RollbackRequested => {
                self.busy = true;
                self.error = None;
            }
            Msg::PreviewLoaded(res) => {
                self.busy = false;
                match res {
                    Ok(data) => {
                        self.preview = Some(data);
                        self.step = Step::ReviewPreview;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::ApplyCompleted(res) => {
                self.busy = false;
                match res {
                    Ok(data) => {
                        self.applied = Some(data);
                        self.step = Step::Applied;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::RollbackCompleted(res) => {
                self.busy = false;
                match res {
                    Ok(data) => {
                        self.rolled_back = Some(data);
                        self.step = Step::SelectCopy;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::Reset => *self = Self::default(),
        }
    }

    #[must_use]
    pub fn preview_args(&self, state_dir: &Path) -> Vec<String> {
        let mut args = vec![
            "legacy-import".to_owned(),
            "preview".to_owned(),
            "--source".to_owned(),
            self.source_path.trim().to_owned(),
            "--state-dir".to_owned(),
            state_dir.display().to_string(),
        ];
        if !self.mapping_spec.trim().is_empty() {
            args.push("--map".to_owned());
            args.push(self.mapping_spec.trim().to_owned());
        }
        if !self.fallback_root.trim().is_empty() {
            args.push("--fallback-root".to_owned());
            args.push(self.fallback_root.trim().to_owned());
        }
        args.push("--json".to_owned());
        args
    }

    #[must_use]
    pub fn apply_args(&self, state_dir: &Path) -> Vec<String> {
        let mut args = self.preview_args(state_dir);
        if args.len() > 1 {
            "apply".clone_into(&mut args[1]);
        }
        args.pop();
        args.push("--conflict".to_owned());
        args.push(self.conflict_mode.as_cli_arg().to_owned());
        if self.apply_preferences {
            args.push("--apply-preferences".to_owned());
        }
        for (path, decision) in &self.confirmations {
            args.push("--confirm".to_owned());
            args.push(format!("{path}={}", decision.as_cli_arg()));
        }
        args.push("--json".to_owned());
        args
    }

    #[must_use]
    pub fn rollback_args(&self, state_dir: &Path) -> Option<Vec<String>> {
        let run_id = &self.applied.as_ref()?.run_id;
        Some(vec![
            "legacy-import".to_owned(),
            "rollback".to_owned(),
            "--state-dir".to_owned(),
            state_dir.display().to_string(),
            "--run-id".to_owned(),
            run_id.clone(),
            "--json".to_owned(),
        ])
    }

    #[must_use]
    fn confirmations_view<'a>(&'a self, p: &'a PreviewData) -> Element<'a, Msg> {
        let mut body = column![].spacing(6);
        for conflict in p.conflicts.iter().filter(|c| c.kind == "existing_file") {
            let chosen = self.confirmations.get(&conflict.key).copied();
            let pick = |decision: FileDecision| {
                let label = if chosen == Some(decision) {
                    format!("[{}]", decision.as_cli_arg())
                } else {
                    decision.as_cli_arg().to_owned()
                };
                button(text(label)).on_press(Msg::ConfirmFile(conflict.key.clone(), decision))
            };
            body = body.push(
                row![
                    text(format!("{} ({})", conflict.key, conflict.reason)).size(13),
                    pick(FileDecision::KeepExisting),
                    pick(FileDecision::Skip),
                    pick(FileDecision::Rename),
                ]
                .spacing(8),
            );
        }
        body.into()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let mut body = column![
            text("Legacy Java JDownloader Import (Non-Destructive)").size(20),
            text("Select an explicit copy of a legacy cfg/ directory or archive. Original files are never modified and jobs are imported paused.")
                .size(13),
        ]
        .spacing(10);

        if let Some(err) = self.error.as_deref() {
            body = body.push(text(format!("Error: {err}")).size(14));
        }

        match self.step {
            Step::SelectCopy => {
                body = body
                    .push(
                        text_input("Explicit copy path (cfg/ or .zip)", &self.source_path)
                            .on_input(Msg::SourceChanged),
                    )
                    .push(
                        text_input(
                            "Destination mapping (OLD_PREFIX=NEW_DIR)",
                            &self.mapping_spec,
                        )
                        .on_input(Msg::MappingChanged),
                    )
                    .push(
                        text_input("Fallback download root (optional)", &self.fallback_root)
                            .on_input(Msg::FallbackChanged),
                    )
                    .push(
                        checkbox(self.apply_preferences)
                            .label("Apply compatible GeneralSettings preferences")
                            .on_toggle(Msg::ApplyPreferencesToggled),
                    )
                    .push(
                        row![
                            button("Conflict: Skip")
                                .on_press(Msg::ConflictChanged(ConflictMode::Skip)),
                            button("Conflict: Rename")
                                .on_press(Msg::ConflictChanged(ConflictMode::Rename)),
                            button("Analyze Copy (Preview)").on_press(Msg::PreviewRequested),
                        ]
                        .spacing(8),
                    );
            }
            Step::ReviewPreview => {
                if let Some(p) = self.preview.as_ref() {
                    body = body.push(text(format!(
                        "Packages: {} | Download jobs: {} | Inbox links: {} | Rules: {}+{} | Excluded: {} | Unsupported: {} | Conflicts: {} | Confirmations needed: {}",
                        p.counts.packages,
                        p.counts.download_jobs,
                        p.counts.inbox_links,
                        p.counts.packagizer_rules,
                        p.counts.filter_rules,
                        p.counts.excluded,
                        p.counts.unsupported_fields,
                        p.counts.duplicates_and_conflicts,
                        p.counts.confirmations_required,
                    )));
                    body = body.push(self.confirmations_view(p));
                    body = body.push(
                        row![
                            button("Apply Staged Import (Paused)").on_press(Msg::ApplyRequested),
                            button("Back").on_press(Msg::Reset),
                        ]
                        .spacing(8),
                    );
                }
            }
            Step::Applied => {
                if let Some(a) = self.applied.as_ref() {
                    body = body.push(text(format!(
                        "Imported run {}: {} packages, {} paused jobs, {} inbox links, {} rules (skipped duplicates: {})",
                        a.run_id,
                        a.packages_imported,
                        a.jobs_imported,
                        a.inbox_links_imported,
                        a.rules_imported,
                        a.skipped_duplicates,
                    )));
                    body = body.push(
                        row![
                            button("Rollback This Import").on_press(Msg::RollbackRequested),
                            button("Done").on_press(Msg::Reset),
                        ]
                        .spacing(8),
                    );
                }
            }
        }
        scrollable(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

pub async fn run_preview(cli_bin: PathBuf, args: Vec<String>) -> Result<PreviewData, String> {
    let bytes = exec_cli(&cli_bin, &args).await?;
    serde_json::from_slice(&bytes).map_err(|e| format!("invalid preview JSON: {e}"))
}

pub async fn run_apply(cli_bin: PathBuf, args: Vec<String>) -> Result<ApplyData, String> {
    let bytes = exec_cli(&cli_bin, &args).await?;
    serde_json::from_slice(&bytes).map_err(|e| format!("invalid apply JSON: {e}"))
}

pub async fn run_rollback(cli_bin: PathBuf, args: Vec<String>) -> Result<RollbackData, String> {
    let bytes = exec_cli(&cli_bin, &args).await?;
    serde_json::from_slice(&bytes).map_err(|e| format!("invalid rollback JSON: {e}"))
}

async fn exec_cli(cli_bin: &Path, args: &[String]) -> Result<Vec<u8>, String> {
    let out = Command::new(cli_bin)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("failed to launch jd-cli: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(out.stdout)
}

impl crate::App {
    pub fn update_legacy(&mut self, msg: Msg) -> iced::Task<crate::Message> {
        let bin = self.cli.binary();
        let state = self.cli.state.clone();
        let task = match &msg {
            Msg::PreviewRequested => {
                let args = self.legacy.preview_args(&state);
                iced::Task::perform(run_preview(bin, args), |r| {
                    crate::Message::Legacy(Msg::PreviewLoaded(r))
                })
            }
            Msg::ApplyRequested => {
                let args = self.legacy.apply_args(&state);
                iced::Task::perform(run_apply(bin, args), |r| {
                    crate::Message::Legacy(Msg::ApplyCompleted(r))
                })
            }
            Msg::RollbackRequested => match self.legacy.rollback_args(&state) {
                Some(args) => iced::Task::perform(run_rollback(bin, args), |r| {
                    crate::Message::Legacy(Msg::RollbackCompleted(r))
                }),
                None => iced::Task::none(),
            },
            Msg::ApplyCompleted(Ok(_)) | Msg::RollbackCompleted(Ok(_)) => self.refresh(),
            _ => iced::Task::none(),
        };
        self.legacy.update(msg);
        task
    }

    pub fn legacy_panel(&self) -> Element<'_, crate::Message> {
        self.legacy.view().map(crate::Message::Legacy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn wizard_previews_applies_and_rolls_back_through_the_cli() {
        let bin = PathBuf::from(std::env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
            .canonicalize()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let downloads = dir.path().join("downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let mut wizard = Wizard::default();
        wizard.update(Msg::SourceChanged(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../fixtures/legacy-import/cfg")
                .display()
                .to_string(),
        ));
        wizard.update(Msg::MappingChanged(format!(
            "/synthetic/jd-root/downloads={}",
            downloads.display()
        )));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let preview = rt.block_on(run_preview(bin.clone(), wizard.preview_args(&state)));
        wizard.update(Msg::PreviewLoaded(preview));
        assert_eq!(wizard.step, Step::ReviewPreview);
        let applied = rt.block_on(run_apply(bin.clone(), wizard.apply_args(&state)));
        wizard.update(Msg::ApplyCompleted(applied));
        assert_eq!(wizard.step, Step::Applied);
        assert_eq!(wizard.applied.as_ref().unwrap().jobs_imported, 2);
        let args = wizard.rollback_args(&state).unwrap();
        let rolled = rt.block_on(run_rollback(bin, args));
        wizard.update(Msg::RollbackCompleted(rolled));
        assert_eq!(wizard.rolled_back.as_ref().unwrap().jobs_removed, 2);
    }

    #[test]
    fn wizard_state_machine_and_cli_args() {
        let mut wizard = Wizard::default();
        wizard.update(Msg::SourceChanged("/tmp/legacy/cfg".to_owned()));
        wizard.update(Msg::MappingChanged("/old=/new".to_owned()));
        wizard.update(Msg::ApplyPreferencesToggled(true));
        wizard.update(Msg::ConflictChanged(ConflictMode::Rename));
        wizard.update(Msg::ConfirmFile(
            "/new/file.bin".to_owned(),
            FileDecision::Rename,
        ));

        let state_dir = PathBuf::from("/tmp/state");
        let p_args = wizard.preview_args(&state_dir);
        assert_eq!(p_args[0], "legacy-import");
        assert_eq!(p_args[1], "preview");
        assert!(p_args.contains(&"--map".to_owned()));
        assert!(p_args.contains(&"--json".to_owned()));

        let a_args = wizard.apply_args(&state_dir);
        assert_eq!(a_args[1], "apply");
        assert!(a_args.contains(&"--apply-preferences".to_owned()));
        assert!(a_args.contains(&"rename".to_owned()));
        assert!(a_args.contains(&"/new/file.bin=rename".to_owned()));

        wizard.update(Msg::PreviewLoaded(Ok(PreviewData {
            source_path: "/tmp/legacy/cfg".to_owned(),
            source_fingerprint: "abc".to_owned(),
            already_imported_fingerprint: false,
            counts: PreviewCounts {
                packages: 1,
                download_jobs: 2,
                ..PreviewCounts::default()
            },
            excluded_items: Vec::new(),
            unsupported_fields: Vec::new(),
            conflicts: Vec::new(),
        })));
        assert_eq!(wizard.step, Step::ReviewPreview);

        wizard.update(Msg::ApplyCompleted(Ok(ApplyData {
            run_id: "import-1-abc".to_owned(),
            source_fingerprint: "abc".to_owned(),
            packages_imported: 1,
            jobs_imported: 2,
            inbox_links_imported: 0,
            rules_imported: 4,
            settings_applied: true,
            skipped_duplicates: 0,
            excluded_count: 3,
        })));
        assert_eq!(wizard.step, Step::Applied);
        let rb_args = wizard.rollback_args(&state_dir);
        assert!(rb_args.is_some());
        if let Some(args) = rb_args {
            assert_eq!(args[1], "rollback");
            assert!(args.contains(&"import-1-abc".to_owned()));
        }

        wizard.update(Msg::RollbackCompleted(Ok(RollbackData {
            run_id: "import-1-abc".to_owned(),
            jobs_removed: 2,
            packages_removed: 1,
            inbox_links_removed: 0,
            rules_removed: 4,
            settings_restored: true,
        })));
        assert_eq!(wizard.step, Step::SelectCopy);
    }
}
