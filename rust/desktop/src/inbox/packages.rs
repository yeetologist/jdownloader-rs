use super::Msg;
use crate::{
    App, Message,
    pkg_ui::{
        DragItem, InlineRename, PersistedUiState,
        linkgrabber::{LinkDestinationPreview, PersistedLinkPackages},
    },
};
use iced::{
    Alignment::Center,
    Element, Fill,
    widget::{button, column, container, row, text, text_input},
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) enum LinkPkgMsg {
    SelectPackage(String, bool),
    StartRename(String),
    RenameDraft(String),
    CommitRename,
    CancelRename,
    MovePackage(String, isize),
    StartDrag(DragItem),
    DropOnPackage(String),
    CancelDrag,
    SetPriority(String, i32),
    MergeSelected(String),
    StartSplit(String),
    SplitDraft(String),
    CommitSplit,
    SplitByHost(String),
    OpenDestination(String),
    DestinationFolder(String),
    PreviewDestination,
    ApplyDestination,
    CloseDestination,
    CancelOverlay,
}

#[derive(Default)]
pub(crate) struct LinkPkgState {
    pub packages: PersistedLinkPackages,
    pub selected_packages: BTreeSet<String>,
    pub rename: Option<InlineRename>,
    pub drag: Option<DragItem>,
    pub split_source: Option<String>,
    pub split_name: String,
    pub dest_targets: Vec<String>,
    pub dest_folder: String,
    pub dest_preview: Option<LinkDestinationPreview>,
    pub notice: Option<String>,
}

impl LinkPkgState {
    pub(crate) fn load(state_dir: &std::path::Path) -> (BTreeSet<String>, Self) {
        let ui = PersistedUiState::load(state_dir);
        (
            ui.linkgrabber_collapsed,
            Self {
                packages: ui.linkgrabber,
                ..Self::default()
            },
        )
    }

    pub(crate) fn save(&self, state_dir: &std::path::Path, collapsed: &BTreeSet<String>) {
        let mut ui = PersistedUiState::load(state_dir);
        ui.linkgrabber_collapsed.clone_from(collapsed);
        ui.linkgrabber.clone_from(&self.packages);
        let _ = ui.save(state_dir);
    }

    pub(crate) fn clear_overlays(&mut self) {
        self.rename = None;
        self.drag = None;
        self.split_source = None;
        self.dest_targets.clear();
        self.dest_preview = None;
    }
}

impl App {
    pub(super) fn update_inbox_pkg(&mut self, msg: LinkPkgMsg) {
        match msg {
            LinkPkgMsg::OpenDestination(_)
            | LinkPkgMsg::DestinationFolder(_)
            | LinkPkgMsg::PreviewDestination
            | LinkPkgMsg::ApplyDestination
            | LinkPkgMsg::CloseDestination
            | LinkPkgMsg::CancelOverlay => self.update_inbox_pkg_dest(msg),
            LinkPkgMsg::MergeSelected(_)
            | LinkPkgMsg::StartSplit(_)
            | LinkPkgMsg::SplitDraft(_)
            | LinkPkgMsg::CommitSplit
            | LinkPkgMsg::SplitByHost(_) => self.update_inbox_pkg_merge_split(msg),
            other => self.update_inbox_pkg_basic(other),
        }
    }

    fn update_inbox_pkg_basic(&mut self, msg: LinkPkgMsg) {
        let links = &self.model.data.links;
        match msg {
            LinkPkgMsg::SelectPackage(name, on) => {
                for link in links {
                    if self.inbox.pkg.packages.package_of(link) == name {
                        if on {
                            self.inbox.selected.insert(link.id);
                        } else {
                            self.inbox.selected.remove(&link.id);
                        }
                    }
                }
                if on {
                    self.inbox.pkg.selected_packages.insert(name);
                } else {
                    self.inbox.pkg.selected_packages.remove(&name);
                }
            }
            LinkPkgMsg::StartRename(name) => {
                self.inbox.pkg.rename = Some(InlineRename {
                    original: name.clone(),
                    draft: name,
                });
                self.inbox.pkg.notice = None;
            }
            LinkPkgMsg::RenameDraft(draft) => {
                if let Some(rename) = &mut self.inbox.pkg.rename {
                    rename.draft = draft;
                }
            }
            LinkPkgMsg::CancelRename => self.inbox.pkg.rename = None,
            LinkPkgMsg::CommitRename => self.commit_inbox_rename(),
            LinkPkgMsg::MovePackage(name, delta) => {
                self.inbox.pkg.packages.move_package(links, &name, delta);
                self.inbox.heights.take();
                self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
            }
            LinkPkgMsg::StartDrag(item) => self.inbox.pkg.drag = Some(item),
            LinkPkgMsg::CancelDrag => self.inbox.pkg.drag = None,
            LinkPkgMsg::DropOnPackage(target) => self.handle_inbox_drop(&target),
            LinkPkgMsg::SetPriority(name, level) => {
                self.inbox.pkg.packages.set_priority(&[name], level);
                self.inbox.heights.take();
                self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
            }
            _ => (),
        }
    }

