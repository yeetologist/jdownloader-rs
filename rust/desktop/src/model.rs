use crate::cli::Error;
use iced::widget::text_editor;
use reqwest::Url;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    #[default]
    Downloads,
    Links,
    Packages,
    Settings,
    Activity,
    Logs,
    Extraction,
    Automation,
    Mirrors,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Pause,
    Cancel,
    Resume,
    Retry,
}

impl Action {
    pub fn verb(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Cancel => "cancel",
            Self::Resume => "resume",
            Self::Retry => "retry",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Start,
    Control(u64, Action),
    Grab,
    Fetch,
    FetchSelected,
    Promote(u64),
    PromoteAll,
    Clear,
}

pub fn label(value: &str) -> String {
    value
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}

fn record(line: &str) -> Result<(u64, &str), Error> {
    let (number, rest) = line.split_once(' ').ok_or(Error::Format)?;
    let id = number.parse().map_err(|_| Error::Format)?;
    if id == 0 {
        return Err(Error::Format);
    }
    Ok((id, rest))
}

#[derive(Clone, Debug)]
pub struct Link {
    pub id: u64,
    pub name: String,
}

impl Link {
    pub fn parse(line: &str) -> Result<Self, Error> {
        let (id, raw) = record(line)?;
        let url = Url::parse(raw).map_err(|_| Error::Format)?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::Format);
        }
        let name = format!("{}{}", url.host_str().ok_or(Error::Format)?, url.path());
        Ok(Self { id, name })
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub state: String,
    pub detail: String,
    pub progress: Option<u16>,
    pub done_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: u64,
}

impl Job {
    pub fn parse(line: &str, snapshot: bool) -> Result<Self, Error> {
        let (id, rest) = record(line)?;
        let (state, value) = rest.split_once(' ').ok_or(Error::Format)?;
        if !matches!(
            state,
            "Queued" | "Running" | "Paused" | "Completed" | "Failed" | "Cancelled"
        ) {
            return Err(Error::Format);
        }
        let mut job = Self {
            id,
            state: state.into(),
            name: String::new(),
            detail: String::new(),
            progress: None,
            done_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
        };
        if snapshot {
            let (bytes, tail) = value.split_once(" bytes ").ok_or(Error::Format)?;
            let (done, total) = bytes.split_once('/').ok_or(Error::Format)?;
            let done: u64 = done.parse().map_err(|_| Error::Format)?;
            job.done_bytes = done;
            if total != "--" {
                let total: u64 = total.parse().map_err(|_| Error::Format)?;
                job.total_bytes = Some(total);
                if total > 0 {
                    job.progress =
                        u16::try_from(u128::from(done.min(total)) * 1000 / u128::from(total)).ok();
                }
            }
            if let Some(speed) = tail
                .strip_prefix('(')
                .and_then(|s| s.split_once(" B/s"))
                .and_then(|(num, _)| num.trim().parse::<u64>().ok())
            {
                job.speed_bps = speed;
            }
            job.detail = label(value);
        } else {
            job.name = label(value);
        }
        Ok(job)
    }

