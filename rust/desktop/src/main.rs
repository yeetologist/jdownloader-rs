mod activity;
mod automation;
mod cli;
mod desktop;
mod folders;
mod inbox;
mod launch;
mod layout;
mod legacy_import;
mod logs;
mod media;
mod model;
mod monitor;
mod settings;
mod shell;
mod style;
mod table;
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
    let _instance = match cli.claim() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let cli_state = cli.state.clone();
    let app = iced::application(move || App::boot(cli.clone()), App::update, App::view)
        .title("JDownloader")
        .theme(|app: &App| style::theme(app.settings.light))
        .window(window::Settings {
            icon: style::icon(),
            ..layout::Layout::load(&cli_state).window()
        })
        .exit_on_close_request(false)
        .subscription(App::subscription);
    if app.run().is_err() {
        eprintln!("Desktop session unavailable or interrupted.");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

struct App {
    activity: activity::Activity,
    cli: Cli,
    desktop: desktop::Desktop,
    folders: folders::State,
    inbox: inbox::State,
    logs: logs::Logs,
    media: media::State,
    automation: automation::AutomationEditorState,
    legacy: legacy_import::Wizard,
    settings: settings::Settings,
    shell: shell::Shell,
    table: table::Table,
    model: Model,
    monitor: monitor::Monitor,
    closing: bool,
}

#[derive(Clone)]
enum Message {
    Activity(activity::Msg),
    Desktop(desktop::Msg),
    Folders(folders::Msg),
    Inbox(inbox::Msg),
    Logs(logs::Msg),
    Automation(automation::Msg),
    Legacy(legacy_import::Msg),
    Media(media::Msg),
    Settings(settings::Msg),
    Shell(shell::Msg),
    Table(table::Msg),
    Select(Tab),
    Input(String),
    Paste,
    Refresh,
    Loaded(Result<Data, Error>),
    Run(Command),
    Finished(Command, Result<(), Error>),
    Tick,
    Snapshot(Result<Vec<Job>, Error>),
    Close(window::Id),
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::mem::discriminant(self).fmt(f)
    }
}

impl App {
    fn boot(mut cli: Cli) -> (Self, Task<Message>) {
        let mut app = Self {
            activity: activity::Activity::default(),
            desktop: desktop::Desktop::load(&cli.state),
            settings: settings::Settings::load(&mut cli),
            shell: shell::Shell::load(&cli.state),
            folders: folders::State::default(),
            inbox: inbox::State::load(&cli.state),
            logs: logs::Logs::default(),
            media: media::State::default(),
            automation: automation::AutomationEditorState::default(),
            legacy: legacy_import::Wizard::default(),
            table: table::Table::default(),
            cli,
            model: Model::default(),
            monitor: monitor::Monitor::default(),
            closing: false,
        };
        app.table.widths = app.shell.layout.columns;
        let load = app.refresh();
        let tools = app.update_media(media::Msg::CheckTools);
        let rules = app.load_automation();
        let cli = app.cli.clone();
        let attach = Task::perform(async move { cli.poll().await }, |r| {
            Message::Activity(activity::Msg::Polled(r))
        });
        (app, Task::batch([load, attach, tools, rules]))
    }

    fn subscription(&self) -> Subscription<Message> {
        let close = window::close_requests().map(Message::Close);
        let tick = if self.model.running {
            time::every(Duration::from_secs(1)).map(|_| Message::Tick)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            table::listen(),
            shell::listen(),
            self.desktop.subscription(),
            close,
            tick,
            self.activity_subscription(),
            self.inbox.subscription(),
        ])
    }

    fn close(&mut self, id: window::Id) -> Task<Message> {
        if !self.shell.quitting && self.tray_ready() && self.desktop.prefs.close_to_tray {
            return self.hide();
        }
        self.shell.quitting = false;
        let busy = self.model.running || self.model.work == Work::Sending;
        if busy && !self.closing {
            self.closing = true;
            self.model.notice = if self.model.running {
                "A queue run is active and keeps going without the window. Close again to exit."
            } else {
                "A change is still being saved. Close again to exit anyway."
            };
            return Task::none();
        }
        self.save_layout();
        window::close(id)
    }

    fn refresh(&mut self) -> Task<Message> {
        if !self.model.idle() {
            return Task::none();
        }
        self.inbox.reset();
        self.model.work = Work::Loading;
        self.model.confirm_clear = false;
        let cli = self.cli.clone();
        let media = self.update_media(media::Msg::RefreshQueued);
        Task::batch([
            Task::perform(async move { cli.refresh().await }, Message::Loaded),
            media,
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let live = matches!(
            message,
            Message::Snapshot(_) | Message::Activity(activity::Msg::Polled(_))
        );
        let task = self.notify(message);
        if live {
            let connections = self.cli.defaults.connections();
            self.monitor
                .record(&self.model.data.jobs, &self.cli.state, connections);
        }
        task
    }

    fn notify(&mut self, message: Message) -> Task<Message> {
        if self.desktop.prefs.notify
            && matches!(
                message,
                Message::Loaded(_)
                    | Message::Snapshot(_)
                    | Message::Activity(activity::Msg::Polled(_))
            )
        {
            let before = desktop::states(&self.model.data.jobs);
            let task = self.dispatch(message);
            return Task::batch([task, self.desktop.announce(&before, &self.model.data.jobs)]);
        }
        self.dispatch(message)
    }

    fn dispatch(&mut self, message: Message) -> Task<Message> {
        let model = &mut self.model;
        match message {
            Message::Desktop(msg) => return self.desktop_update(msg),
            Message::Activity(msg) => return self.activity_update(msg),
            Message::Folders(msg) => return self.update_folders(msg),
            Message::Inbox(msg) => return self.update_inbox(msg),
            Message::Logs(msg) => return self.update_logs(msg),
            Message::Automation(msg) => return self.update_automation(msg),
            Message::Legacy(msg) => return self.update_legacy(msg),
            Message::Media(msg) => return self.update_media(msg),
            Message::Settings(msg) => return self.update_settings(msg),
            Message::Shell(msg) => return self.shell_update(msg),
            Message::Table(msg) => return self.update_table(msg),
            Message::Close(id) => return self.close(id),
            Message::Select(tab) => {
                self.closing = false;
                self.activity.confirm = None;
                self.folders.cancel_confirmation();
                self.inbox.dismiss();
                model.tab = tab;
                if tab == Tab::Logs {
                    return self.update_logs(logs::Msg::Load);
                }
                model.confirm_clear = false;
                if tab == Tab::Activity && model.idle() {
                    return self.activity_update(activity::Msg::Check);
                }
            }
            Message::Input(value) if model.idle() => {
                self.inbox.dismiss();
                model.confirm_clear = false;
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
                    Ok(data) => {
                        model.data = data;
                        self.inbox.sync_filtered(&model.data.filtered);
                        self.table.reconcile(model);
                    }
                    Err(error) => model.error = Some(error),
                }
            }
            Message::Run(command) if model.begin(command) => {
                let input = if matches!(
                    command,
                    Command::Grab | Command::Fetch | Command::FetchSelected
                ) {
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
