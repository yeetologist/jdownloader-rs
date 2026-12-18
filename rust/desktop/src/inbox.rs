pub(crate) mod advanced;
mod check;
pub(crate) mod clipboard;
pub(crate) mod filtered;
mod naming;
pub(crate) mod packages;
mod rows;
pub(crate) mod rules;
pub(crate) mod sift;

use crate::{
    App, Message,
    cli::Error,
    model::{Command, Link, Model, Work},
};
use advanced::{AdvancedMsg, AdvancedState};
use check::{Checks, Status};
use clipboard::{ClipboardMsg, ClipboardState};
use filtered::{FilteredMsg, FilteredState};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{
        Button, button, checkbox, column, container, pick_list, row, scrollable, text, text_editor,
        text_input,
    },
};
use rules::{RulesMsg, RulesState};
use sift::{ALL_HOSTS, Availability, Kind};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SubView {
    #[default]
    Links,
    Filtered,
    Rules,
    Advanced,
    Clipboard,
}

#[derive(Default)]
pub(crate) struct State {
    view: SubView,
    catalog: std::cell::OnceCell<sift::Catalog>,
    heights: std::cell::RefCell<rows::Heights>,
    grouped: bool,
    collapsed: BTreeSet<String>,
    pub(crate) pkg: packages::LinkPkgState,
    pub(crate) clipboard: ClipboardState,
    filtered: FilteredState,
    rules: RulesState,
    advanced: AdvancedState,
    search: String,
    host: Option<String>,
    kind: Kind,
    availability: Availability,
    duplicates: bool,
    selected: BTreeSet<u64>,
    output: String,
    package: String,
    pattern: String,
    plan: Option<String>,
    removing: bool,
    preview: Option<String>,
    checks: Checks,
}

