pub mod controls;
mod keys;
pub mod packages;
mod view;

use crate::{
    App, Message,
    cli::Error,
    model::{Action, Command, Job, Model},
};
use iced::{Task, keyboard::Modifiers, widget::operation, widget::scrollable};
pub use keys::{Nav, listen};
use std::{
    borrow::Cow,
    collections::{BTreeSet, VecDeque},
};

const PAGE: usize = 25;
const LIST: &str = "download-rows";
const ACTIONS: [(Action, &str); 3] = [
    (Action::Pause, "Pause"),
    (Action::Resume, "Resume"),
    (Action::Cancel, "Cancel"),
];

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Key {
    #[default]
    Id,
    File,
    State,
    Progress,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Column {
    Id,
    State,
    Progress,
    Actions,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Group {
    #[default]
    None,
    Package,
    Folder,
    Kind,
}

#[derive(Clone)]
pub enum Msg {
    Filter(String),
    Sort(Key),
    Page(usize),
    Check(u64, bool),
    CheckPage(bool),
    CheckGroup(String, bool),
    All,
    Invert,
    Clear,
    Click(u64),
    Menu(u64),
    Copy(u64, bool),
    Bulk(Action),
    Sent(u64, Action, Result<(), Error>),
    Column(Column, bool),
    Options,
    Group(Group),
    Collapse(String),
    Detail,
    Modifiers(Modifiers),
    Key(Nav, bool),
    Toolbar(controls::ToolbarEvent),
    Context(u64, controls::ContextAction),
    QueueSubmitted(Result<String, crate::cli::Error>),
    Pkg(packages::PkgMsg),
}

#[derive(Default)]
pub struct Table {
    filter: String,
    key: Key,
    descending: bool,
    page: usize,
    selected: BTreeSet<u64>,
    menu: Option<u64>,
    pending: VecDeque<u64>,
    hidden: BTreeSet<Column>,
    options: bool,
    group: Group,
    collapsed: BTreeSet<String>,
    focus: Option<u64>,
    anchor: Option<u64>,
    detail_hidden: bool,
    pub(crate) modifiers: Modifiers,
    pub toolbar: controls::ToolbarState,
    pub properties: Option<controls::PropertiesDraft>,
    pub widths: crate::layout::Widths,
    pub pkg: packages::DownloadsPackageState,
}

struct Head {
    key: String,
    ids: Vec<u64>,
    progress: Option<u16>,
    metrics: crate::pkg_ui::PackageMetrics,
    priority: Option<i32>,
    is_package: bool,
    collapsed: bool,
}

enum Item<'a> {
    Head(Head),
    Job(&'a Job),
}

struct Page<'a> {
    items: Vec<Item<'a>>,
    jobs: Vec<&'a Job>,
    index: usize,
    count: usize,
    total: usize,
}

fn matches_filter(job: &Job, query: &str) -> bool {
    if let Some(id) = query.strip_prefix('#') {
        return id.parse() == Ok(job.id);
    }
    query.is_empty()
        || job.name.to_lowercase().contains(query)
        || job.state.to_lowercase().contains(query)
}

fn permille(job: &Job) -> Option<u16> {
    if job.state == "Completed" {
        Some(1000)
    } else {
        job.progress
    }
}

fn split(name: &str) -> (&str, &str) {
    name.rsplit_once(['/', '\\']).unwrap_or(("", name))
}

fn group_key(job: &Job, group: Group) -> Cow<'_, str> {
    match group {
        Group::None | Group::Package => Cow::Borrowed(""),
        Group::Folder => Cow::Borrowed(split(&job.name).0),
        Group::Kind => Cow::Owned(
            split(&job.name)
                .1
                .rsplit_once('.')
                .map_or_else(String::new, |(_, ext)| ext.to_lowercase()),
        ),
    }
}

fn average(jobs: &[&Job]) -> Option<u16> {
    let known: Vec<u32> = jobs
        .iter()
        .filter_map(|j| permille(j).map(u32::from))
        .collect();
    let len = u32::try_from(known.len()).ok().filter(|n| *n > 0)?;
    u16::try_from(known.iter().sum::<u32>() / len).ok()
}

