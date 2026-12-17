use crate::cli::Error;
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Pause,
    Cancel,
    Resume,
}

impl Action {
    pub fn verb(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Cancel => "cancel",
            Self::Resume => "resume",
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
        };
        if snapshot {
            let (bytes, _) = value.split_once(" bytes ").ok_or(Error::Format)?;
            let (done, total) = bytes.split_once('/').ok_or(Error::Format)?;
            let done: u64 = done.parse().map_err(|_| Error::Format)?;
            if total != "--" {
                let total: u64 = total.parse().map_err(|_| Error::Format)?;
                if total > 0 {
                    job.progress =
                        u16::try_from(u128::from(done.min(total)) * 1000 / u128::from(total)).ok();
                }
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
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Data {
    pub jobs: BTreeMap<u64, Job>,
    pub links: Vec<Link>,
    pub packages: Vec<(i32, String)>,
    pub filtered: Vec<(Link, String)>,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Work {
    #[default]
    Idle,
    Loading,
    Sending,
}

#[derive(Default)]
pub struct Model {
    pub data: Data,
    pub tab: Tab,
    pub input: String,
    pub running: bool,
    pub work: Work,
    pub polling: bool,
    pub error: Option<Error>,
    pub confirm_clear: bool,
    pub notice: &'static str,
}

impl Model {
    pub fn idle(&self) -> bool {
        self.work == Work::Idle && !self.running
    }

    pub fn enabled(&self, command: Command) -> bool {
        if self.work != Work::Idle {
            return false;
        }
        match command {
            Command::Control(id, action) => {
                (!self.running || action != Action::Resume)
                    && self
                        .data
                        .jobs
                        .get(&id)
                        .is_some_and(|job| job.allows(action))
            }
            Command::Start => {
                self.idle()
                    && !self.polling
                    && self.data.jobs.values().any(|job| job.state == "Queued")
            }
            Command::Grab | Command::Fetch | Command::FetchSelected => {
                self.idle() && !self.input.trim().is_empty()
            }
            Command::Promote(id) => {
                self.idle()
                    && self
                        .data
                        .links
                        .binary_search_by_key(&id, |link| link.id)
                        .is_ok()
            }
            Command::PromoteAll | Command::Clear => self.idle() && !self.data.links.is_empty(),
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
                self.input.clear();
                "Collection finished. Review the inbox below."
            }
            Command::Promote(_) | Command::PromoteAll => {
                "Added to Downloads. Choose Start to transfer."
            }
            Command::Start => "Queue run finished.",
            Command::Clear => "Inbox cleared.",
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
        assert!(!model.begin(resume));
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
    fn output_never_echoes_credentials_or_queries() {
        let link =
            Link::parse("3 https://user:secret@example.test/file?token=secret#fragment").unwrap();
        assert_eq!(link.name, "example.test/file");
        assert_eq!(label("folder/file?token=secret"), "folder/file");
        let error = Job::parse("1 https://secret.invalid/path", true).unwrap_err();
        assert!(!error.to_string().contains("secret"));
        assert!(!format!("{:?}", crate::Message::Input("secret".into())).contains("secret"));
    }
}