#[derive(Clone)]
pub(crate) enum Msg {
    SubView(SubView),
    ToggleGrouped(bool),
    TogglePackageCollapse(String),
    LinkPkg(packages::LinkPkgMsg),
    Clipboard(ClipboardMsg),
    Filtered(FilteredMsg),
    Rules(RulesMsg),
    Advanced(AdvancedMsg),
    Preview,
    Search(String),
    Host(String),
    Kind(Kind),
    Availability(Availability),
    Duplicates(bool),
    SelectDuplicates,
    Toggle(u64, bool),
    SelectShown,
    Deselect,
    Output(String),
    Package(String),
    Pattern(String),
    Plan,
    Request(Operation),
    Done(Operation, Result<String, Error>),
    Checked(u64, String, Result<String, Error>),
    Finished(u64),
    Cancel,
    ClipboardTick,
    ClipboardText(Option<String>),
    ClipboardCollected(Result<crate::model::Data, Error>, Vec<u64>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operation {
    Queue,
    Remove,
    Check,
}

impl State {
    fn catalog(&self, links: &[Link]) -> &sift::Catalog {
        self.catalog.get_or_init(|| sift::Catalog::new(links))
    }

    pub fn sync_links(&mut self, items: &[(crate::model::Link, String)]) {
        self.catalog.take();
        self.heights.take();
        self.filtered.sync(items);
    }

    pub(crate) fn load(state: &std::path::Path) -> Self {
        let (collapsed, pkg) = packages::LinkPkgState::load(state);
        Self {
            collapsed,
            pkg,
            clipboard: ClipboardState {
                prefs: clipboard::Prefs::load(state),
                ..ClipboardState::default()
            },
            rules: RulesState::load(state),
            ..Self::default()
        }
    }

    pub(crate) fn reset(&mut self) {
        let checks = std::mem::take(&mut self.checks);
        let clipboard = std::mem::take(&mut self.clipboard);
        let filtered = std::mem::take(&mut self.filtered);
        let rules = std::mem::take(&mut self.rules);
        let advanced = std::mem::take(&mut self.advanced);
        let collapsed = std::mem::take(&mut self.collapsed);
        let pkg = std::mem::take(&mut self.pkg);
        *self = Self {
            view: self.view,
            grouped: self.grouped,
            collapsed,
            pkg,
            clipboard,
            filtered,
            rules,
            advanced,
            search: std::mem::take(&mut self.search),
            host: self.host.take(),
            kind: self.kind,
            availability: self.availability,
            duplicates: self.duplicates,
            pattern: std::mem::take(&mut self.pattern),
            checks,
            ..Self::default()
        };
    }

    pub(crate) fn clipboard_status_label(&self) -> &'static str {
        self.clipboard.status_label(clipboard::now_epoch_ms())
    }

    pub(crate) fn notify_collected(&self, count: usize) -> bool {
        self.clipboard.notify_collected(count)
    }

    pub(crate) fn subscription(&self) -> iced::Subscription<Message> {
        if self.clipboard.listening(clipboard::now_epoch_ms()) || self.clipboard.counting() {
            iced::time::every(std::time::Duration::from_secs(1))
                .map(|_| Message::Inbox(Msg::ClipboardTick))
        } else {
            iced::Subscription::none()
        }
    }

    pub(crate) fn dismiss(&mut self) {
        self.removing = false;
        self.preview = None;
    }

    fn handle(&mut self, m: &mut Model, msg: Msg) -> Option<Operation> {
        if !m.idle() {
            return None;
        }
        m.confirm_clear = false;
        if !matches!(msg, Msg::Request(Operation::Remove)) {
            self.removing = false;
        }
        match msg {
            Msg::Preview => self.preview = self.preview.is_none().then(|| preview(&m.input)),
            Msg::Search(query) => {
                self.search = query;
                self.select(BTreeSet::new());
            }
            Msg::Host(host) => {
                self.host = (host != ALL_HOSTS).then_some(host);
                self.select(BTreeSet::new());
            }
            Msg::Kind(kind) => {
                self.kind = kind;
                self.select(BTreeSet::new());
            }
            Msg::Availability(value) => {
                self.availability = value;
                self.select(BTreeSet::new());
            }
            Msg::Duplicates(only) => {
                self.duplicates = only;
                self.select(BTreeSet::new());
            }
            Msg::SelectDuplicates => {
                let dups = &self.catalog(&m.data.links).duplicates;
                self.select(
                    self.shown(&m.data.links, dups)
                        .filter(|id| dups.contains_key(id))
                        .collect(),
                );
            }
            Msg::Toggle(id, checked) if m.enabled(Command::Promote(id)) => {
                let mut ids = std::mem::take(&mut self.selected);
                if checked {
                    ids.insert(id);
                } else {
                    ids.remove(&id);
                }
                self.select(ids);
            }
            Msg::SelectShown => {
                let dups = &self.catalog(&m.data.links).duplicates;
                self.select(self.shown(&m.data.links, dups).collect());
            }
            Msg::Deselect => self.select(BTreeSet::new()),
            Msg::Output(value) if self.single().is_some() => self.output = value,
            Msg::Package(value) if !self.selected.is_empty() => {
                self.package = value;
                self.plan = None;
            }
            Msg::Pattern(value) => {
                self.pattern = value;
                self.plan = None;
            }
            Msg::Plan => {
                self.plan = self.plan.is_none().then(|| self.describe(&m.data.links));
            }
            Msg::Request(Operation::Remove) if !self.removing => {
                self.removing = !self.selected.is_empty();
            }
            Msg::Request(op) => return Some(op),
            _ => (),
        }
        None
    }

    fn describe(&self, links: &[Link]) -> String {
        if self.pattern.trim().is_empty() {
            return format!(
                "{} files keep their derived names → {}",
                self.selected.len(),
                if self.package.trim().is_empty() {
                    "default folder".to_owned()
                } else {
                    format!("package {}", self.package.trim())
                }
            );
        }
        naming::plan(links, &self.selected, &self.pattern)
            .map_or_else(|e| e, |plan| naming::describe(&plan, &self.package))
    }

    fn shown<'a>(
        &'a self,
        links: &'a [Link],
        dups: &'a BTreeMap<u64, sift::Duplicate>,
    ) -> impl Iterator<Item = u64> + 'a {
        let query = self.search.trim().to_ascii_lowercase();
        links
            .iter()
            .filter(move |l| self.matches(l, dups, &query))
            .map(|l| l.id)
    }

    fn matches(&self, link: &Link, dups: &BTreeMap<u64, sift::Duplicate>, query: &str) -> bool {
        let status = self.checks.results.get(&link.name);
        (query.is_empty() || link.name.to_ascii_lowercase().contains(query))
            && self
                .host
                .as_deref()
                .is_none_or(|h| sift::host(&link.name) == h)
            && (self.kind == Kind::All || Kind::of(&link.name) == self.kind)
            && (!self.duplicates || dups.contains_key(&link.id))
            && match self.availability {
                Availability::All => true,
                Availability::Available => matches!(status, Some(Status::Available(_))),
                Availability::Unavailable => matches!(status, Some(Status::Unavailable(_))),
                Availability::Unchecked => matches!(status, None | Some(Status::Pending)),
            }
    }

    fn select(&mut self, ids: BTreeSet<u64>) {
        self.selected = ids;
        self.output.clear();
        self.package.clear();
        self.plan = None;
        self.removing = false;
    }

    fn single(&self) -> Option<u64> {
        self.selected
            .first()
            .copied()
            .filter(|_| self.selected.len() == 1)
    }

    fn queue_batches(&self, links: &[Link]) -> Result<Vec<Vec<String>>, String> {
        if self.pattern.trim().is_empty() || self.selected.is_empty() {
            return Ok(self.arguments(Operation::Queue).into_iter().collect());
        }
        let plan = naming::plan(links, &self.selected, &self.pattern)?;
        Ok(plan
            .into_iter()
            .map(|(id, name)| {
                let mut args = vec!["add-link".into(), id.to_string(), "--output".into(), name];
                if !self.package.trim().is_empty() {
                    args.extend(["--package".into(), self.package.clone()]);
                }
                args
            })
            .collect())
    }

    fn arguments(&self, operation: Operation) -> Option<Vec<String>> {
        if self.selected.is_empty() || operation == Operation::Check {
            return None;
        }
        if operation == Operation::Queue
            && let Some(id) = self.single()
        {
            let mut args = vec!["add-link".into(), id.to_string()];
            for (flag, value) in [("--output", &self.output), ("--package", &self.package)] {
                if !value.trim().is_empty() {
                    args.extend([flag.into(), value.clone()]);
                }
            }
            return Some(args);
        }
        if operation == Operation::Queue {
            let mut args = vec!["add-links".into(), positions(&self.selected)];
            if !self.package.trim().is_empty() {
                args.extend(["--package".into(), self.package.clone()]);
            }
            return Some(args);
        }
        Some(vec!["remove-links".into(), positions(&self.selected)])
    }
}

