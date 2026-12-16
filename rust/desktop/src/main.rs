mod cli;
mod model;
mod style;
mod view;

use cli::{Cli, Error};
use iced::{Subscription, Task, time, window};
use model::{Command, Data, Job, Model, Tab, Work};
use std::{process::ExitCode, time::Duration};

fn main() -> ExitCode {
    let cli = match Cli::new() {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let app = iced::application(move || App::boot(cli.clone()), App::update, App::view)
        .title("JDownloader")
        .theme(style::theme(true))
        .window(window::Settings {
            size: iced::Size::new(1120., 740.),
            min_size: Some(iced::Size::new(900., 600.)),
            icon: style::icon(),
            ..window::Settings::default()
        })
        .subscription(App::subscription);
    if app.run().is_err() {
        eprintln!("Desktop session unavailable or interrupted.");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

struct App {
    cli: Cli,
    model: Model,
}

#[derive(Clone)]
enum Message {
    Select(Tab),
    Input(String),
    Paste,
    Refresh,
    Loaded(Result<Data, Error>),
    Run(Command),
    Finished(Command, Result<(), Error>),
    Tick,
    Snapshot(Result<Vec<Job>, Error>),
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::mem::discriminant(self).fmt(f)
    }
}

impl App {
    fn boot(cli: Cli) -> (Self, Task<Message>) {
        let mut app = Self {
            cli,
            model: Model::default(),
        };
        let load = app.refresh();
        (app, load)
    }

    fn subscription(&self) -> Subscription<Message> {
        if self.model.running {
            time::every(Duration::from_secs(1)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        }
    }

    fn refresh(&mut self) -> Task<Message> {
        if !self.model.idle() {
            return Task::none();
        }
        self.model.work = Work::Loading;
        self.model.confirm_clear = false;
        let cli = self.cli.clone();
        Task::perform(async move { cli.refresh().await }, Message::Loaded)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let model = &mut self.model;
        match message {
            Message::Select(tab) => {
                model.tab = tab;
                model.confirm_clear = false;
            }
            Message::Input(value) if model.idle() => {
                if value.len() > 1 << 20 {
                    model.error = Some(Error::Input);
                    model.input.clear();
                } else {
                    model.input = value;
                    model.error = None;
                }
            }
            Message::Paste if model.idle() => {
                return iced::clipboard::read()
                    .map(|value| Message::Input(value.unwrap_or_default()));
            }
            Message::Refresh if model.idle() => {
                model.error = None;
                model.notice = "";
                return self.refresh();
            }
            Message::Loaded(result) => {
                model.work = Work::Idle;
                match result {
                    Ok(data) => model.data = data,
                    Err(error) => model.error = Some(error),
                }
            }
            Message::Run(command) if model.begin(command) => {
                let input = if matches!(command, Command::Grab | Command::Bunkr) {
                    model.input.clone()
                } else {
                    String::new()
                };
                let cli = self.cli.clone();
                return Task::perform(
                    async move { cli.run(command, input).await },
                    move |result| Message::Finished(command, result),
                );
            }
            Message::Finished(command, result) => {
                model.finish(command, result);
                return self.refresh();
            }
            Message::Tick if model.running && !model.polling => {
                model.polling = true;
                let cli = self.cli.clone();
                return Task::perform(async move { cli.status().await }, Message::Snapshot);
            }
            Message::Snapshot(result) => model.snapshot(result),
            _ => (),
        }
        Task::none()
    }
}