impl Table {
    fn sorted<'a>(&self, model: &'a Model) -> Vec<&'a Job> {
        let query = self.filter.trim().to_lowercase();
        let mut jobs: Vec<_> = model
            .data
            .jobs
            .values()
            .filter(|job| matches_filter(job, &query))
            .collect();
        match self.key {
            Key::Id => (),
            Key::File => jobs.sort_by_cached_key(|j| j.name.to_lowercase()),
            Key::State => jobs.sort_by_key(|j| &j.state),
            Key::Progress => jobs.sort_by_key(|j| permille(j)),
        }
        if self.descending {
            jobs.reverse();
        }
        if self.group != Group::None {
            jobs.sort_by_cached_key(|j| group_key(j, self.group).into_owned());
        }
        jobs
    }

    pub fn load_collapsed(&mut self, state_dir: &std::path::Path) {
        self.collapsed = crate::pkg_ui::PersistedUiState::load(state_dir).downloads_collapsed;
    }

    fn items<'a>(&self, model: &'a Model) -> (Vec<Item<'a>>, usize) {
        let jobs = self.sorted(model);
        let total = jobs.len();
        if self.group == Group::None {
            return (jobs.into_iter().map(Item::Job).collect(), total);
        }
        if self.group == Group::Package {
            return (self.package_items(model, &jobs), total);
        }
        let mut items = Vec::with_capacity(total);
        for chunk in jobs.chunk_by(|a, b| group_key(a, self.group) == group_key(b, self.group)) {
            let key = chunk
                .first()
                .map_or_else(String::new, |j| group_key(j, self.group).into_owned());
            let collapsed = self.collapsed.contains(&key);
            let metrics = crate::pkg_ui::aggregate_jobs(chunk);
            items.push(Item::Head(Head {
                ids: chunk.iter().map(|j| j.id).collect(),
                progress: metrics.progress_permille.or_else(|| average(chunk)),
                metrics,
                priority: None,
                is_package: false,
                collapsed,
                key,
            }));
            if !collapsed {
                items.extend(chunk.iter().copied().map(Item::Job));
            }
        }
        (items, total)
    }

    fn package_items<'a>(&self, model: &'a Model, jobs: &[&'a Job]) -> Vec<Item<'a>> {
        let index = crate::pkg_ui::PackageIndex::from_tree(&model.data.package_tree);
        let mut by_pkg: std::collections::BTreeMap<String, Vec<&'a Job>> =
            std::collections::BTreeMap::new();
        let mut unassigned: Vec<&'a Job> = Vec::new();
        for &job in jobs {
            if let Some(pkg) = index.by_job.get(&job.id) {
                by_pkg.entry(pkg.clone()).or_default().push(job);
            } else {
                unassigned.push(job);
            }
        }
        let mut items = Vec::with_capacity(jobs.len() + model.data.package_tree.len());
        for node in &model.data.package_tree {
            let members = by_pkg.remove(&node.name).unwrap_or_default();
            if members.is_empty() && !self.filter.trim().is_empty() {
                continue;
            }
            let collapsed = self.collapsed.contains(&node.name);
            let metrics = crate::pkg_ui::aggregate_jobs(&members);
            items.push(Item::Head(Head {
                key: node.name.clone(),
                ids: members.iter().map(|j| j.id).collect(),
                progress: metrics.progress_permille,
                metrics,
                priority: Some(node.priority),
                is_package: true,
                collapsed,
            }));
            if !collapsed {
                items.extend(members.into_iter().map(Item::Job));
            }
        }
        if !unassigned.is_empty() {
            let key = String::new();
            let collapsed = self.collapsed.contains(&key);
            let metrics = crate::pkg_ui::aggregate_jobs(&unassigned);
            items.push(Item::Head(Head {
                key,
                ids: unassigned.iter().map(|j| j.id).collect(),
                progress: metrics.progress_permille,
                metrics,
                priority: None,
                is_package: false,
                collapsed,
            }));
            if !collapsed {
                items.extend(unassigned.into_iter().map(Item::Job));
            }
        }
        items
    }

    fn visible<'a>(&self, model: &'a Model) -> Vec<(usize, &'a Job)> {
        self.items(model)
            .0
            .into_iter()
            .enumerate()
            .filter_map(|(i, item)| match item {
                Item::Job(job) => Some((i, job)),
                Item::Head(_) => None,
            })
            .collect()
    }

    fn rows<'a>(&self, model: &'a Model) -> Page<'a> {
        let (items, total) = self.items(model);
        let count = items.len().div_ceil(PAGE).max(1);
        let index = self.page.min(count - 1);
        let items: Vec<_> = items.into_iter().skip(index * PAGE).take(PAGE).collect();
        let jobs = items
            .iter()
            .filter_map(|item| match item {
                Item::Job(job) => Some(*job),
                Item::Head(_) => None,
            })
            .collect();
        Page {
            items,
            jobs,
            index,
            count,
            total,
        }
    }

    pub fn reconcile(&mut self, model: &Model) {
        let query = self.filter.trim().to_lowercase();
        let keep = |id: &u64| {
            model
                .data
                .jobs
                .get(id)
                .is_some_and(|j| matches_filter(j, &query))
        };
        self.selected.retain(keep);
        self.focus = self.focus.filter(keep);
        self.anchor = self.anchor.filter(keep);
        if self.page > 0 || self.menu.is_some() {
            let page = self.rows(model);
            self.page = page.index;
            self.menu = self.menu.filter(|id| page.jobs.iter().any(|j| j.id == *id));
        }
    }

    fn filter(&mut self, query: String) {
        self.filter = query;
        self.selected.clear();
        self.page = 0;
    }

    fn sort(&mut self, key: Key) {
        self.descending = self.key == key && !self.descending;
        self.key = key;
        self.page = 0;
    }

    fn regroup(&mut self, group: Group) {
        if self.group != group && group != Group::Package {
            self.collapsed.clear();
        }
        self.group = group;
        self.page = 0;
    }

    fn check_page(&mut self, model: &Model, checked: bool) {
        for job in self.rows(model).jobs {
            self.check(job.id, checked);
        }
    }

    fn check_group(&mut self, model: &Model, key: &str, checked: bool) {
        if self.group == Group::Package {
            let index = crate::pkg_ui::PackageIndex::from_tree(&model.data.package_tree);
            for job in self.sorted(model) {
                if index.by_job.get(&job.id).map_or("", String::as_str) == key {
                    self.check(job.id, checked);
                }
            }
            if !key.is_empty() {
                if checked {
                    self.pkg.selected_packages.insert(key.to_owned());
                } else {
                    self.pkg.selected_packages.remove(key);
                }
            }
            return;
        }
        for job in self.sorted(model) {
            if group_key(job, self.group) == key {
                self.check(job.id, checked);
            }
        }
    }

    fn check_all(&mut self, model: &Model) {
        self.selected
            .extend(self.sorted(model).iter().map(|j| j.id));
    }

    fn invert(&mut self, model: &Model) {
        for job in self.sorted(model) {
            let on = !self.selected.contains(&job.id);
            self.check(job.id, on);
        }
    }

    fn check(&mut self, id: u64, checked: bool) {
        if checked {
            self.selected.insert(id);
        } else {
            self.selected.remove(&id);
        }
    }

    fn click(&mut self, model: &Model, id: u64) {
        self.menu = None;
        if self.modifiers.shift() {
            self.extend(model, id);
        } else if self.modifiers.command() {
            let on = !self.selected.contains(&id);
            self.check(id, on);
            self.anchor = Some(id);
        } else {
            self.anchor = Some(id);
        }
        self.focus = Some(id);
    }

    fn extend(&mut self, model: &Model, id: u64) {
        let visible = self.visible(model);
        let at = |target| visible.iter().position(|(_, j)| j.id == target);
        let Some(end) = at(id) else { return };
        let start = self.anchor.and_then(at).unwrap_or(end);
        let (low, high) = (start.min(end), start.max(end));
        self.selected
            .extend(visible[low..=high].iter().map(|(_, j)| j.id));
    }

    fn step(&mut self, model: &Model, delta: isize, extend: bool) -> Option<f32> {
        let visible = self.visible(model);
        let last = visible.len().checked_sub(1)?;
        let current = self
            .focus
            .and_then(|id| visible.iter().position(|(_, j)| j.id == id));
        let target = match current {
            Some(at) => at.saturating_add_signed(delta).min(last),
            None if delta < 0 => last,
            None => usize::try_from(delta - 1).unwrap_or(0).min(last),
        };
        let (item, job) = visible[target];
        self.focus = Some(job.id);
        self.menu = None;
        if extend {
            self.extend(model, job.id);
        } else {
            self.anchor = Some(job.id);
        }
        self.page = item / PAGE;
        let rows = self.rows(model).items.len().saturating_sub(1).max(1);
        let ratio = |n: usize| f32::from(u16::try_from(n).unwrap_or(u16::MAX));
        Some(ratio(item % PAGE) / ratio(rows))
    }

    fn escape(&mut self) {
        if self.menu.take().is_some() || self.options {
            self.options = false;
        } else if !self.selected.is_empty() {
            self.selected.clear();
        } else {
            self.focus = None;
        }
    }

    fn targets(&self, model: &Model, action: Action) -> Vec<u64> {
        if self.selected.is_empty() {
            self.focus
                .filter(|&id| model.enabled(Command::Control(id, action)))
                .into_iter()
                .collect()
        } else {
            self.eligible(model, action).collect()
        }
    }

    fn eligible<'a>(&'a self, model: &'a Model, action: Action) -> impl Iterator<Item = u64> + 'a {
        self.selected
            .iter()
            .copied()
            .filter(move |&id| model.enabled(Command::Control(id, action)))
    }

    fn start(&mut self, model: &Model, action: Action) -> bool {
        let ids: VecDeque<_> = self.eligible(model, action).collect();
        self.queue(ids)
    }

    fn queue(&mut self, ids: VecDeque<u64>) -> bool {
        if ids.is_empty() {
            return false;
        }
        self.pending = ids;
        self.menu = None;
        true
    }

    fn next(&mut self, model: &mut Model, action: Action) -> Option<u64> {
        while let Some(&id) = self.pending.front() {
            if model.begin(Command::Control(id, action)) {
                return Some(id);
            }
            self.pending.pop_front();
        }
        None
    }

    fn finish(&mut self, model: &mut Model, id: u64, action: Action, result: Result<(), Error>) {
        model.finish(Command::Control(id, action), result);
        if result.is_ok() {
            self.pending.pop_front();
            self.selected.remove(&id);
        } else {
            self.pending.clear();
        }
    }
}