fn positions(ids: &BTreeSet<u64>) -> String {
    let mut iter = ids.iter().copied().peekable();
    let mut ranges = Vec::new();
    while let Some(start) = iter.next() {
        let mut end = start;
        while let Some(next) = iter.next_if(|n| end.checked_add(1) == Some(*n)) {
            end = next;
        }
        ranges.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
    }
    ranges.join(",")
}

fn preview(input: &str) -> String {
    let mut hosts = BTreeSet::new();
    let mut count = 0;
    for token in input.split(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '<' | '>')) {
        if token.len() <= 8192
            && !token.contains(['&', '\\'])
            && token.contains("://")
            && let Ok(url) = reqwest::Url::parse(token)
            && matches!(url.scheme(), "https" | "http")
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && let Some(host) = url.host_str()
        {
            count += 1;
            hosts.insert(host.to_owned());
        }
    }
    if hosts.is_empty() {
        return "No plain HTTP(S) links detected. Collect can also scan HTML.".into();
    }
    let domains = hosts.len();
    let names = hosts.into_iter().take(3).collect::<Vec<_>>().join(", ");
    format!(
        "Preview   /   Links: {count}   /   Hosts: {domains}   •   {}",
        shortened(&names, 56)
    )
}

fn shortened(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let start: String = value.chars().take(limit / 2).collect();
    let end: String = value.chars().rev().take(limit / 2).collect();
    format!("{start}…{}", end.chars().rev().collect::<String>())
}

