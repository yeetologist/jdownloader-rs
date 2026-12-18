use crate::{
    App, Message,
    cli::Error,
    model::{Job, Work},
};
use iced::{
    Element, Fill, Subscription, Task, time,
    widget::{button, column, container, row, scrollable, text},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Worker {
    #[default]
    Unknown,
    Running,
    Stopping,
    Stopped,
}

impl Worker {
    pub fn parse(value: &str) -> Result<Self, Error> {
        match value.trim() {
            "running" => Ok(Self::Running),
            "stopping" => Ok(Self::Stopping),
            "stopped" => Ok(Self::Stopped),
            _ => Err(Error::Format),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Not checked",
            Self::Stopped => "Stopped",
            Self::Stopping => "Stopping after this batch",
            Self::Running => "Running",
        }
    }
}

#[derive(Default)]
pub struct Activity {
    worker: Worker,
    history: Vec<Job>,
    polling: bool,
    pub confirm: Option<u64>,
}

#[derive(Clone)]
pub enum Msg {
    Check,
    Start,
    Stop,
    Forget(u64),
    Removed(Result<(), Error>),
    Status(Result<Worker, Error>),
    History(Result<Vec<Job>, Error>),
    Poll,
    Polled(Result<(Worker, Vec<Job>), Error>),
}

impl App {
    pub fn activity_subscription(&self) -> Subscription<Message> {
        if matches!(self.activity.worker, Worker::Running | Worker::Stopping) {
            time::every(std::time::Duration::from_secs(2)).map(|_| Message::Activity(Msg::Poll))
        } else {
            Subscription::none()
        }
    }

    fn polled(&mut self, result: Result<(Worker, Vec<Job>), Error>) -> Task<Message> {
        self.activity.polling = false;
        let Ok((worker, jobs)) = result else {
            return Task::none();
        };
        let previous = std::mem::replace(&mut self.activity.worker, worker);
        if !self.model.running {
            for mut update in jobs {
                if let Some(job) = self.model.data.jobs.get_mut(&update.id) {
                    update.name = std::mem::take(&mut job.name);
                    *job = update;
                }
            }
        }
        if worker == Worker::Stopped
            && previous != Worker::Stopped
            && self.model.idle()
            && !self.model.running
        {
            self.model.notice = "Background queue stopped.";
            return self.refresh();
        }
        Task::none()
    }

    #[cfg(test)]
    fn worker_is(&self, worker: Worker) -> bool {
        self.activity.worker == worker
    }

    pub fn activity_update(&mut self, msg: Msg) -> Task<Message> {
        let m = &mut self.model;
        match msg {
            Msg::Poll if !self.activity.polling && m.work == Work::Idle => {
                self.activity.polling = true;
                let cli = self.cli.clone();
                return Task::perform(async move { cli.poll().await }, |r| {
                    Message::Activity(Msg::Polled(r))
                });
            }
            Msg::Poll => (),
            Msg::Polled(result) => return self.polled(result),
            Msg::History(result) => {
                m.work = Work::Idle;
                match result {
                    Ok(rows) => self.activity.history = rows,
                    Err(error) => m.error = Some(error),
                }
            }
            Msg::Removed(result) => {
                m.work = Work::Idle;
                if let Err(error) = result {
                    m.error = Some(error);
                } else {
                    m.notice = "Job removed. Published files were kept.";
                }
                return self.refresh();
            }
            Msg::Status(result) => {
                m.work = Work::Idle;
                match result {
                    Ok(worker) => {
                        self.activity.worker = worker;
                        if worker == Worker::Stopped {
                            m.work = Work::Loading;
                            let cli = self.cli.clone();
                            return Task::perform(async move { cli.history().await }, |r| {
                                Message::Activity(Msg::History(r))
                            });
                        }
                    }
                    Err(error) => {
                        self.activity.worker = Worker::Unknown;
                        m.error = Some(error);
                    }
                }
            }
            _ if !m.idle() => (),
            Msg::Forget(id) => {
                if !self.can_forget(id) {
                    return Task::none();
                }
                if self.activity.confirm != Some(id) {
                    self.activity.confirm = Some(id);
                    return Task::none();
                }
                self.activity.confirm = None;
                self.model.work = Work::Sending;
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        cli.call(&["forget", &id.to_string()], None, Error::Control)
                            .await
                            .map(drop)
                    },
                    |r| Message::Activity(Msg::Removed(r)),
                );
            }
            Msg::Check | Msg::Start | Msg::Stop => {
                let verb = match msg {
                    Msg::Start if self.activity.worker == Worker::Stopped => "daemon",
                    Msg::Stop if self.activity.worker == Worker::Running => "daemon-stop",
                    Msg::Check => "daemon-status",
                    _ => return Task::none(),
                };
                self.activity.confirm = None;
                m.work = Work::Sending;
                m.error = None;
                m.notice = "";
                let cli = self.cli.clone();
                return Task::perform(async move { cli.worker(verb).await }, |r| {
                    Message::Activity(Msg::Status(r))
                });
            }
        }
        Task::none()
    }

    fn can_forget(&self, id: u64) -> bool {
        self.model.idle()
            && !self.model.running
            && self.activity.worker == Worker::Stopped
            && self
                .model
                .data
                .jobs
                .get(&id)
                .is_some_and(|job| matches!(job.state.as_str(), "Completed" | "Cancelled"))
    }

    pub fn activity(&self) -> Element<'_, Message> {
        let a = &self.activity;
        let idle = self.model.idle();
        let controls = row![
            text(format!("Background queue: {}", a.worker.label()))
                .width(Fill)
                .size(19),
            button("Check status").on_press_maybe(idle.then_some(Message::Activity(Msg::Check))),
            button("Start background").on_press_maybe(
                (idle && a.worker == Worker::Stopped).then_some(Message::Activity(Msg::Start))
            ),
            button("Stop").on_press_maybe(
                (idle && a.worker == Worker::Running).then_some(Message::Activity(Msg::Stop))
            ),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center);
        let mut rows = column![].spacing(6);
        if a.worker != Worker::Stopped {
            rows = rows.push(text(
                "Stop the background queue and check status to load history.",
            ));
        } else if a.history.is_empty() {
            rows = rows.push(text("No finished downloads yet."));
        } else {
            for job in a.history.iter().rev() {
                let mut item = row![
                    text(format!("#{}", job.id)).width(78),
                    text(&job.state).width(110),
                    text(&job.name).width(Fill)
                ]
                .align_y(iced::Alignment::Center)
                .spacing(8);
                if self.can_forget(job.id) && job.state == self.model.data.jobs[&job.id].state {
                    let label = if a.confirm == Some(job.id) {
                        "Confirm removal"
                    } else {
                        "Remove from queue"
                    };
                    item = item.push(
                        button(label)
                            .style(button::secondary)
                            .on_press(Message::Activity(Msg::Forget(job.id))),
                    );
                }
                rows = rows.push(container(item).padding(10).style(container::rounded_box));
            }
        }
        column![
            controls,
            self.monitor_panel(),
            text("Background mode runs queued jobs with saved limits and extraction settings and continues after the window closes. Stop waits for the current batch.").size(14),
            text("History").size(20),
            text("Removing a job clears partial data but keeps the history and published file.").size(14),
            scrollable(rows).height(Fill),
        ].spacing(12).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Command;

    fn job(state: &str) -> Job {
        Job::parse(&format!("1 {state} 5/10 bytes 1 B/s"), true).unwrap()
    }

    #[test]
    fn reattaches_to_worker_and_refreshes_once_it_stops() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = App::boot(crate::cli::Cli::isolated(dir.path()));
        app.model.work = Work::Idle;
        app.model
            .data
            .jobs
            .insert(1, Job::parse("1 Queued a.bin", false).unwrap());
        assert!(!app.activity.polling);
        let _ = app.activity_update(Msg::Polled(Ok((Worker::Running, vec![job("Running")]))));
        assert!(app.activity.worker == Worker::Running);
        assert_eq!(app.model.data.jobs[&1].state, "Running");
        assert_eq!(app.model.data.jobs[&1].name, "a.bin");
        assert_eq!(app.model.data.jobs[&1].progress, Some(500));
        let _ = app.activity_update(Msg::Poll);
        assert!(app.activity.polling);
        let _ = app.activity_update(Msg::Poll);
        let _ = app.activity_update(Msg::Polled(Err(Error::Control)));
        assert!(!app.activity.polling && app.worker_is(Worker::Running));
        let _ = app.activity_update(Msg::Polled(Ok((Worker::Stopped, vec![]))));
        assert!(app.worker_is(Worker::Stopped));
        assert_eq!(app.model.notice, "Background queue stopped.");
        assert!(app.model.work == Work::Loading);
    }

    #[test]
    fn foreground_run_owns_snapshots_and_close_warns_first() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = App::boot(crate::cli::Cli::isolated(dir.path()));
        app.model.work = Work::Idle;
        app.model
            .data
            .jobs
            .insert(1, Job::parse("1 Queued a.bin", false).unwrap());
        assert!(app.model.begin(Command::Start));
        let _ = app.activity_update(Msg::Polled(Ok((Worker::Stopped, vec![job("Failed")]))));
        assert_eq!(app.model.data.jobs[&1].state, "Queued");
        assert_eq!(app.model.notice, "");
        let id = iced::window::Id::unique();
        let _ = app.update(Message::Close(id));
        assert!(app.model.notice.contains("Close again"));
        assert!(app.closing);
        let _ = app.update(Message::Select(crate::model::Tab::Links));
        assert!(!app.closing);
    }
}