fn snap(y: f32) -> Task<Message> {
    operation::snap_to(LIST, scrollable::RelativeOffset { x: 0.0, y })
}

impl App {
    pub fn update_table(&mut self, msg: Msg) -> Task<Message> {
        if let Msg::Pkg(pkg_msg) = msg {
            return self.update_table_pkg(pkg_msg);
        }
        if let Msg::Collapse(key) = msg {
            self.table.adjust(&self.model, Msg::Collapse(key));
            packages::save_downloads_collapsed(&self.cli.state, &self.table.collapsed);
            return Task::none();
        }
        let table = &mut self.table;
        let model = &mut self.model;
        match msg {
            Msg::Filter(query) => table.filter(query),
            Msg::Sort(key) => table.sort(key),
            Msg::Page(page) => table.page = page,
            Msg::Group(group) => table.regroup(group),
            Msg::Copy(id, folder) => {
                table.menu = None;
                return model.data.jobs.get(&id).map_or_else(Task::none, |job| {
                    let value = if folder {
                        split(&job.name).0
                    } else {
                        &job.name
                    };
                    iced::clipboard::write(value.to_owned())
                });
            }
            Msg::Bulk(action) => {
                if table.start(model, action) {
                    return self.send_next(action);
                }
                return Task::none();
            }
            Msg::Sent(id, action, result) => {
                table.finish(model, id, action, result);
                return self.send_next(action);
            }
            Msg::Key(nav, shift) if model.tab == crate::model::Tab::Links => {
                return self.update_inbox(crate::inbox::Msg::Nav(nav, shift));
            }
            Msg::Key(nav, shift) => {
                if table.pkg.is_editing_text() {
                    if nav == Nav::Escape {
                        table.pkg.clear_transients();
                        table.pkg.destination = None;
                    }
                    return Task::none();
                }
                return self.navigate(nav, shift);
            }
            Msg::Toolbar(event) => {
                table.toolbar.apply(&event);
                return self.submit_toolbar_event(&event);
            }
            Msg::Context(id, action) => {
                table.menu = None;
                return self.apply_context_action(id, action);
            }
            Msg::QueueSubmitted(result) => {
                if let Err(err) = result {
                    self.model.error = Some(err);
                }
                return Task::none();
            }
            other => {
                table.adjust(model, other);
                return Task::none();
            }
        }
        table.menu = None;
        snap(0.0)
    }