impl App {
    pub(crate) fn update_inbox(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::SubView(view) => self.open_view(view),
            Msg::ToggleGrouped(on) => {
                self.inbox.grouped = on;
                Task::none()
            }
            Msg::TogglePackageCollapse(pkg) => {
                if !self.inbox.collapsed.remove(&pkg) {
                    self.inbox.collapsed.insert(pkg);
                }
                self.inbox.pkg.save(&self.cli.state, &self.inbox.collapsed);
                Task::none()
            }
            Msg::LinkPkg(pmsg) => {
                self.update_inbox_pkg(pmsg);
                Task::none()
            }
            other => self.update_inbox_rest(other),
        }
    }

    fn update_inbox_rest(&mut self, msg: Msg) -> Task<Message> {
        let m = &mut self.model;
        let state = &mut self.inbox;
        match msg {
            Msg::Clipboard(cmsg) => {
                if let Some(ids) =
                    state
                        .clipboard
                        .handle(cmsg, Some(&self.cli.state), clipboard::now_epoch_ms())
                {
                    state.select(ids.into_iter().collect());
                    return self.send_inbox(Operation::Queue);
                }
                return Task::none();
            }
            msg @ (Msg::ClipboardTick | Msg::ClipboardText(_) | Msg::ClipboardCollected(..)) => {
                return self.update_clipboard(msg);
            }
            Msg::Filtered(fmsg) => {
                let restored = state.filtered.handle(fmsg);
                let args = if matches!(fmsg, FilteredMsg::Clear) {
                    vec!["clear-filtered".to_owned()]
                } else if restored.is_empty() {
                    return Task::none();
                } else {
                    m.notice = "Restored filtered link(s) bypassing only their ordinary filter.";
                    let ids: Vec<String> = restored.iter().map(|l| l.id.to_string()).collect();
                    vec!["restore-filtered".to_owned(), ids.join(",")]
                };
                let cli = self.cli.clone();
                return Task::perform(async move { cli.filtered(&args).await }, |_| {
                    Message::Refresh
                });
            }
            Msg::Advanced(amsg) => return self.advanced(amsg),
            Msg::Rules(rmsg) => {
                state
                    .rules
                    .handle(rmsg, &m.data.links, Some(&self.cli.state));
                return Task::none();
            }
            Msg::Checked(generation, name, result) => {
                state.checks.record(generation, name, result);
                return Task::none();
            }
            Msg::Finished(generation) => {
                if state.checks.finish(generation) {
                    m.notice = "Availability checks finished.";
                }
                return Task::none();
            }
            Msg::Cancel => {
                if state.checks.cancel() {
                    m.notice = "Availability checks cancelled.";
                }
                return Task::none();
            }
            Msg::Request(Operation::Check) if m.idle() => return self.check_selected(),
            Msg::Request(Operation::Queue | Operation::Remove) if state.checks.running() => {
                m.notice = "Wait for availability checks or cancel them first.";
                return Task::none();
            }
            Msg::Done(operation, result) => {
                m.work = Work::Idle;
                match result {
                    Ok(_) if operation == Operation::Queue && m.running => {
                        m.notice =
                            "Added to Downloads. The active run starts it when a slot opens.";
                    }
                    Ok(_) if operation == Operation::Queue => {
                        m.notice = "Added to Downloads. Choose Start to transfer.";
                    }
                    Ok(_) => m.notice = "Selection removed from the inbox.",
                    Err(Error::Clear) => {
                        m.notice = "Removal failed. Check the CLI version and queue lock.";
                    }
                    Err(error) => m.error = Some(error),
                }
                return self.refresh();
            }
            msg => {
                if let Some(op) = state.handle(m, msg) {
                    return self.send_inbox(op);
                }
            }
        }
        Task::none()
    }

    fn check_selected(&mut self) -> Task<Message> {
        let state = &mut self.inbox;
        let jobs: Vec<(u64, String)> = self
            .model
            .data
            .links
            .iter()
            .filter(|l| state.selected.contains(&l.id))
            .map(|l| (l.id, l.name.clone()))
            .collect();
        if jobs.is_empty() {
            return Task::none();
        }
        let generation = state
            .checks
            .begin(jobs.iter().map(|(_, name)| name.clone()));
        self.model.notice = "";
        let stream = check::run(self.cli.clone(), jobs);
        let (task, handle) = Task::stream(stream)
            .map(move |(name, result)| Message::Inbox(Msg::Checked(generation, name, result)))
            .chain(Task::done(Message::Inbox(Msg::Finished(generation))))
            .abortable();
        state.checks.attach(handle);
        task
    }

    fn update_clipboard(&mut self, msg: Msg) -> Task<Message> {
        let m = &mut self.model;
        let state = &mut self.inbox;
        match msg {
            Msg::ClipboardTick => {
                if let Some(ids) = state.clipboard.tick() {
                    state.select(ids.into_iter().collect());
                    return self.send_inbox(Operation::Queue);
                }
                if !state.clipboard.listening(clipboard::now_epoch_ms()) {
                    return Task::none();
                }
                return iced::clipboard::read().map(|v| Message::Inbox(Msg::ClipboardText(v)));
            }
            Msg::ClipboardText(Some(text)) => {
                if !m.idle() || !state.clipboard.accept(&text, clipboard::now_epoch_ms()) {
                    return Task::none();
                }
                let known: Vec<u64> = m.data.links.iter().map(|l| l.id).collect();
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        cli.run(crate::model::Command::Grab, text).await?;
                        cli.refresh().await
                    },
                    move |data| Message::Inbox(Msg::ClipboardCollected(data, known)),
                );
            }
            Msg::ClipboardText(None) => return Task::none(),
            Msg::ClipboardCollected(result, known) => {
                match result {
                    Ok(data) => {
                        let fresh: Vec<u64> = data
                            .links
                            .iter()
                            .map(|l| l.id)
                            .filter(|id| !known.contains(id))
                            .collect();
                        m.data = data;
                        state.sync_links(&m.data.filtered);
                        if !fresh.is_empty() {
                            state.notify_collected(fresh.len());
                            state.clipboard.arm_countdown(fresh);
                        }
                    }
                    Err(error) => m.error = Some(error),
                }
                return Task::none();
            }
            _ => (),
        }
        Task::none()
    }

    fn send_inbox(&mut self, op: Operation) -> Task<Message> {
        let state = &mut self.inbox;
        let batches = if op == Operation::Queue {
            match state.queue_batches(&self.model.data.links) {
                Ok(batches) => batches,
                Err(reason) => {
                    state.plan = Some(reason);
                    return Task::none();
                }
            }
        } else {
            state.arguments(op).into_iter().collect()
        };
        if batches.is_empty() {
            return Task::none();
        }
        if state.selected.len() > 65_536
            || batches
                .iter()
                .any(|args| args.get(1).is_some_and(|ids| ids.len() > 8192))
        {
            self.model.notice = "Selection too large. Try fewer links.";
            return Task::none();
        }
        state.removing = false;
        state.plan = None;
        self.model.error = None;
        self.model.notice = "";
        self.model.work = Work::Sending;
        let named = !state.pattern.trim().is_empty();
        let cli = self.cli.clone();
        Task::perform(
            async move {
                for args in batches {
                    let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
                    if op == Operation::Remove {
                        cli.call(&refs, None, Error::Clear).await?;
                    } else if refs.contains(&"--package") || (!named && refs.contains(&"--output"))
                    {
                        cli.call(&refs, None, Error::Promote).await?;
                    } else {
                        cli.promote(&refs).await?;
                    }
                }
                Ok(String::new())
            },
            move |result| Message::Inbox(Msg::Done(op, result)),
        )
    }
}