    pub fn allows(&self, action: Action) -> bool {
        match action {
            Action::Pause => matches!(self.state.as_str(), "Queued" | "Running"),
            Action::Cancel => matches!(self.state.as_str(), "Queued" | "Running" | "Paused"),
            Action::Resume => matches!(self.state.as_str(), "Paused" | "Failed"),
            Action::Retry => matches!(self.state.as_str(), "Failed" | "Queued"),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Data {
    pub jobs: BTreeMap<u64, Job>,
    pub links: Vec<Link>,
    pub packages: Vec<(i32, String)>,
    pub package_tree: Vec<crate::pkg_ui::PackageNodeDto>,
    pub filtered: Vec<(Link, String)>,
    pub info: BTreeMap<u64, crate::inbox::meta::Info>,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Work {
    #[default]
    Idle,
    Loading,
    Sending,
}

pub const INPUT_LIMIT: usize = 1 << 20;

#[derive(Default)]
pub struct Model {
    pub data: Data,
    pub tab: Tab,
    pub input: String,
    pub editor: text_editor::Content,
    pub collecting: Vec<String>,
    pub running: bool,
    pub work: Work,
    pub polling: bool,
    pub error: Option<Error>,
    pub confirm_clear: bool,
    pub notice: &'static str,
}

impl Model {
    pub fn idle(&self) -> bool {
        self.work == Work::Idle
    }

    pub fn set_input(&mut self, value: String) -> Result<(), Error> {
        if value.len() > INPUT_LIMIT {
            return Err(Error::Input);
        }
        self.editor = text_editor::Content::with_text(&value);
        self.input = value;
        Ok(())
    }

    pub fn edit(&mut self, action: text_editor::Action) -> Result<(), Error> {
        if !action.is_edit() {
            self.editor.perform(action);
            return Ok(());
        }
        let cursor = self.editor.cursor();
        self.editor.perform(action);
        let value = self.editor.text();
        if value.len() > INPUT_LIMIT {
            self.editor = text_editor::Content::with_text(&self.input);
            self.editor.move_to(cursor);
            return Err(Error::Input);
        }
        self.input = value;
        Ok(())
    }

    pub fn collect(&mut self, command: Command) -> Option<String> {
        if !self.enabled(command) {
            return None;
        }
        self.confirm_clear = false;
        self.error = None;
        self.notice = "Collecting links. You can keep editing and submit more.";
        self.collecting.push(self.input.clone());
        Some(self.input.clone())
    }

    pub fn collected(&mut self, submitted: &str, result: Result<(), Error>) {
        if let Some(index) = self.collecting.iter().position(|text| text == submitted) {
            self.collecting.swap_remove(index);
        }
        if let Err(error) = result {
            self.error = Some(error);
            return;
        }
        if self.input == submitted {
            self.input.clear();
            self.editor = text_editor::Content::new();
        }
        self.notice = if self.collecting.is_empty() {
            "Collection finished. Review the inbox below."
        } else {
            "A batch finished. Other batches are still collecting."
        };
    }

    pub fn enabled(&self, command: Command) -> bool {
        if let Command::Grab | Command::Fetch | Command::FetchSelected = command {
            return !self.input.trim().is_empty() && !self.collecting.contains(&self.input);
        }
        if self.work != Work::Idle {
            return false;
        }
        match command {
            Command::Control(id, action) => self
                .data
                .jobs
                .get(&id)
                .is_some_and(|job| job.allows(action)),
            Command::Start => {
                !self.running
                    && !self.polling
                    && self.data.jobs.values().any(|job| job.state == "Queued")
            }
            Command::Grab | Command::Fetch | Command::FetchSelected => false,
            Command::Promote(id) => self
                .data
                .links
                .binary_search_by_key(&id, |link| link.id)
                .is_ok(),
            Command::PromoteAll => !self.data.links.is_empty(),
            Command::Clear => self.collecting.is_empty() && !self.data.links.is_empty(),
        }
    }

    pub fn begin(&mut self, command: Command) -> bool {
        if !self.enabled(command) {
            return false;
        }
        if command == Command::Clear && !self.confirm_clear {
            self.confirm_clear = true;
            return false;
        }
        self.confirm_clear = false;
        self.error = None;
        self.notice = "";
        if command == Command::Start {
            self.running = true;
            self.tab = Tab::Downloads;
        } else {
            self.work = Work::Sending;
        }
        true
    }

    pub fn finish(&mut self, command: Command, result: Result<(), Error>) {
        if command == Command::Start {
            self.running = false;
        } else {
            self.work = Work::Idle;
        }
        if let Err(error) = result {
            self.error = Some(error);
            return;
        }
        self.notice = match command {
            Command::Grab | Command::Fetch | Command::FetchSelected => {
                "Collection finished. Review the inbox below."
            }
            Command::Promote(_) | Command::PromoteAll if self.running => {
                "Added to Downloads. The active run starts it when a slot opens."
            }
            Command::Promote(_) | Command::PromoteAll => {
                "Added to Downloads. Choose Start to transfer."
            }
            Command::Start => "Queue run finished.",
            Command::Clear => "Inbox cleared.",
            Command::Control(_, Action::Resume) if self.running => {
                "Requeued. The active run starts it when a slot opens."
            }
            Command::Control(_, Action::Resume) => "Requeued. Choose Start to transfer.",
            Command::Control(..) => "Request sent. Check the job state for confirmation.",
        };
    }

    pub fn snapshot(&mut self, result: Result<Vec<Job>, Error>) {
        self.polling = false;
        if !self.running {
            return;
        }
        match result {
            Ok(jobs) => {
                if self.error == Some(Error::Snapshot) {
                    self.error = None;
                }
                for mut update in jobs {
                    if let Some(job) = self.data.jobs.get_mut(&update.id) {
                        update.name = std::mem::take(&mut job.name);
                        *job = update;
                    }
                }
            }
            Err(error) => {
                self.error.get_or_insert(error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_allows_controls_but_serializes_catalog_writes() {
        let mut model = Model::default();
        model
            .data
            .jobs
            .insert(4, Job::parse("4 Queued local file.bin", false).unwrap());
        assert!(model.begin(Command::Start));
        assert!(!model.begin(Command::Start));
        model.snapshot(Ok(vec![
            Job::parse("4 Running 3/4 bytes (1 B/s, ETA 1s)", true).unwrap(),
        ]));
        let job = &model.data.jobs[&4];
        assert_eq!(job.progress, Some(750));
        assert_eq!(job.name, "local file.bin");
        assert!(job.detail.contains("ETA 1s"));
        let pause = Command::Control(4, Action::Pause);
        assert!(model.begin(pause));
        assert!(!model.begin(Command::Control(4, Action::Cancel)));
        model.finish(pause, Ok(()));
        model.snapshot(Ok(vec![
            Job::parse("4 Paused 3/-- bytes (0 B/s, ETA --)", true).unwrap(),
        ]));
        let resume = Command::Control(4, Action::Resume);
        assert!(model.begin(resume));
        assert!(!model.begin(Command::Control(4, Action::Cancel)));
        model.finish(resume, Ok(()));
        assert!(model.notice.contains("active run"));
        model.finish(Command::Start, Ok(()));
        model.snapshot(Ok(vec![
            Job::parse("4 Running 0/4 bytes (0 B/s, ETA --)", true).unwrap(),
        ]));
        assert!(model.begin(resume));
    }

    #[test]
    fn inbox_retains_failed_input_and_confirms_clear() {
        let mut model = Model {
            input: "test".into(),
            ..Model::default()
        };
        assert!(model.begin(Command::Grab));
        model.finish(Command::Grab, Err(Error::Grab));
        assert_eq!(model.input, "test");
        assert_eq!(model.error, Some(Error::Grab));
        assert!(!model.begin(Command::PromoteAll));
        model
            .data
            .links
            .push(Link::parse("1 https://example.test/a").unwrap());
        assert!(model.enabled(Command::PromoteAll));
        assert!(!model.begin(Command::Clear));
        assert!(model.begin(Command::Clear));
    }

    #[test]
    fn selected_item_collection_preserves_new_edits_during_transfers() {
        let mut model = Model {
            running: true,
            ..Model::default()
        };
        let item = "https://pixeldrain.eu.cc/#album=Test1234&item=0";
        model.set_input(item.into()).unwrap();
        let submitted = model.collect(Command::FetchSelected).unwrap();
        assert_eq!(submitted, item);
        assert!(!model.enabled(Command::FetchSelected));
        model.set_input("https://example.test/new".into()).unwrap();
        model.collected(&submitted, Ok(()));
        assert_eq!(model.editor.text(), "https://example.test/new");
        assert!(model.running);
    }

    #[test]
    fn input_stays_editable_and_async_results_keep_newer_edits() {
        use iced::widget::text_editor::{Action, Edit};
        let mut model = Model {
            running: true,
            ..Model::default()
        };
        let paste = |text: &str| Action::Edit(Edit::Paste(std::sync::Arc::new(text.into())));
        let first = "https://a.test/one?token=visible\nhttps://a.test/two\n";
        model.edit(paste(first)).unwrap();
        assert_eq!(model.input, first);
        assert_eq!(model.editor.text(), first);
        model.edit(Action::SelectAll).unwrap();
        assert_eq!(model.editor.selection().as_deref(), Some(first));
        let submitted = model.collect(Command::Grab).unwrap();
        assert_eq!(submitted, first);
        assert!(!model.enabled(Command::Grab));
        model.edit(Action::Edit(Edit::Delete)).unwrap();
        model.edit(paste("https://b.test/three")).unwrap();
        let second = model.collect(Command::Fetch).unwrap();
        assert_eq!(model.collecting.len(), 2);
        model.collected(&submitted, Ok(()));
        assert_eq!(model.input, "https://b.test/three");
        assert!(model.notice.contains("still collecting"));
        model.edit(paste("\nhttps://b.test/four")).unwrap();
        model.collected(&second, Err(Error::Grab));
        assert_eq!(model.error, Some(Error::Grab));
        assert_eq!(model.input, "https://b.test/three\nhttps://b.test/four");
        assert_eq!(model.collecting.len(), 0);
        let before = model.input.clone();
        let huge = "x".repeat(INPUT_LIMIT);
        assert_eq!(model.edit(paste(&huge)), Err(Error::Input));
        assert_eq!(model.input, before);
        assert_eq!(model.editor.text(), before);
        assert_eq!(model.set_input(huge.clone() + "x"), Err(Error::Input));
        assert_eq!(model.input, before);
        assert!(model.set_input(huge).is_ok());
        let resume = Command::Control(9, super::Action::Resume);
        assert!(!model.enabled(resume));
        model.collected(&model.input.clone(), Ok(()));
        assert!(model.input.is_empty() && model.editor.text().is_empty());
    }

    #[test]
    fn output_never_echoes_credentials_or_queries() {
        let link =
            Link::parse("3 https://user:secret@example.test/file?token=secret#fragment").unwrap();
        assert_eq!(link.name, "example.test/file");
        assert_eq!(label("folder/file?token=secret"), "folder/file");
        let error = Job::parse("1 https://secret.invalid/path", true).unwrap_err();
        assert!(!error.to_string().contains("secret"));
        assert!(!format!("{:?}", crate::Message::Input("secret".into())).contains("secret"));
        let paste = iced::widget::text_editor::Action::Edit(
            iced::widget::text_editor::Edit::Paste(std::sync::Arc::new("secret".into())),
        );
        assert!(!format!("{:?}", crate::Message::Edit(paste)).contains("secret"));
        let collected = crate::Message::Collected("secret".into(), Err(Error::Grab));
        assert!(!format!("{collected:?}").contains("secret"));
    }
}