    fn navigate(&mut self, nav: Nav, shift: bool) -> Task<Message> {
        let table = &mut self.table;
        let model = &self.model;
        let offset = match nav {
            Nav::Move(delta) => table.step(model, delta, shift),
            Nav::Toggle => {
                if let Some(id) = table.focus {
                    let on = !table.selected.contains(&id);
                    table.check(id, on);
                }
                None
            }
            Nav::All => {
                table.check_all(model);
                None
            }
            Nav::Escape => {
                table.escape();
                None
            }
            Nav::Detail => {
                table.detail_hidden = !table.detail_hidden;
                None
            }
            Nav::CopySelected => {
                let ids: Vec<u64> = if table.selected.is_empty() {
                    table.focus.into_iter().collect()
                } else {
                    table.selected.iter().copied().collect()
                };
                let joined = ids
                    .into_iter()
                    .filter_map(|id| model.data.jobs.get(&id).map(|job| job.name.as_str()))
                    .collect::<Vec<_>>()
                    .join("\n");
                return if joined.is_empty() {
                    Task::none()
                } else {
                    iced::clipboard::write(joined)
                };
            }
            Nav::Refresh => return self.refresh(),
            Nav::Collapse
            | Nav::Expand
            | Nav::Rename
            | Nav::ReorderUp
            | Nav::ReorderDown
            | Nav::ReorderTop
            | Nav::ReorderBottom => return self.navigate_package(nav),
            Nav::FocusFilter | Nav::ConfirmOrOpen | Nav::Paste => None,
            Nav::Act(action) => {
                let ids = table.targets(model, action).into();
                return if table.queue(ids) {
                    self.send_next(action)
                } else {
                    Task::none()
                };
            }
        };
        offset.map_or_else(Task::none, snap)
    }

    fn navigate_package(&mut self, nav: Nav) -> Task<Message> {
        let Some(id) = self.table.focus else {
            return Task::none();
        };
        match nav {
            Nav::Collapse if self.table.group != Group::None => {
                if let Some(key) = self.focused_group_key(id)
                    && self.table.collapsed.insert(key)
                {
                    packages::save_downloads_collapsed(&self.cli.state, &self.table.collapsed);
                }
            }
            Nav::Expand if self.table.group != Group::None => {
                if let Some(key) = self.focused_group_key(id)
                    && self.table.collapsed.remove(&key)
                {
                    packages::save_downloads_collapsed(&self.cli.state, &self.table.collapsed);
                }
            }
            Nav::Rename if self.table.group == Group::Package => {
                if let Some(pkg) =
                    crate::pkg_ui::PackageIndex::from_tree(&self.model.data.package_tree)
                        .by_job
                        .get(&id)
                        .cloned()
                {
                    return self.update_table_pkg(packages::PkgMsg::StartRename(pkg));
                }
            }
            Nav::ReorderUp | Nav::ReorderDown | Nav::ReorderTop | Nav::ReorderBottom
                if self.table.group == Group::Package =>
            {
                if let Some(pkg) =
                    crate::pkg_ui::PackageIndex::from_tree(&self.model.data.package_tree)
                        .by_job
                        .get(&id)
                        .cloned()
                {
                    let dir = match nav {
                        Nav::ReorderUp => "up",
                        Nav::ReorderDown => "down",
                        Nav::ReorderTop => "top",
                        _ => "bottom",
                    };
                    return self.update_table_pkg(packages::PkgMsg::MovePackage(pkg, dir));
                }
            }
            _ => (),
        }
        Task::none()
    }

    fn focused_group_key(&self, id: u64) -> Option<String> {
        if self.table.group == Group::Package {
            let index = crate::pkg_ui::PackageIndex::from_tree(&self.model.data.package_tree);
            return Some(index.by_job.get(&id).cloned().unwrap_or_default());
        }
        self.model
            .data
            .jobs
            .get(&id)
            .map(|job| group_key(job, self.table.group).into_owned())
    }