fn sub_tab(label: impl Into<String>, active: bool, view: SubView) -> Button<'static, Message> {
    button(text(label.into()).size(14))
        .style(if active {
            button::primary
        } else {
            button::secondary
        })
        .on_press(Message::Inbox(Msg::SubView(view)))
}

fn action(label: &'static str, enabled: bool, msg: Msg) -> Button<'static, Message> {
    button(label)
        .style(button::secondary)
        .on_press_maybe(enabled.then_some(Message::Inbox(msg)))
}

fn run(m: &Model, label: &'static str, command: Command) -> Button<'static, Message> {
    button(label).on_press_maybe(m.enabled(command).then_some(Message::Run(command)))
}

fn entry(m: &Model, previewing: bool) -> Element<'_, Message> {
    let collect = m.enabled(Command::Grab);
    let input = text_editor(&m.editor)
        .placeholder("Type or paste URLs, text or HTML. Ctrl+Enter collects.")
        .on_action(Message::Edit)
        .key_binding(move |press| {
            let enter = matches!(
                press.key.as_ref(),
                iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter)
            );
            if enter && press.modifiers.command() {
                return collect
                    .then_some(text_editor::Binding::Custom(Message::Run(Command::Grab)));
            }
            text_editor::Binding::from_key_press(press)
        })
        .height(96)
        .padding(8);
    let size = if m.input.is_empty() {
        String::new()
    } else {
        format!(
            "{} lines · {} of {} KiB",
            m.editor.line_count(),
            m.input.len().div_ceil(1024),
            crate::model::INPUT_LIMIT / 1024
        )
    };
    let pending = match m.collecting.len() {
        0 => String::new(),
        1 => "1 batch collecting".into(),
        n => format!("{n} batches collecting"),
    };
    let status = row![text(size).size(12), text(pending).size(12)].spacing(16);
    let buttons = row![
        button("Paste")
            .style(button::secondary)
            .on_press(Message::Paste),
        button("Clear")
            .style(button::secondary)
            .on_press_maybe((!m.input.is_empty()).then(|| Message::Input(String::new()))),
        action(
            if previewing {
                "Hide preview"
            } else {
                "Preview"
            },
            collect,
            Msg::Preview
        ),
        run(m, "Collect", Command::Grab),
        run(m, "Grab selected", Command::FetchSelected).style(button::secondary),
        run(m, "Grab all", Command::Fetch).style(button::secondary)
    ]
    .spacing(8)
    .align_y(Center);
    column![row![status.width(Fill), buttons].align_y(Center), input]
        .spacing(6)
        .into()
}

impl App {
    fn inbox_sub_tabs(&self) -> Element<'_, Message> {
        let state = &self.inbox;
        row![
            sub_tab("Links", state.view == SubView::Links, SubView::Links),
            sub_tab(
                format!("Filtered ({})", state.filtered.entries.len()),
                state.view == SubView::Filtered,
                SubView::Filtered
            ),
            sub_tab(
                format!("Rules ({})", state.rules.rules.len()),
                state.view == SubView::Rules,
                SubView::Rules
            ),
            sub_tab(
                "Ordered rules",
                state.view == SubView::Advanced,
                SubView::Advanced
            ),
            sub_tab(
                state.clipboard.status_label(clipboard::now_epoch_ms()),
                state.view == SubView::Clipboard,
                SubView::Clipboard
            ),
            checkbox(state.grouped)
                .label("Group by package")
                .on_toggle(|v| Message::Inbox(Msg::ToggleGrouped(v)))
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    }

    fn open_view(&mut self, view: SubView) -> Task<Message> {
        self.inbox.view = view;
        if view == SubView::Advanced {
            return self.advanced(AdvancedMsg::Load);
        }
        Task::none()
    }

    fn advanced(&mut self, msg: AdvancedMsg) -> Task<Message> {
        self.inbox
            .advanced
            .update(msg, &self.cli, |a| Message::Inbox(Msg::Advanced(a)))
    }

