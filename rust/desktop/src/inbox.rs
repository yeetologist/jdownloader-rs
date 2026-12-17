use crate::{
    App, Message,
    cli::Error,
    model::{Command, Link, Model, Work},
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{Button, button, checkbox, column, container, row, scrollable, text, text_input},
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct State {
    search: String,
    selected: BTreeSet<u64>,
    output: String,
    package: String,
    metadata: Option<String>,
    removing: bool,
    preview: Option<String>,
}

#[derive(Clone)]
pub(crate) enum Msg {
    Preview,
    Search(String),
    Toggle(u64, bool),
    SelectShown,
    Deselect,
    Output(String),
    Package(String),
    Request(Operation),
    Done(Operation, Result<String, Error>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operation {
    Queue,
    Remove,
    Check,
}

impl State {
    pub(crate) fn reset(&mut self) {
        *self = Self {
            search: std::mem::take(&mut self.search),
            ..Self::default()
        };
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
            Msg::Toggle(id, checked) if m.enabled(Command::Promote(id)) => {
                let mut ids = std::mem::take(&mut self.selected);
                if checked {
                    ids.insert(id);
                } else {
                    ids.remove(&id);
                }
                self.select(ids);
            }
            Msg::SelectShown => self.select(
                m.data
                    .links
                    .iter()
                    .filter(|l| self.matches(l))
                    .map(|l| l.id)
                    .collect(),
            ),
            Msg::Deselect => self.select(BTreeSet::new()),
            Msg::Output(value) if self.single().is_some() => self.output = value,
            Msg::Package(value) if self.single().is_some() => self.package = value,
            Msg::Request(Operation::Remove) if !self.removing => {
                self.removing = !self.selected.is_empty();
            }
            Msg::Request(op) => return Some(op),
            _ => (),
        }
        None
    }

    fn matches(&self, link: &Link) -> bool {
        let query = self.search.trim();
        query.is_empty()
            || link
                .name
                .to_ascii_lowercase()
                .contains(&query.to_ascii_lowercase())
    }

    fn select(&mut self, ids: BTreeSet<u64>) {
        self.selected = ids;
        self.output.clear();
        self.package.clear();
        self.metadata = None;
        self.removing = false;
    }

    fn single(&self) -> Option<u64> {
        self.selected
            .first()
            .copied()
            .filter(|_| self.selected.len() == 1)
    }

    fn arguments(&self, operation: Operation) -> Option<Vec<String>> {
        if self.selected.is_empty() {
            return None;
        }
        if operation == Operation::Check {
            return Some(vec!["check".into(), self.single()?.to_string()]);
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
        let verb = if operation == Operation::Queue {
            "add-links"
        } else {
            "remove-links"
        };
        Some(vec![verb.into(), positions(&self.selected)])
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

fn metadata(id: u64, report: &str) -> Result<String, Error> {
    let report = report
        .strip_prefix(&format!("{id} status="))
        .ok_or(Error::Format)?;
    let (status, rest) = report.split_once(" available=").ok_or(Error::Format)?;
    let status = status.parse::<u16>().map_err(|_| Error::Format)?;
    let (available, rest) = rest.split_once(" type=").ok_or(Error::Format)?;
    let state = match available {
        "true" => "Available",
        "false" => "Unavailable",
        _ => return Err(Error::Format),
    };
    let (_, rest) = rest.split_once(" length=").ok_or(Error::Format)?;
    let (length, _) = rest.split_once(" filename=").ok_or(Error::Format)?;
    let size = if length == "unknown" {
        "Size unknown".to_owned()
    } else {
        format!(
            "{} bytes",
            length.parse::<u64>().map_err(|_| Error::Format)?
        )
    };
    Ok(format!("{state}   /   HTTP {status}   /   {size}"))
}

impl App {
    pub(crate) fn update_inbox(&mut self, msg: Msg) -> Task<Message> {
        let m = &mut self.model;
        let state = &mut self.inbox;
        if let Msg::Done(operation, result) = msg {
            m.work = Work::Idle;
            if operation == Operation::Check {
                match result {
                    Ok(info) => state.metadata = Some(info),
                    Err(Error::Control) => {
                        state.metadata = Some("Check failed. Verify the link or try again.".into());
                    }
                    Err(error) => m.error = Some(error),
                }
                return Task::none();
            }
            match result {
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
        if let Some(op) = state.handle(m, msg) {
            return self.send_inbox(op);
        }
        Task::none()
    }

    fn send_inbox(&mut self, op: Operation) -> Task<Message> {
        let state = &mut self.inbox;
        let Some(args) = state.arguments(op) else {
            return Task::none();
        };
        if state.selected.len() > 65_536 || args.get(1).is_some_and(|ids| ids.len() > 8192) {
            self.model.notice = "Selection too large. Try fewer links.";
            return Task::none();
        }
        state.removing = false;
        state.metadata = None;
        self.model.error = None;
        self.model.notice = "";
        self.model.work = Work::Sending;
        let failure = match op {
            Operation::Check => Error::Control,
            Operation::Queue => Error::Promote,
            Operation::Remove => Error::Clear,
        };
        let id = state.single();
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let refs = args.iter().map(String::as_str).collect::<Vec<_>>();
                let result = if op == Operation::Queue
                    && !refs.contains(&"--package")
                    && !refs.contains(&"--output")
                {
                    cli.promote(&refs).await?
                } else {
                    cli.call(&refs, None, failure).await?
                };
                if op == Operation::Check {
                    metadata(id.ok_or(Error::Format)?, &result)
                } else {
                    Ok(String::new())
                }
            },
            move |result| Message::Inbox(Msg::Done(op, result)),
        )
    }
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
    let input: Element<'_, Message> = if m.input.len() > 1024 || m.input.contains(['\r', '\n']) {
        row![
            text(format!("{} bytes masked", m.input.len())).width(Fill),
            button("Reset")
                .style(button::secondary)
                .on_press_maybe(m.idle().then(|| Message::Input(String::new())))
        ]
        .align_y(Center)
        .width(Fill)
        .into()
    } else {
        text_input("Type a URL or paste text or HTML", &m.input)
            .secure(true)
            .on_input_maybe(m.idle().then_some(Message::Input))
            .on_submit_maybe(
                m.enabled(Command::Grab)
                    .then_some(Message::Run(Command::Grab)),
            )
            .on_paste(|_| Message::Paste)
            .padding(8)
            .into()
    };
    row![
        input,
        button("Paste")
            .style(button::secondary)
            .on_press_maybe(m.idle().then_some(Message::Paste)),
        action(
            if previewing {
                "Hide preview"
            } else {
                "Preview"
            },
            m.enabled(Command::Grab),
            Msg::Preview
        ),
        run(m, "Collect", Command::Grab),
        run(m, "Fetch Bunkr", Command::Bunkr).style(button::secondary)
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

impl App {
    pub(crate) fn inbox(&self) -> Element<'_, Message> {
        let m = &self.model;
        let state = &self.inbox;
        let mut body = column![
            entry(m, state.preview.is_some()),
            text("Preview and Collect are local. Check, Fetch Bunkr and queueing file pages can contact sites.").size(14)
        ].spacing(8);
        if let Some(info) = &state.preview {
            body = body.push(text(info).size(14));
        }
        let mut shown = 0;
        let mut links = column![].spacing(6).padding([0, 12]);
        for link in m.data.links.iter().filter(|link| state.matches(link)) {
            shown += 1;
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
            if state.selected.is_empty() {
                card = card.push(run(m, "Queue", Command::Promote(id)).style(button::secondary));
            } else {
                card = card.push(iced::widget::Space::new().height(31));
            }
            links = links.push(container(card).width(Fill).padding(10).style(if selected {
                container::bordered_box
            } else {
                container::rounded_box
            }));
        }
        body = body.push(self.inbox_toolbar(shown));
        if shown == 0 {
            let hint = if m.data.links.is_empty() {
                "Collect links to review them here."
            } else {
                "No matches. Try another host or filename."
            };
            return body.push(container(text(hint)).center(Fill)).into();
        }
        body = body.push(scrollable(links).height(Fill));
        if !state.selected.is_empty() {
            body = body.push(self.selection_actions());
        }
        body.into()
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
        let mut bar = row![
            text(summary).width(Fill),
            action("Deselect", idle, Msg::Deselect)
        ]
        .spacing(8)
        .align_y(Center);
        let mut panel = column![].spacing(6);
        if state.single().is_some() {
            bar = bar.push(action("Check", idle, Msg::Request(Operation::Check)));
            panel = panel.push(
                row![
                    text_input("Output path (filename only with package)", &state.output)
                        .on_input_maybe(idle.then_some(|s| Message::Inbox(Msg::Output(s))))
                        .padding(7),
                    text_input("Existing package (optional)", &state.package)
                        .on_input_maybe(idle.then_some(|s| Message::Inbox(Msg::Package(s))))
                        .padding(7)
                ]
                .spacing(8),
            );
            if let Some(info) = &state.metadata {
                panel = panel.push(text(info).size(14));
            }
        }
        bar = bar
            .push(
                action("Queue selected", idle, Msg::Request(Operation::Queue))
                    .style(button::primary),
            )
            .push(
                action(
                    if state.removing {
                        "Confirm removal"
                    } else {
                        "Remove"
                    },
                    idle,
                    Msg::Request(Operation::Remove),
                )
                .style(button::danger),
            );
        panel.push(bar).into()
    }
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
    fn check_only_displays_typed_fields_for_requested_id() {
        let report = "3 status=206 available=true type=secret length=129 filename=secret\n";
        assert_eq!(
            metadata(3, report).unwrap(),
            "Available   /   HTTP 206   /   129 bytes"
        );
        assert_eq!(metadata(1, report), Err(Error::Format));
        assert_eq!(
            metadata(3, &report.replace("129", "secret")),
            Err(Error::Format)
        );
        let missing = "3 status=404 available=false type=unknown length=unknown filename=unknown";
        assert_eq!(
            metadata(3, missing).unwrap(),
            "Unavailable   /   HTTP 404   /   Size unknown"
        );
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
        assert_eq!(s.arguments(Operation::Check).unwrap(), ["check", "2"]);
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
        s.metadata = Some("Available".into());
        s.reset();
        assert!(s.metadata.is_none());
        assert!(s.arguments(Operation::Queue).is_none());
    }

    #[test]
    fn busy_inbox_ignores_changes_and_requests() {
        let mut m = catalog();
        let mut s = State::default();
        s.handle(&mut m, Msg::Toggle(1, true));
        for (running, work) in [
            (true, Work::Idle),
            (false, Work::Sending),
            (false, Work::Loading),
        ] {
            m.running = running;
            m.work = work;
            s.handle(&mut m, Msg::SelectShown);
            s.handle(&mut m, Msg::Output("ignored".into()));
            assert!(s.handle(&mut m, Msg::Request(Operation::Queue)).is_none());
            assert_eq!(s.arguments(Operation::Queue).unwrap(), ["add-link", "1"]);
        }
    }
}