    fn apply_context_action(&mut self, id: u64, action: controls::ContextAction) -> Task<Message> {
        match action {
            controls::ContextAction::Pause => {
                if self.table.queue(VecDeque::from([id])) {
                    return self.send_next(Action::Pause);
                }
            }
            controls::ContextAction::Resume => {
                if self.table.queue(VecDeque::from([id])) {
                    return self.send_next(Action::Resume);
                }
            }
            controls::ContextAction::RetryFailed => {
                if self.table.queue(VecDeque::from([id])) {
                    return self.send_next(Action::Retry);
                }
            }
            controls::ContextAction::Cancel => {
                if self.table.queue(VecDeque::from([id])) {
                    return self.send_next(Action::Cancel);
                }
            }
            controls::ContextAction::CopySafeUrl => {
                if let Some(job) = self.model.data.jobs.get(&id)
                    && let Some(safe) = controls::safe_url_for_copy(&job.name)
                {
                    return iced::clipboard::write(safe);
                }
            }
            controls::ContextAction::CopyPath => {
                if let Some(job) = self.model.data.jobs.get(&id) {
                    return iced::clipboard::write(job.name.clone());
                }
            }
            controls::ContextAction::ToggleStopMark => {
                self.table.toolbar.stop_mark = match &self.table.toolbar.stop_mark {
                    controls::StopMarkBadge::Job(cur) if *cur == id => {
                        if let Some(job) = self.model.data.jobs.get(&id) {
                            let (folder, _) = split(&job.name);
                            controls::StopMarkBadge::Package(folder.to_owned())
                        } else {
                            controls::StopMarkBadge::None
                        }
                    }
                    controls::StopMarkBadge::Package(_) => controls::StopMarkBadge::None,
                    _ => controls::StopMarkBadge::Job(id),
                };
            }
            controls::ContextAction::Properties | controls::ContextAction::Rename => {
                if let Some(job) = self.model.data.jobs.get(&id) {
                    let (folder, file) = split(&job.name);
                    let draft = controls::PropertiesDraft {
                        job_id: id,
                        package: folder.to_owned(),
                        file_name: file.to_owned(),
                        destination_dir: std::path::PathBuf::from(folder),
                        priority: controls::PriorityLevel::from_signed(0),
                        enabled: true,
                        status: controls::RuntimeBadge::from_state(&job.state),
                        pending_reset_confirm: false,
                        pending_delete_confirm: false,
                    };
                    let _ = draft.validate_save();
                    let _ = draft.confirm_reset();
                    let _ = draft.confirm_delete();
                    self.table.properties = Some(draft);
                    self.table.detail_hidden = false;
                }
            }
            controls::ContextAction::SetPriority(level) => {
                let signed = level.as_signed();
                if let Some(draft) = &mut self.table.properties
                    && draft.job_id == id
                {
                    draft.priority = level;
                }
                return self.submit_queue_args(vec![
                    "priority".to_owned(),
                    id.to_string(),
                    signed.to_string(),
                ]);
            }
            controls::ContextAction::OpenFolder => {
                return Task::done(Message::Desktop(crate::desktop::Msg::Reveal(id)));
            }
            other => return self.submit_context_queue_action(id, other),
        }
        Task::none()
    }

    fn submit_context_queue_action(
        &self,
        id: u64,
        action: controls::ContextAction,
    ) -> Task<Message> {
        let dir = match action {
            controls::ContextAction::MoveUp => Some("up"),
            controls::ContextAction::MoveDown => Some("down"),
            controls::ContextAction::MoveTop => Some("top"),
            controls::ContextAction::MoveBottom => Some("bottom"),
            _ => None,
        };
        if let Some(dir) = dir {
            return self.submit_queue_args(vec!["move".to_owned(), dir.to_owned(), id.to_string()]);
        }
        if matches!(action, controls::ContextAction::ForceStart) {
            return self.submit_queue_args(vec!["force-start".to_owned(), id.to_string()]);
        }
        Task::none()
    }

    fn submit_toolbar_event(&self, event: &controls::ToolbarEvent) -> Task<Message> {
        match event {
            controls::ToolbarEvent::Start => self.submit_queue_args(vec!["start".to_owned()]),
            controls::ToolbarEvent::PauseToggle => {
                let verb = if self.table.toolbar.mode == controls::GlobalQueueMode::Paused {
                    "pause"
                } else {
                    "resume"
                };
                self.submit_queue_args(vec![verb.to_owned()])
            }
            controls::ToolbarEvent::GracefulStop => {
                self.submit_queue_args(vec!["stop-graceful".to_owned()])
            }
            controls::ToolbarEvent::SafeStop => {
                self.submit_queue_args(vec!["stop-safe".to_owned()])
            }
            controls::ToolbarEvent::ToggleStopMark => {
                let args = match &self.table.toolbar.stop_mark {
                    controls::StopMarkBadge::None => {
                        vec!["stop-mark".to_owned(), "clear".to_owned()]
                    }
                    controls::StopMarkBadge::Job(id) => {
                        vec!["stop-mark".to_owned(), "job".to_owned(), id.to_string()]
                    }
                    controls::StopMarkBadge::Package(pkg) => {
                        vec!["stop-mark".to_owned(), "package".to_owned(), pkg.clone()]
                    }
                    controls::StopMarkBadge::Hidden => {
                        vec!["stop-mark".to_owned(), "random".to_owned()]
                    }
                };
                self.submit_queue_args(args)
            }
            controls::ToolbarEvent::RetryFailed | controls::ToolbarEvent::ToggleSpeedLimit => {
                Task::none()
            }
        }
    }