    fn inbox_panel(&self) -> Option<Element<'_, Message>> {
        let state = &self.inbox;
        Some(match state.view {
            SubView::Filtered => state
                .filtered
                .view(|fmsg| Message::Inbox(Msg::Filtered(fmsg))),
            SubView::Rules => state.rules.view(|rmsg| Message::Inbox(Msg::Rules(rmsg))),
            SubView::Advanced => state
                .advanced
                .view(|amsg| Message::Inbox(Msg::Advanced(amsg))),
            SubView::Clipboard => state
                .clipboard
                .view(|cmsg| Message::Inbox(Msg::Clipboard(cmsg))),
            SubView::Links => return None,
        })
    }

    pub(crate) fn inbox(&self) -> Element<'_, Message> {
        let m = &self.model;
        let state = &self.inbox;
        let sub_tabs = self.inbox_sub_tabs();
        if let Some(panel) = self.inbox_panel() {
            return column![sub_tabs, panel].spacing(8).into();
        }
        let mut body = column![
            sub_tabs,
            entry(m, state.preview.is_some()),
            text("Preview, filters and naming are local. Collect stays local. Grab all detects direct, Bunkr, GoFile, Pixeldrain, Filester and CyberFile links, deduplicates them and expands albums, lists and folders online; Grab selected resolves a specific #item album entry. Check and queueing file pages can contact sites.").size(14)
        ].spacing(8);
        if let Some(info) = &state.preview {
            body = body.push(text(info).size(14));
        }
        let catalog = state.catalog(&m.data.links);
        let query = state.search.trim().to_ascii_lowercase();
        let matching_links: Vec<_> = m
            .data
            .links
            .iter()
            .filter(|link| state.matches(link, &catalog.duplicates, &query))
            .collect();
        let shown = matching_links.len();
        body = body
            .push(self.inbox_toolbar(shown))
            .push(self.inbox_filters(catalog));
        if let Some(pkg_bar) = packages::banner(&state.pkg) {
            body = body.push(pkg_bar);
        }
        if let Some(summary) = state.checks.summary() {
            let mut line = row![text(summary).size(14).width(Fill)].align_y(Center);
            if state.checks.running() {
                line = line.push(
                    button("Cancel checks")
                        .style(button::danger)
                        .on_press(Message::Inbox(Msg::Cancel)),
                );
            }
            body = body.push(line);
        }
        if shown == 0 {
            let hint = if m.data.links.is_empty() {
                "Collect links to review them here."
            } else {
                "No matches. Try another host, type or filter."
            };
            return body.push(container(text(hint)).center(Fill)).into();
        }
        let links = rows::list(m, state, catalog, matching_links);
        body = body.push(scrollable(links).height(Fill));
        if !state.selected.is_empty() {
            body = body.push(self.selection_actions());
        }
        body.into()
    }

    fn inbox_filters<'a>(&'a self, catalog: &'a sift::Catalog) -> Element<'a, Message> {
        let dups = &catalog.duplicates;
        let m = &self.model;
        let state = &self.inbox;
        let idle = m.idle();
        let host = state.host.clone().unwrap_or_else(|| ALL_HOSTS.to_owned());
        row![
            pick_list(catalog.hosts.as_slice(), Some(host), |h| Message::Inbox(
                Msg::Host(h)
            ))
            .padding(6),
            pick_list(Kind::ALL, Some(state.kind), |k| Message::Inbox(Msg::Kind(
                k
            )))
            .padding(6),
            pick_list(Availability::ALL, Some(state.availability), |a| {
                Message::Inbox(Msg::Availability(a))
            })
            .padding(6),
            checkbox(state.duplicates)
                .label(format!("Duplicates only ({})", dups.len()))
                .on_toggle_maybe(idle.then_some(|v| Message::Inbox(Msg::Duplicates(v)))),
            action(
                "Select duplicates",
                idle && !dups.is_empty(),
                Msg::SelectDuplicates
            )
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    }

    fn inbox_toolbar(&self, shown: usize) -> Element<'_, Message> {
        let m = &self.model;
        let state = &self.inbox;
        let mut bar = row![
            text(format!("Inbox   {shown} / {}", m.data.links.len())).size(18),
            text_input("Search host or path", &state.search)
                .on_input_maybe(m.idle().then_some(|s| Message::Inbox(Msg::Search(s))))
                .padding(7),
            action(
                "Select shown",
                m.idle() && shown > state.selected.len(),
                Msg::SelectShown
            )
        ]
        .spacing(8)
        .align_y(Center);
        if !state.search.is_empty() {
            bar = bar.push(action("Reset search", m.idle(), Msg::Search(String::new())));
        } else if state.selected.is_empty() {
            bar = bar.push(run(m, "Queue all", Command::PromoteAll)).push(
                run(
                    m,
                    if m.confirm_clear {
                        "Confirm clear"
                    } else {
                        "Clear inbox"
                    },
                    Command::Clear,
                )
                .style(button::danger),
            );
        }
        bar.into()
    }

    fn selection_actions(&self) -> Element<'_, Message> {
        let idle = self.model.idle();
        let state = &self.inbox;
        let summary = state.single().map_or_else(
            || format!("{} selected", state.selected.len()),
            |id| format!("Selected   #{id}"),
        );
        let checking = state.checks.running();
        let mut bar = row![
            text(summary).width(Fill),
            action("Deselect", idle, Msg::Deselect),
            action(
                "Move links",
                idle && self.inbox.grouped,
                Msg::LinkPkg(packages::LinkPkgMsg::StartDrag(
                    crate::pkg_ui::DragItem::Links(self.inbox.selected.iter().copied().collect()),
                )),
            ),
            action(
                "Check availability",
                idle && !checking,
                Msg::Request(Operation::Check)
            )
        ]
        .spacing(8)
        .align_y(Center);
        let mut fields = row![].spacing(8);
        if state.single().is_some() {
            fields = fields.push(
                text_input("Output path (filename only with package)", &state.output)
                    .on_input_maybe(idle.then_some(|s| Message::Inbox(Msg::Output(s))))
                    .padding(7),
            );
        } else {
            fields = fields.push(
                text_input("Rename: {n} {name} {ext} {file} {host}", &state.pattern)
                    .on_input_maybe(idle.then_some(|s| Message::Inbox(Msg::Pattern(s))))
                    .padding(7),
            );
        }
        fields = fields
            .push(
                text_input("Existing package (optional)", &state.package)
                    .on_input_maybe(idle.then_some(|s| Message::Inbox(Msg::Package(s))))
                    .padding(7),
            )
            .push(action(
                if state.plan.is_some() {
                    "Hide plan"
                } else {
                    "Preview plan"
                },
                idle && state.single().is_none(),
                Msg::Plan,
            ));
        let mut panel = column![fields].spacing(6);
        if let Some(plan) = &state.plan {
            panel = panel.push(text(plan).size(14));
        }
        bar = bar
            .push(
                action(
                    "Queue selected",
                    idle && !checking,
                    Msg::Request(Operation::Queue),
                )
                .style(button::primary),
            )
            .push(
                action(
                    if state.removing {
                        "Confirm removal"
                    } else {
                        "Remove"
                    },
                    idle && !checking,
                    Msg::Request(Operation::Remove),
                )
                .style(button::danger),
            );
        panel.push(bar).into()
    }
}