    fn commit_inbox_rename(&mut self) {
        let Some(rename) = self.inbox.pkg.rename.take() else {
            return;
        };
        let target = rename.draft.trim().to_owned();
        match self
            .inbox
            .pkg
            .packages
            .rename(&self.model.data.links, &rename.original, &target)
        {
            Ok(()) => {
                if self.inbox.collapsed.remove(&rename.original) {
                    self.inbox.collapsed.insert(target.clone());
                }
                self.inbox.heights.take();
                self.inbox.pkg.notice = Some(format!("Renamed package to {target}."));
                self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
            }
            Err(e) => self.inbox.pkg.notice = Some(e.to_owned()),
        }
    }

    fn handle_inbox_drop(&mut self, target: &str) {
        let Some(drag) = self.inbox.pkg.drag.take() else {
            return;
        };
        match drag {
            DragItem::Package(source) => {
                self.inbox
                    .pkg
                    .packages
                    .move_before(&self.model.data.links, &source, target);
                self.inbox.heights.take();
                self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
            }
            DragItem::Links(ids) => match self.inbox.pkg.packages.assign(&ids, target) {
                Ok(()) => {
                    self.inbox.heights.take();
                    self.inbox.pkg.notice =
                        Some(format!("Moved {} link(s) to {target}.", ids.len()));
                    self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                }
                Err(e) => self.inbox.pkg.notice = Some(e.to_owned()),
            },
            DragItem::Jobs(_) => (),
        }
    }

    fn update_inbox_pkg_merge_split(&mut self, msg: LinkPkgMsg) {
        let links = &self.model.data.links;
        match msg {
            LinkPkgMsg::MergeSelected(target) => {
                let sources: Vec<String> = self
                    .inbox
                    .pkg
                    .selected_packages
                    .iter()
                    .filter(|n| *n != &target)
                    .cloned()
                    .collect();
                let res = if sources.is_empty() {
                    let ids: Vec<u64> = self.inbox.selected.iter().copied().collect();
                    self.inbox
                        .pkg
                        .packages
                        .assign(&ids, &target)
                        .map(|()| ids.len())
                } else {
                    self.inbox.pkg.packages.merge(links, &sources, &target)
                };
                match res {
                    Ok(n) => {
                        self.inbox.heights.take();
                        self.inbox.pkg.notice = Some(format!("Merged {n} link(s) into {target}."));
                        self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                    }
                    Err(e) => self.inbox.pkg.notice = Some(e.to_owned()),
                }
            }
            LinkPkgMsg::StartSplit(source) => {
                self.inbox.pkg.split_source = Some(source.clone());
                self.inbox.pkg.split_name = format!("{source} - split");
            }
            LinkPkgMsg::SplitDraft(name) => self.inbox.pkg.split_name = name,
            LinkPkgMsg::CommitSplit => {
                if let Some(source) = self.inbox.pkg.split_source.take() {
                    let ids: Vec<u64> = self.inbox.selected.iter().copied().collect();
                    let new_name = self.inbox.pkg.split_name.trim().to_owned();
                    match self.inbox.pkg.packages.split(&source, &ids, &new_name) {
                        Ok(()) => {
                            self.inbox.heights.take();
                            self.inbox.pkg.notice =
                                Some(format!("Split {} link(s) into {new_name}.", ids.len()));
                            self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                        }
                        Err(e) => self.inbox.pkg.notice = Some(e.to_owned()),
                    }
                }
            }
            LinkPkgMsg::SplitByHost(source) => {
                let created = self.inbox.pkg.packages.split_by_host(links, &source);
                if created > 0 {
                    self.inbox.heights.take();
                    self.inbox.pkg.notice =
                        Some(format!("Split '{source}' into {created} host packages."));
                    self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                }
            }
            _ => (),
        }
    }

    fn update_inbox_pkg_dest(&mut self, msg: LinkPkgMsg) {
        let links = &self.model.data.links;
        match msg {
            LinkPkgMsg::OpenDestination(name) => {
                let targets = if self.inbox.pkg.selected_packages.contains(&name)
                    && self.inbox.pkg.selected_packages.len() > 1
                {
                    self.inbox.pkg.selected_packages.iter().cloned().collect()
                } else {
                    vec![name.clone()]
                };
                self.inbox.pkg.dest_folder = self.inbox.pkg.packages.folder_of(&name).to_owned();
                self.inbox.pkg.dest_targets = targets;
                self.inbox.pkg.dest_preview = None;
                self.inbox.pkg.notice = None;
            }
            LinkPkgMsg::DestinationFolder(folder) => {
                self.inbox.pkg.dest_folder = folder;
                self.inbox.pkg.dest_preview = None;
            }
            LinkPkgMsg::PreviewDestination => {
                let folder = self.inbox.pkg.dest_folder.trim().to_owned();
                match self.inbox.pkg.packages.preview_destination(
                    links,
                    &self.inbox.pkg.dest_targets,
                    &folder,
                ) {
                    Ok(preview) => {
                        self.inbox.pkg.dest_preview = Some(preview);
                        self.inbox.pkg.notice = None;
                    }
                    Err(e) => self.inbox.pkg.notice = Some(e.to_owned()),
                }
            }
            LinkPkgMsg::ApplyDestination => {
                let folder = self.inbox.pkg.dest_folder.trim().to_owned();
                match self
                    .inbox
                    .pkg
                    .packages
                    .apply_destination(&self.inbox.pkg.dest_targets, &folder)
                {
                    Ok(()) => {
                        let count = self.inbox.pkg.dest_targets.len();
                        self.inbox.pkg.dest_targets.clear();
                        self.inbox.pkg.dest_preview = None;
                        self.inbox.heights.take();
                        self.inbox.pkg.notice =
                            Some(format!("Updated destination for {count} package(s)."));
                        self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                    }
                    Err(e) => self.inbox.pkg.notice = Some(e.to_owned()),
                }
            }
            LinkPkgMsg::CloseDestination | LinkPkgMsg::CancelOverlay => {
                self.inbox.pkg.clear_overlays();
            }
            _ => (),
        }
    }
}

