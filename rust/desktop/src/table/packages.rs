use super::Msg;
use crate::{
    App, Message,
    cli::Error,
    pkg_ui::{
        BulkDestinationDraft, DestinationPreviewDto, DragItem, InlineRename, PackageConfirm,
        PackageIndex, PersistedUiState,
    },
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, checkbox, column, container, row, text, text_input},
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub enum PkgMsg {
    StartRename(String),
    RenameDraft(String),
    CommitRename,
    CancelRename,
    SetPriority(Vec<String>, i32),
    MovePackage(String, &'static str),
    StartDrag(DragItem),
    DropOnPackage(String),
    CancelDrag,
    MergeSelected(String),
    SplitSelected(String),
    SplitDraft(String),
    CommitSplit,
    SplitByHost(String),
    OpenDestination(Vec<String>),
    DestinationFolder(String),
    DestinationMigratePaused(bool),
    DestinationPauseActive(bool),
    PreviewDestination,
    PreviewLoaded(Result<String, Error>),
    ApplyDestination,
    CloseDestination,
    PausePackages(Vec<String>),
    ResumePackages(Vec<String>),
    RetryPackages(Vec<String>),
    RequestConfirm(PackageConfirm),
    ExecuteConfirm,
    CancelConfirm,
    Completed(Result<String, Error>),
}

#[derive(Default)]
pub struct DownloadsPackageState {
    pub selected_packages: BTreeSet<String>,
    pub rename: Option<InlineRename>,
    pub drag: Option<DragItem>,
    pub split_source: Option<String>,
    pub split_name: String,
    pub destination: Option<BulkDestinationDraft>,
    pub confirm: Option<PackageConfirm>,
    pub notice: Option<String>,
}

impl DownloadsPackageState {
    pub fn clear_transients(&mut self) {
        self.rename = None;
        self.drag = None;
        self.split_source = None;
        self.confirm = None;
    }

    pub fn is_editing_text(&self) -> bool {
        self.rename.is_some() || self.split_source.is_some() || self.destination.is_some()
    }
}

pub fn save_downloads_collapsed(state_dir: &std::path::Path, collapsed: &BTreeSet<String>) {
    let mut ui = PersistedUiState::load(state_dir);
    ui.downloads_collapsed.clone_from(collapsed);
    let _ = ui.save(state_dir);
}

impl App {
    pub(super) fn update_table_pkg(&mut self, msg: PkgMsg) -> Task<Message> {
        match msg {
            PkgMsg::OpenDestination(_)
            | PkgMsg::DestinationFolder(_)
            | PkgMsg::DestinationMigratePaused(_)
            | PkgMsg::DestinationPauseActive(_)
            | PkgMsg::PreviewDestination
            | PkgMsg::PreviewLoaded(_)
            | PkgMsg::ApplyDestination
            | PkgMsg::CloseDestination => self.update_table_pkg_dest(msg),
            PkgMsg::StartRename(name) => {
                self.table.pkg.rename = Some(InlineRename {
                    original: name.clone(),
                    draft: name,
                });
                self.table.pkg.notice = None;
                Task::none()
            }
            PkgMsg::RenameDraft(draft) => {
                if let Some(rename) = &mut self.table.pkg.rename {
                    rename.draft = draft;
                }
                Task::none()
            }
            PkgMsg::CancelRename => {
                self.table.pkg.rename = None;
                Task::none()
            }
            PkgMsg::CommitRename => self.commit_downloads_rename(),
            PkgMsg::SetPriority(names, level) => {
                let mut args = vec!["priority".to_owned()];
                args.extend(names);
                args.push(level.to_string());
                self.submit_pkg_args(args)
            }
            PkgMsg::MovePackage(name, dir) => {
                self.submit_pkg_args(vec!["move".to_owned(), dir.to_owned(), name])
            }
            PkgMsg::StartDrag(item) => {
                self.table.pkg.drag = Some(item);
                Task::none()
            }
            PkgMsg::CancelDrag => {
                self.table.pkg.drag = None;
                Task::none()
            }
            PkgMsg::DropOnPackage(target) => self.handle_drop_on_package(target),
            PkgMsg::MergeSelected(target) => self.handle_merge_selected(target),
            PkgMsg::SplitSelected(source) => {
                self.table.pkg.split_source = Some(source.clone());
                self.table.pkg.split_name = format!("{source} - split");
                Task::none()
            }
            PkgMsg::SplitDraft(name) => {
                self.table.pkg.split_name = name;
                Task::none()
            }
            PkgMsg::CommitSplit => self.commit_downloads_split(),
            PkgMsg::SplitByHost(source) => {
                self.submit_pkg_args(vec!["split-host".to_owned(), source])
            }

            PkgMsg::PausePackages(names) => self.submit_pkg_verb("pause", names),
            PkgMsg::ResumePackages(names) => self.submit_pkg_verb("resume", names),
            PkgMsg::RetryPackages(names) => self.submit_pkg_verb("retry", names),
            PkgMsg::RequestConfirm(confirm) => {
                self.table.pkg.confirm = Some(confirm);
                Task::none()
            }
            PkgMsg::CancelConfirm => {
                self.table.pkg.confirm = None;
                Task::none()
            }
            PkgMsg::ExecuteConfirm => self.execute_pkg_confirm(),
            PkgMsg::Completed(result) => {
                match result {
                    Ok(out) => {
                        let line = out.lines().next().unwrap_or("Package updated.").to_owned();
                        self.table.pkg.notice = Some(line);
                        self.table.pkg.destination = None;
                        self.table.pkg.confirm = None;
                        self.table.pkg.split_source = None;
                        self.table.pkg.rename = None;
                        self.table.pkg.drag = None;
                    }
                    Err(e) => {
                        self.table.pkg.notice = Some(e.to_string());
                    }
                }
                self.refresh()
            }
        }
    }

    fn update_table_pkg_dest(&mut self, msg: PkgMsg) -> Task<Message> {
        match msg {
            PkgMsg::OpenDestination(packages) => {
                let index = PackageIndex::from_tree(&self.model.data.package_tree);
                let initial_folder = packages
                    .first()
                    .and_then(|name| index.meta.get(name))
                    .map(|node| node.folder.display().to_string())
                    .unwrap_or_default();
                self.table.pkg.destination = Some(BulkDestinationDraft {
                    packages,
                    folder: initial_folder,
                    migrate_paused: false,
                    pause_active: false,
                    preview: None,
                    error: None,
                });
                Task::none()
            }
            PkgMsg::DestinationFolder(folder) => {
                if let Some(dest) = &mut self.table.pkg.destination {
                    dest.folder = folder;
                    dest.preview = None;
                    dest.error = None;
                }
                Task::none()
            }
            PkgMsg::DestinationMigratePaused(on) => {
                if let Some(dest) = &mut self.table.pkg.destination {
                    dest.migrate_paused = on;
                    if !on {
                        dest.pause_active = false;
                    }
                    dest.preview = None;
                }
                Task::none()
            }
            PkgMsg::DestinationPauseActive(on) => {
                if let Some(dest) = &mut self.table.pkg.destination {
                    dest.pause_active = on;
                    if on {
                        dest.migrate_paused = true;
                    }
                    dest.preview = None;
                }
                Task::none()
            }
            PkgMsg::PreviewDestination => self.run_destination_preview(),
            PkgMsg::PreviewLoaded(result) => {
                if let Some(dest) = &mut self.table.pkg.destination {
                    match result {
                        Ok(raw) => match serde_json::from_str::<DestinationPreviewDto>(&raw) {
                            Ok(preview) => {
                                dest.preview = Some(preview);
                                dest.error = None;
                            }
                            Err(e) => dest.error = Some(e.to_string()),
                        },
                        Err(e) => dest.error = Some(e.to_string()),
                    }
                }
                Task::none()
            }
            PkgMsg::ApplyDestination => self.apply_downloads_destination(),
            PkgMsg::CloseDestination => {
                self.table.pkg.destination = None;
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn commit_downloads_rename(&mut self) -> Task<Message> {
        let Some(rename) = self.table.pkg.rename.clone() else {
            return Task::none();
        };
        let target = rename.draft.trim().to_owned();
        if target.is_empty() || target == rename.original {
            self.table.pkg.rename = None;
            return Task::none();
        }
        if self.table.collapsed.remove(&rename.original) {
            self.table.collapsed.insert(target.clone());
            save_downloads_collapsed(&self.cli.state, &self.table.collapsed);
        }
        self.submit_pkg_args(vec!["rename".to_owned(), rename.original, target])
    }

    fn handle_drop_on_package(&mut self, target: String) -> Task<Message> {
        let Some(drag) = self.table.pkg.drag.take() else {
            return Task::none();
        };
        match drag {
            DragItem::Package(source) if source != target => {
                self.submit_pkg_args(vec!["move".to_owned(), format!("before:{target}"), source])
            }
            DragItem::Jobs(ids) if !ids.is_empty() => {
                let mut args = vec!["assign".to_owned(), target];
                args.extend(ids.into_iter().map(|id| id.to_string()));
                self.submit_pkg_args(args)
            }
            _ => Task::none(),
        }
    }

    fn handle_merge_selected(&mut self, target: String) -> Task<Message> {
        let sources: Vec<String> = self
            .table
            .pkg
            .selected_packages
            .iter()
            .filter(|name| *name != &target)
            .cloned()
            .collect();
        if !sources.is_empty() {
            let mut args = vec!["merge".to_owned(), target];
            args.extend(sources);
            return self.submit_pkg_args(args);
        }
        if !self.table.selected.is_empty() {
            let mut args = vec!["assign".to_owned(), target];
            args.extend(self.table.selected.iter().map(u64::to_string));
            return self.submit_pkg_args(args);
        }
        self.table.pkg.notice = Some("Select packages or jobs to merge into target.".to_owned());
        Task::none()
    }

    fn commit_downloads_split(&mut self) -> Task<Message> {
        let Some(source) = self.table.pkg.split_source.clone() else {
            return Task::none();
        };
        let new_name = self.table.pkg.split_name.trim().to_owned();
        if new_name.is_empty() || self.table.selected.is_empty() {
            self.table.pkg.notice =
                Some("Select jobs and enter a new package name to split.".to_owned());
            return Task::none();
        }
        let mut args = vec!["split".to_owned(), source, new_name];
        args.extend(self.table.selected.iter().map(u64::to_string));
        self.submit_pkg_args(args)
    }

    fn run_destination_preview(&self) -> Task<Message> {
        let Some(dest) = &self.table.pkg.destination else {
            return Task::none();
        };
        let mut args = vec!["destination".to_owned(), dest.folder.trim().to_owned()];
        args.extend(dest.packages.iter().cloned());
        args.push("--preview".to_owned());
        args.push("--json".to_owned());
        if dest.pause_active {
            args.push("--pause-active".to_owned());
        } else if dest.migrate_paused {
            args.push("--migrate-paused".to_owned());
        }
        let cli = self.cli.clone();
        Task::perform(async move { cli.pkg_command(&args).await }, |res| {
            Message::Table(Msg::Pkg(PkgMsg::PreviewLoaded(res)))
        })
    }

    fn apply_downloads_destination(&self) -> Task<Message> {
        let Some(dest) = &self.table.pkg.destination else {
            return Task::none();
        };
        let mut args = vec!["destination".to_owned(), dest.folder.trim().to_owned()];
        args.extend(dest.packages.iter().cloned());
        if dest.pause_active {
            args.push("--pause-active".to_owned());
        } else if dest.migrate_paused {
            args.push("--migrate-paused".to_owned());
        }
        self.submit_pkg_args(args)
    }

    fn execute_pkg_confirm(&mut self) -> Task<Message> {
        let Some(confirm) = self.table.pkg.confirm.take() else {
            return Task::none();
        };
        let args = match confirm {
            PackageConfirm::Cancel(names) => {
                let mut a = vec!["cancel".to_owned()];
                a.extend(names);
                a.push("--confirm".to_owned());
                a
            }
            PackageConfirm::DeletePackageOnly(names) => {
                let mut a = vec!["delete".to_owned()];
                a.extend(names);
                a.push("--confirm".to_owned());
                a
            }
            PackageConfirm::DeletePackageAndJobs(names) => {
                let mut a = vec!["delete".to_owned()];
                a.extend(names);
                a.push("--with-jobs".to_owned());
                a.push("--confirm".to_owned());
                a
            }
        };
        self.submit_pkg_args(args)
    }

    fn submit_pkg_verb(&self, verb: &str, names: Vec<String>) -> Task<Message> {
        let mut args = Vec::with_capacity(names.len() + 1);
        args.push(verb.to_owned());
        args.extend(names);
        self.submit_pkg_args(args)
    }

    fn submit_pkg_args(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(async move { cli.pkg_command(&args).await }, |res| {
            Message::Table(Msg::Pkg(PkgMsg::Completed(res)))
        })
    }
}

pub(super) fn package_banner<'a>(state: &'a DownloadsPackageState) -> Option<Element<'a, Message>> {
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    if let Some(drag) = &state.drag {
        let label = match drag {
            DragItem::Package(name) => {
                format!("Dragging package '{name}' — click Drop on a target package")
            }
            DragItem::Jobs(ids) => format!(
                "Dragging {} job(s) — click Drop on a target package",
                ids.len()
            ),
            DragItem::Links(ids) => format!("Dragging {} link(s)", ids.len()),
        };
        items.push(
            row![
                text(label).size(12),
                button(text("Cancel drag").size(12))
                    .padding([2, 8])
                    .style(button::subtle)
                    .on_press(Message::Table(Msg::Pkg(PkgMsg::CancelDrag))),
            ]
            .spacing(8)
            .align_y(Center)
            .into(),
        );
    }
    if let Some(source) = &state.split_source {
        items.push(
            row![
                text(format!("Split selected jobs from '{source}' into:")).size(12),
                text_input("New package name", &state.split_name)
                    .size(12)
                    .width(200)
                    .on_input(|v| Message::Table(Msg::Pkg(PkgMsg::SplitDraft(v))))
                    .on_submit(Message::Table(Msg::Pkg(PkgMsg::CommitSplit))),
                button(text("Create split").size(12))
                    .padding([3, 8])
                    .on_press(Message::Table(Msg::Pkg(PkgMsg::CommitSplit))),
                button(text("Cancel").size(12))
                    .padding([3, 8])
                    .style(button::subtle)
                    .on_press(Message::Table(Msg::Pkg(PkgMsg::CancelConfirm))),
            ]
            .spacing(8)
            .align_y(Center)
            .into(),
        );
    }
    if let Some(dest) = &state.destination {
        items.push(destination_panel(dest));
    }
    if let Some(confirm) = &state.confirm {
        items.push(confirm_bar(confirm));
    }
    if let Some(notice) = &state.notice {
        items.push(text(notice.as_str()).size(12).into());
    }
    if items.is_empty() {
        return None;
    }
    Some(
        container(column(items).spacing(6))
            .width(Fill)
            .padding([6, 10])
            .style(container::rounded_box)
            .into(),
    )
}

fn destination_panel<'a>(dest: &'a BulkDestinationDraft) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = vec![
        row![
            text(format!(
                "Destination for {} package(s):",
                dest.packages.len()
            ))
            .size(12),
            text_input("/path/to/folder", &dest.folder)
                .size(12)
                .width(Fill)
                .on_input(|v| Message::Table(Msg::Pkg(PkgMsg::DestinationFolder(v))))
                .on_submit(Message::Table(Msg::Pkg(PkgMsg::PreviewDestination))),
            button(text("Preview").size(12))
                .padding([3, 8])
                .style(button::secondary)
                .on_press(Message::Table(Msg::Pkg(PkgMsg::PreviewDestination))),
            button(text("Apply").size(12))
                .padding([3, 8])
                .on_press(Message::Table(Msg::Pkg(PkgMsg::ApplyDestination))),
            button(text("Close").size(12))
                .padding([3, 8])
                .style(button::subtle)
                .on_press(Message::Table(Msg::Pkg(PkgMsg::CloseDestination))),
        ]
        .spacing(8)
        .align_y(Center)
        .into(),
        row![
            checkbox(dest.migrate_paused)
                .label("Migrate paused partials")
                .size(14)
                .text_size(12)
                .on_toggle(|on| Message::Table(Msg::Pkg(PkgMsg::DestinationMigratePaused(on)))),
            checkbox(dest.pause_active)
                .label("Safe pause & migrate active transfers")
                .size(14)
                .text_size(12)
                .on_toggle(|on| Message::Table(Msg::Pkg(PkgMsg::DestinationPauseActive(on)))),
        ]
        .spacing(14)
        .align_y(Center)
        .into(),
    ];
    if let Some(preview) = &dest.preview {
        rows.push(
            text(format!(
                "Preview: {} movable, {} conflicts, {} active skipped, {} paused skipped, {} terminal skipped",
                preview.movable,
                preview.conflicts,
                preview.skipped_active,
                preview.skipped_paused,
                preview.skipped_terminal
            ))
            .size(12)
            .into(),
        );
    }
    if let Some(err) = &dest.error {
        rows.push(text(err.as_str()).size(12).into());
    }
    column(rows).spacing(6).into()
}

fn confirm_bar(confirm: &PackageConfirm) -> Element<'static, Message> {
    let prompt = match confirm {
        PackageConfirm::Cancel(names) => {
            format!(
                "Confirm cancel active/queued jobs in {} package(s)?",
                names.len()
            )
        }
        PackageConfirm::DeletePackageOnly(names) => {
            format!(
                "Confirm remove {} package label(s) (jobs kept)?",
                names.len()
            )
        }
        PackageConfirm::DeletePackageAndJobs(names) => {
            format!(
                "Confirm remove {} package(s) and inactive jobs (files kept)?",
                names.len()
            )
        }
    };
    row![
        text(prompt).size(12),
        button(text("Confirm").size(12))
            .padding([3, 10])
            .style(button::danger)
            .on_press(Message::Table(Msg::Pkg(PkgMsg::ExecuteConfirm))),
        button(text("Keep").size(12))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(Message::Table(Msg::Pkg(PkgMsg::CancelConfirm))),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}