fn card<'a>(
    m: &'a Model,
    state: &'a State,
    link: &'a Link,
    duplicate: Option<&sift::Duplicate>,
) -> Element<'a, Message> {
    let id = link.id;
    let selected = state.selected.contains(&id);
    let select = checkbox(selected)
        .label(format!("#{id}    {}", link.name))
        .width(Fill)
        .on_toggle_maybe(
            m.idle()
                .then_some(move |checked| Message::Inbox(Msg::Toggle(id, checked))),
        );
    let mut card = row![select].spacing(10).align_y(Center);
    if let Some(duplicate) = duplicate {
        card = card.push(text(duplicate.to_string()).size(13));
    }
    match state.checks.results.get(&link.name) {
        Some(Status::Pending) => card = card.push(text("Checking…").size(13)),
        Some(Status::Available(info) | Status::Unavailable(info)) => {
            card = card.push(text(info.as_str()).size(13));
        }
        None => (),
    }
    if state.selected.is_empty() {
        let queue: Element<'a, Message> = run(m, "Queue", Command::Promote(id))
            .style(button::secondary)
            .into();
        card = card.push(queue);
    } else {
        card = card.push(iced::widget::Space::new().height(31));
    }
    container(card)
        .width(Fill)
        .padding(10)
        .style(if selected {
            container::bordered_box
        } else {
            container::rounded_box
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Model {
        let mut m = Model::default();
        for line in [
            "1 https://one.test/file.bin",
            "2 https://two.test/a.zip",
            "3 https://one.test/b.bin",
            "4 https://one.test/c.bin",
        ] {
            m.data.links.push(Link::parse(line).unwrap());
        }
        m
    }

    #[test]
    fn preview_never_echoes_credentials_paths_or_queries() {
        let summary = preview(
            "https://user:secret@private.test/a https://bad.test/b?secret <a href=\"https://one.test/secret#secret\"> https://one.test/b",
        );
        assert!(summary.contains("Links: 2"));
        assert!(summary.contains("Hosts: 1"));
        assert!(summary.contains("one.test"));
        for hidden in ["secret", "private.test", "bad.test"] {
            assert!(!summary.contains(hidden));
        }
        assert!(!format!("{:?}", Message::Inbox(Msg::Output("secret".into()))).contains("secret"));
    }

    #[test]
    fn selection_uses_original_positions_and_requires_confirmation() {
        let mut m = catalog();
        let mut s = State::default();
        assert!(!m.begin(Command::Clear));
        s.handle(&mut m, Msg::Search("ONE.test".into()));
        assert!(!m.confirm_clear);
        s.handle(&mut m, Msg::SelectShown);
        assert_eq!(
            s.arguments(Operation::Queue).unwrap(),
            ["add-links", "1,3-4"]
        );
        assert_eq!(
            s.arguments(Operation::Remove).unwrap(),
            ["remove-links", "1,3-4"]
        );
        assert!(s.arguments(Operation::Check).is_none());
        s.handle(&mut m, Msg::Package("Docs".into()));
        assert_eq!(
            s.arguments(Operation::Queue).unwrap(),
            ["add-links", "1,3-4", "--package", "Docs"]
        );
        let remove = || Msg::Request(Operation::Remove);
        assert!(s.handle(&mut m, remove()).is_none());
        s.handle(&mut m, Msg::Toggle(1, false));
        assert!(s.handle(&mut m, remove()).is_none());
        assert!(s.handle(&mut m, remove()) == Some(Operation::Remove));
        s.handle(&mut m, Msg::Search("zip".into()));
        assert!(s.arguments(Operation::Remove).is_none());
        assert!(!s.removing);
    }

    #[test]
    fn edits_apply_to_one_selection_and_reset_on_reload() {
        let mut m = catalog();
        let mut s = State::default();
        s.handle(&mut m, Msg::Toggle(99, true));
        assert!(s.selected.is_empty());
        s.handle(&mut m, Msg::Toggle(2, true));
        s.handle(&mut m, Msg::Output("new file.zip".into()));
        s.handle(&mut m, Msg::Package("Local files".into()));
        assert_eq!(
            s.arguments(Operation::Queue).unwrap(),
            [
                "add-link",
                "2",
                "--output",
                "new file.zip",
                "--package",
                "Local files"
            ]
        );
        s.handle(&mut m, Msg::Toggle(1, true));
        s.handle(&mut m, Msg::Toggle(2, false));
        assert_eq!(s.arguments(Operation::Queue).unwrap(), ["add-link", "1"]);
        s.plan = Some("plan".into());
        s.reset();
        assert!(s.plan.is_none());
        assert!(s.arguments(Operation::Queue).is_none());
    }

    #[test]
    fn busy_inbox_ignores_changes_and_requests() {
        let mut m = catalog();
        let mut s = State::default();
        s.handle(&mut m, Msg::Toggle(1, true));
        m.running = true;
        for work in [Work::Sending, Work::Loading] {
            m.work = work;
            s.handle(&mut m, Msg::SelectShown);
            s.handle(&mut m, Msg::Output("ignored".into()));
            assert!(s.handle(&mut m, Msg::Request(Operation::Queue)).is_none());
            assert_eq!(s.arguments(Operation::Queue).unwrap(), ["add-link", "1"]);
        }
        m.work = Work::Idle;
        assert!(s.handle(&mut m, Msg::Request(Operation::Queue)).is_some());
    }

    #[test]
    fn filters_combine_host_type_duplicates_and_availability() {
        let mut m = catalog();
        m.data
            .links
            .push(Link::parse("5 https://www.one.test/file.bin").unwrap());
        m.data
            .links
            .push(Link::parse("6 https://mirror.test/x/a.zip").unwrap());
        let mut s = State::default();
        let ids = |s: &State, m: &Model| {
            let dups = sift::duplicates(&m.data.links);
            s.shown(&m.data.links, &dups).collect::<Vec<_>>()
        };
        s.handle(&mut m, Msg::Kind(Kind::Archive));
        assert_eq!(ids(&s, &m), [2, 6]);
        s.handle(&mut m, Msg::Kind(Kind::All));
        s.handle(&mut m, Msg::Host("one.test".into()));
        assert_eq!(ids(&s, &m), [1, 3, 4]);
        s.handle(&mut m, Msg::Host(ALL_HOSTS.into()));
        s.handle(&mut m, Msg::Duplicates(true));
        assert_eq!(ids(&s, &m), [5, 6]);
        s.handle(&mut m, Msg::Duplicates(false));
        s.handle(&mut m, Msg::SelectDuplicates);
        assert_eq!(
            s.arguments(Operation::Remove).unwrap(),
            ["remove-links", "5-6"]
        );
        let generation = s.checks.begin(["two.test/a.zip".to_owned()].into_iter());
        let (_, handle) = Task::<()>::none().abortable();
        s.checks.attach(handle);
        s.checks.record(
            generation,
            "two.test/a.zip".into(),
            Ok("status=200 available=true type=x length=3 filename=x".into()),
        );
        s.handle(&mut m, Msg::Availability(Availability::Available));
        assert_eq!(ids(&s, &m), [2]);
        s.handle(&mut m, Msg::Availability(Availability::Unchecked));
        assert_eq!(ids(&s, &m), [1, 3, 4, 5, 6]);
        s.reset();
        assert_eq!(ids(&s, &m), [1, 3, 4, 5, 6]);
    }

    #[test]
    fn bulk_naming_previews_and_builds_one_request_per_link() {
        let mut m = catalog();
        let mut s = State::default();
        s.handle(&mut m, Msg::Search("one.test".into()));
        s.handle(&mut m, Msg::SelectShown);
        s.handle(&mut m, Msg::Pattern("{n} {name}.{ext}".into()));
        s.handle(&mut m, Msg::Package("Set".into()));
        s.handle(&mut m, Msg::Plan);
        assert_eq!(
            s.plan.as_deref().unwrap(),
            "3 files → package Set\n#1  →  1 file.bin\n#3  →  2 b.bin\n#4  →  3 c.bin"
        );
        let batches = s.queue_batches(&m.data.links).unwrap();
        assert_eq!(batches.len(), 3);
        assert_eq!(
            batches[1],
            ["add-link", "3", "--output", "2 b.bin", "--package", "Set"]
        );
        s.handle(&mut m, Msg::Pattern("same".into()));
        assert!(
            s.queue_batches(&m.data.links)
                .unwrap_err()
                .contains("would share")
        );
        s.handle(&mut m, Msg::Pattern(String::new()));
        assert_eq!(
            s.queue_batches(&m.data.links).unwrap(),
            [["add-links", "1,3-4", "--package", "Set"]]
        );
    }
}