    fn submit_queue_args(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(async move { cli.queue_command(&args).await }, |r| {
            Message::Table(Msg::QueueSubmitted(r))
        })
    }

    fn send_next(&mut self, action: Action) -> Task<Message> {
        let Some(id) = self.table.next(&mut self.model, action) else {
            return self.refresh();
        };
        let cli = self.cli.clone();
        Task::perform(
            async move { cli.run(Command::Control(id, action), String::new()).await },
            move |result| Message::Table(Msg::Sent(id, action, result)),
        )
    }
}

impl Table {
    fn adjust(&mut self, model: &Model, msg: Msg) {
        match msg {
            Msg::Menu(id) => {
                self.menu = (self.menu != Some(id)).then_some(id);
                self.focus = Some(id);
            }
            Msg::Check(id, checked) if model.data.jobs.contains_key(&id) => {
                self.check(id, checked);
                self.anchor = Some(id);
                self.menu = None;
            }
            Msg::CheckPage(checked) => self.check_page(model, checked),
            Msg::CheckGroup(key, checked) => self.check_group(model, &key, checked),
            Msg::All => self.check_all(model),
            Msg::Invert => self.invert(model),
            Msg::Clear => self.selected.clear(),
            Msg::Click(id) => self.click(model, id),
            Msg::Column(column, shown) => {
                if shown {
                    self.hidden.remove(&column);
                } else {
                    self.hidden.insert(column);
                }
            }
            Msg::Options => self.options = !self.options,
            Msg::Collapse(key) => {
                if !self.collapsed.remove(&key) {
                    self.collapsed.insert(key);
                }
                let count = self.items(model).0.len().div_ceil(PAGE).max(1);
                self.page = self.page.min(count - 1);
            }
            Msg::Detail => self.detail_hidden = !self.detail_hidden,
            Msg::Modifiers(modifiers) => self.modifiers = modifiers,
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Work;
    use iced::keyboard::Modifiers;

    fn queue(lines: &[&str]) -> Model {
        let mut model = Model::default();
        for line in lines {
            let job = Job::parse(line, false).unwrap();
            model.data.jobs.insert(job.id, job);
        }
        model
    }

    fn ids(table: &Table, model: &Model) -> Vec<u64> {
        table.rows(model).jobs.iter().map(|job| job.id).collect()
    }

    #[test]
    fn sorts_both_ways_using_displayed_progress_and_live_updates() {
        let mut model = queue(&["3 Queued Alpha", "1 Completed beta", "2 Queued Zebra"]);
        let mut table = Table::default();
        assert_eq!(ids(&table, &model), [1, 2, 3]);
        table.sort(Key::File);
        assert_eq!(ids(&table, &model), [3, 1, 2]);
        table.sort(Key::File);
        assert_eq!(ids(&table, &model), [2, 1, 3]);
        assert!(model.begin(Command::Start));
        model.snapshot(Ok(vec![
            Job::parse("2 Running 1/4 bytes (ETA 3s)", true).unwrap(),
            Job::parse("3 Running 5/-- bytes (ETA --)", true).unwrap(),
        ]));
        table.sort(Key::Progress);
        assert_eq!(ids(&table, &model), [3, 2, 1]);
        assert_eq!(permille(&model.data.jobs[&2]), Some(250));
        assert_eq!(permille(&model.data.jobs[&1]), Some(1000));
        model.snapshot(Ok(vec![
            Job::parse("3 Running 3/4 bytes (ETA 1s)", true).unwrap(),
        ]));
        assert_eq!(ids(&table, &model), [2, 3, 1]);
        table.sort(Key::State);
        assert_eq!(ids(&table, &model), [1, 2, 3]);
    }

    #[test]
    fn filters_by_name_state_or_exact_id_and_drops_hidden_selections() {
        let mut model = queue(&["1 Paused ab.zip", "12 Running ABC.txt"]);
        let mut table = Table::default();
        table.filter(" AB ".into());
        assert_eq!(ids(&table, &model), [1, 12]);
        table.check_page(&model, true);
        table.filter("#1".into());
        assert!(table.selected.is_empty());
        assert_eq!(ids(&table, &model), [1]);
        table.filter("running".into());
        assert_eq!(ids(&table, &model), [12]);
        table.check(12, true);
        table.menu = Some(12);
        model.running = true;
        model.snapshot(Ok(vec![
            Job::parse("12 Completed 1/1 bytes done", true).unwrap(),
        ]));
        table.reconcile(&model);
        assert_eq!(table.rows(&model).total, 0);
        assert!(table.selected.is_empty());
        assert!(table.menu.is_none());
    }

    #[test]
    fn page_selection_survives_sort_but_not_removed_jobs() {
        let mut model = Model::default();
        for id in 1..=PAGE + 1 {
            let job = Job::parse(&format!("{id} Queued demo"), false).unwrap();
            model.data.jobs.insert(job.id, job);
        }
        let mut table = Table::default();
        assert_eq!(table.rows(&model).count, 2);
        table.check_page(&model, true);
        assert_eq!(table.selected.len(), PAGE);
        table.page = 1;
        table.check_page(&model, true);
        assert_eq!(table.selected.len(), PAGE + 1);
        table.sort(Key::Id);
        assert_eq!(table.page, 0);
        table.check_page(&model, false);
        assert_eq!(table.selected, BTreeSet::from([1]));
        table.page = 1;
        model.data.jobs.remove(&1);
        table.reconcile(&model);
        assert_eq!(table.page, 0);
        assert_eq!(table.rows(&model).count, 1);
        assert!(table.selected.is_empty());
    }

    #[test]
    fn bulk_serializes_and_rechecks_eligibility_between_live_requests() {
        let mut model = queue(&["1 Queued a", "2 Paused b", "3 Queued c", "4 Queued d"]);
        let mut table = Table::default();
        table.check_page(&model, true);
        model.work = Work::Loading;
        assert!(!table.start(&model, Action::Pause));
        model.work = Work::Idle;
        assert!(model.begin(Command::Start));
        assert!(table.start(&model, Action::Resume));
        assert!(table.start(&model, Action::Pause));
        assert_eq!(table.next(&mut model, Action::Pause), Some(1));
        assert!(!table.start(&model, Action::Cancel));
        assert!(!model.enabled(Command::Control(4, Action::Pause)));
        model.snapshot(Ok(vec![
            Job::parse("3 Completed 1/1 bytes done", true).unwrap(),
        ]));
        table.finish(&mut model, 1, Action::Pause, Ok(()));
        assert_eq!(table.next(&mut model, Action::Pause), Some(4));
        table.finish(&mut model, 4, Action::Pause, Ok(()));
        assert_eq!(table.next(&mut model, Action::Pause), None);
        assert_eq!(table.selected, BTreeSet::from([2, 3]));
        assert!(model.running);
    }

    #[test]
    fn bulk_stops_on_error_and_preserves_unsent_selection() {
        let mut model = queue(&["1 Paused a", "2 Failed b", "3 Paused c"]);
        let mut table = Table::default();
        table.check_page(&model, true);
        assert!(table.start(&model, Action::Resume));
        assert_eq!(table.next(&mut model, Action::Resume), Some(1));
        table.finish(&mut model, 1, Action::Resume, Ok(()));
        assert_eq!(table.next(&mut model, Action::Resume), Some(2));
        table.finish(&mut model, 2, Action::Resume, Err(Error::Control));
        assert_eq!(table.next(&mut model, Action::Resume), None);
        assert_eq!(model.error, Some(Error::Control));
        assert!(model.idle());
        assert_eq!(table.selected, BTreeSet::from([2, 3]));
    }

    #[test]
    fn groups_by_folder_or_type_with_collapse_and_group_selection() {
        let model = queue(&[
            "1 Queued b/two.ZIP",
            "2 Completed a/one.txt",
            "3 Queued b/three.txt",
            "4 Queued loose",
        ]);
        let mut table = Table::default();
        table.regroup(Group::Folder);
        let heads: Vec<_> = table
            .rows(&model)
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Head(head) => Some((head.key.clone(), head.ids.clone(), head.progress)),
                Item::Job(_) => None,
            })
            .collect();
        assert_eq!(
            heads,
            [
                (String::new(), vec![4], None),
                ("a".into(), vec![2], Some(1000)),
                ("b".into(), vec![1, 3], None),
            ]
        );
        table.check_group(&model, "b", true);
        assert_eq!(table.selected, BTreeSet::from([1, 3]));
        table.adjust(&model, Msg::Collapse("b".into()));
        let page = table.rows(&model);
        assert_eq!(page.items.len(), 5);
        assert_eq!(page.jobs.iter().map(|j| j.id).collect::<Vec<_>>(), [4, 2]);
        assert_eq!(page.total, 4);
        table.regroup(Group::Kind);
        assert!(table.collapsed.is_empty());
        let keys: Vec<_> = table
            .rows(&model)
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Head(head) => Some(head.key.clone()),
                Item::Job(_) => None,
            })
            .collect();
        assert_eq!(keys, ["", "txt", "zip"]);
    }

    #[test]
    fn click_modifiers_and_keys_drive_range_selection_and_focus() {
        let model = queue(&["1 Queued a", "2 Queued b", "3 Paused c", "4 Queued d"]);
        let mut table = Table::default();
        table.click(&model, 2);
        assert!(table.selected.is_empty());
        table.modifiers = Modifiers::SHIFT;
        table.click(&model, 4);
        assert_eq!(table.selected, BTreeSet::from([2, 3, 4]));
        table.modifiers = Modifiers::CTRL;
        table.click(&model, 3);
        assert_eq!(table.selected, BTreeSet::from([2, 4]));
        table.modifiers = Modifiers::empty();
        table.escape();
        assert!(table.selected.is_empty());
        table.focus = Some(1);
        table.anchor = Some(1);
        table.step(&model, 1, true);
        table.step(&model, 1, true);
        assert_eq!(table.focus, Some(3));
        assert_eq!(table.selected, BTreeSet::from([1, 2, 3]));
        table.step(&model, isize::MAX, false);
        assert_eq!(table.focus, Some(4));
        table.step(&model, isize::MIN, false);
        assert_eq!(table.focus, Some(1));
        assert_eq!(table.targets(&model, Action::Resume), [3]);
        assert_eq!(table.targets(&model, Action::Pause), [1, 2]);
        table.selected.clear();
        table.focus = Some(2);
        assert_eq!(table.targets(&model, Action::Resume), Vec::<u64>::new());
        assert_eq!(table.targets(&model, Action::Cancel), [2]);
        table.invert(&model);
        assert_eq!(table.selected.len(), 4);
        table.invert(&model);
        table.check_all(&model);
        assert_eq!(table.selected.len(), 4);
        assert_eq!(table.targets(&model, Action::Pause), [1, 2, 4]);
    }

    #[test]
    fn keyboard_map_ignores_plain_typing_conflicts_and_columns_toggle() {
        use iced::keyboard::{Key as K, key::Named};
        let none = Modifiers::empty();
        assert_eq!(
            keys::map(&K::Named(Named::ArrowDown), none),
            Some(Nav::Move(1))
        );
        assert_eq!(keys::map(&K::Character("a".into()), none), None);
        assert_eq!(
            keys::map(&K::Character("a".into()), Modifiers::CTRL),
            Some(Nav::All)
        );
        assert_eq!(keys::map(&K::Character("p".into()), Modifiers::CTRL), None);
        assert_eq!(
            keys::map(&K::Named(Named::Delete), none),
            Some(Nav::Act(Action::Cancel))
        );
        let model = Model::default();
        let mut table = Table::default();
        table.adjust(&model, Msg::Column(Column::State, false));
        assert!(!table.shows(Column::State));
        table.adjust(&model, Msg::Column(Column::State, true));
        assert!(table.shows(Column::State));
        assert_eq!(table.step(&model, 1, false), None);
    }

    #[test]
    fn large_grouped_list_pages_and_navigates_quickly() {
        let mut model = Model::default();
        for id in 1..=20_000u64 {
            let job =
                Job::parse(&format!("{id} Queued pkg{}/file{id}.bin", id % 50), false).unwrap();
            model.data.jobs.insert(job.id, job);
        }
        let mut table = Table::default();
        table.regroup(Group::Folder);
        table.sort(Key::File);
        assert_eq!(table.step(&model, 1, false), Some(1.0 / 24.0));
        assert_eq!(table.focus, Some(100));
        table.focus = None;
        let started = std::time::Instant::now();
        let page = table.rows(&model);
        assert_eq!(page.items.len(), PAGE);
        assert_eq!(page.total, 20_000);
        assert_eq!(page.count, 20_050usize.div_ceil(PAGE));
        table.step(&model, isize::MAX, false);
        assert_eq!(table.page, page.count - 1);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn package_grouping_persists_collapse_computes_metrics_and_scales_to_10k() {
        let dir = tempfile::tempdir().unwrap();
        let mut model = Model::default();
        let mut tree = Vec::with_capacity(100);
        for p in 0..100u64 {
            let mut members = Vec::with_capacity(100);
            for j in 0..100u64 {
                let id = p * 100 + j + 1;
                members.push(id);
                let running = p == 0 && j < 2;
                model.data.jobs.insert(
                    id,
                    Job {
                        id,
                        name: format!("/tmp/pkg-{p:03}/file-{j:03}.bin"),
                        state: if running { "Running" } else { "Queued" }.into(),
                        detail: String::new(),
                        progress: running.then_some(500),
                        done_bytes: if running { 500 } else { 0 },
                        total_bytes: Some(1_000),
                        speed_bps: if running { 100 } else { 0 },
                    },
                );
            }
            tree.push(crate::pkg_ui::PackageNodeDto {
                name: format!("Pkg-{p:03}"),
                folder: std::path::PathBuf::from(format!("/tmp/pkg-{p:03}")),
                priority: if p == 0 { 2 } else { 0 },
                position: usize::try_from(p).unwrap(),
                jobs: members,
            });
        }
        model.data.package_tree = tree;

        let mut table = Table::default();
        table.regroup(Group::Package);
        let page = table.rows(&model);
        assert_eq!(page.total, 10_000);
        assert!(page.items.len() <= PAGE);
        match &page.items[0] {
            Item::Head(head) => {
                assert_eq!(head.key, "Pkg-000");
                assert_eq!(head.priority, Some(2));
                assert_eq!(head.metrics.active_jobs, 2);
                assert_eq!(head.metrics.speed_bps, 200);
                assert_eq!(head.metrics.eta_secs, Some(495));
            }
            Item::Job(_) => panic!("expected package head first"),
        }

        table.adjust(&model, Msg::Collapse("Pkg-000".into()));
        packages::save_downloads_collapsed(dir.path(), &table.collapsed);

        let mut reloaded = Table::default();
        reloaded.load_collapsed(dir.path());
        reloaded.regroup(Group::Package);
        assert!(reloaded.collapsed.contains("Pkg-000"));
        let page2 = reloaded.rows(&model);
        assert!(matches!(&page2.items[0], Item::Head(h) if h.key == "Pkg-000" && h.collapsed));
        assert!(matches!(&page2.items[1], Item::Head(h) if h.key == "Pkg-001"));

        reloaded.check_group(&model, "Pkg-001", true);
        assert_eq!(reloaded.selected.len(), 100);
        assert!(reloaded.pkg.selected_packages.contains("Pkg-001"));
    }
}