pub(super) fn banner<'a>(state: &'a LinkPkgState) -> Option<Element<'a, Message>> {
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    if let Some(rename) = &state.rename {
        rows.push(rename_bar(rename));
    }
    if let Some(drag) = &state.drag
        && let Some(bar) = drag_bar(drag)
    {
        rows.push(bar);
    }
    if let Some(source) = &state.split_source {
        rows.push(split_bar(source, &state.split_name));
    }
    if !state.dest_targets.is_empty() {
        rows.push(dest_bar(state));
    }
    if let Some(notice) = &state.notice {
        rows.push(text(notice.as_str()).size(12).into());
    }
    if rows.is_empty() {
        return None;
    }
    Some(
        container(column(rows).spacing(6))
            .width(Fill)
            .padding([6, 10])
            .style(container::rounded_box)
            .into(),
    )
}

fn rename_bar(rename: &InlineRename) -> Element<'_, Message> {
    row![
        text(format!("Rename package '{}':", rename.original)).size(12),
        text_input("New package name", &rename.draft)
            .size(12)
            .width(200)
            .on_input(|v| Message::Inbox(Msg::LinkPkg(LinkPkgMsg::RenameDraft(v))))
            .on_submit(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CommitRename))),
        button(text("Save").size(12))
            .padding([3, 8])
            .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CommitRename))),
        button(text("Cancel").size(12))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CancelRename))),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

fn drag_bar(drag: &DragItem) -> Option<Element<'static, Message>> {
    let label = match drag {
        DragItem::Package(name) => format!("Dragging package '{name}' — click Drop on target"),
        DragItem::Links(ids) => format!("Dragging {} link(s) — click Drop on target", ids.len()),
        DragItem::Jobs(_) => return None,
    };
    Some(
        row![
            text(label).size(12),
            button(text("Cancel drag").size(12))
                .padding([2, 8])
                .style(button::subtle)
                .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CancelDrag))),
        ]
        .spacing(8)
        .align_y(Center)
        .into(),
    )
}

fn split_bar<'a>(source: &'a str, draft: &'a str) -> Element<'a, Message> {
    row![
        text(format!("Split selected links from '{source}' into:")).size(12),
        text_input("New package name", draft)
            .size(12)
            .width(200)
            .on_input(|v| Message::Inbox(Msg::LinkPkg(LinkPkgMsg::SplitDraft(v))))
            .on_submit(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CommitSplit))),
        button(text("Create split").size(12))
            .padding([3, 8])
            .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CommitSplit))),
        button(text("Cancel").size(12))
            .padding([3, 8])
            .style(button::subtle)
            .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CancelOverlay))),
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

fn dest_bar<'a>(state: &'a LinkPkgState) -> Element<'a, Message> {
    let mut rows: Vec<Element<'a, Message>> = vec![
        row![
            text(format!(
                "Destination for {} package(s):",
                state.dest_targets.len()
            ))
            .size(12),
            text_input("/path/to/folder", &state.dest_folder)
                .size(12)
                .width(Fill)
                .on_input(|v| Message::Inbox(Msg::LinkPkg(LinkPkgMsg::DestinationFolder(v))))
                .on_submit(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::PreviewDestination))),
            button(text("Preview").size(12))
                .padding([3, 8])
                .style(button::secondary)
                .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::PreviewDestination))),
            button(text("Apply").size(12))
                .padding([3, 8])
                .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::ApplyDestination))),
            button(text("Close").size(12))
                .padding([3, 8])
                .style(button::subtle)
                .on_press(Message::Inbox(Msg::LinkPkg(LinkPkgMsg::CloseDestination))),
        ]
        .spacing(8)
        .align_y(Center)
        .into(),
    ];
    if let Some(preview) = &state.dest_preview {
        rows.push(
            text(format!(
                "Preview: {} link(s) -> {}, {} filename conflict(s)",
                preview.rows.len(),
                preview.folder.display(),
                preview.conflicts
            ))
            .size(12)
            .into(),
        );
    }
    column(rows).spacing(6).into()
}
