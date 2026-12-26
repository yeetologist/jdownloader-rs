mod activity;
mod attention;
mod automation;
mod automation_hub;
mod cli;
mod cyberfile;
mod decisions;
mod desktop;
mod extraction;
mod folders;
mod inbox;
mod insights;
mod launch;
mod layout;
mod legacy_import;
#[cfg(test)]
mod live;
mod logs;
mod media;
mod mirrors;
mod model;
mod monitor;
mod pkg_ui;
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
    attention: attention::Attention,
    cli: Cli,
    desktop: desktop::Desktop,
    extraction: extraction::State,
    folders: folders::State,
    inbox: inbox::State,
    insights: insights::Insights,
    logs: logs::Logs,
    decisions: decisions::Decisions,
    media: media::State,
    automation: automation::AutomationEditorState,
    hub: automation_hub::AutomationHub,
    mirrors: mirrors::MirrorsState,
    legacy: legacy_import::Wizard,
    settings: settings::Settings,
    shell: shell::Shell,
    table: table::Table,
    model: Model,
    monitor: monitor::Monitor,
    closing: bool,
    stale: bool,
    cyberfile: Option<cyberfile::Prompt>,
    inbox_base: String,
}

#[derive(Clone)]
enum Message {
    Cyberfile(cyberfile::Msg),
    Activity(activity::Msg),
    Attention(attention::Msg),
    Desktop(desktop::Msg),
    Extraction(extraction::Msg),
    Folders(folders::Msg),
    Inbox(inbox::Msg),
    Insights(insights::Msg),
    Logs(logs::Msg),
    Decisions(decisions::Msg),
    Automation(automation::Msg),
    AutomationHub(automation_hub::Msg),
    Mirrors(mirrors::Msg),
    Legacy(legacy_import::Msg),
    Media(media::Msg),
    Settings(settings::Msg),
    Shell(shell::Msg),
    Table(table::Msg),
    Select(Tab),
    Input(String),
    Edit(iced::widget::text_editor::Action),
    Paste,
    Refresh,
    Loaded(Result<Data, Error>),
    Run(Command),
    Finished(Command, Result<(), Error>),
    Collected(String, Result<(), Error>),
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
            insights: insights::Insights::default(),
            logs: logs::Logs::default(),
            attention: attention::Attention::default(),
            decisions: decisions::Decisions::default(),
            extraction: extraction::State::default(),
            media: media::State::default(),
            automation: automation::AutomationEditorState::default(),
            hub: automation_hub::AutomationHub::default(),
            mirrors: mirrors::MirrorsState::default(),
            legacy: legacy_import::Wizard::default(),
            table: table::Table::default(),
            cli,
            model: Model::default(),
            monitor: monitor::Monitor::default(),
            closing: false,
            stale: false,
            cyberfile: None,
            inbox_base: String::new(),
        };
        app.table.widths = app.shell.layout.columns;
        app.table.load_collapsed(&app.cli.state);
        let load = app.refresh();
        let att = app.update_attention(attention::Msg::Load);
        let tools = app.update_media(media::Msg::CheckTools);
        let rules = app.load_automation();
        let hub = app.load_automation_hub();
        let mirrors = app.load_mirrors();
        let cli = app.cli.clone();
        let attach = Task::perform(async move { cli.attach().await }, |r| {
            Message::Activity(activity::Msg::Polled(r))
        });
        (
            app,
            Task::batch([load, att, attach, tools, rules, hub, mirrors]),
        )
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
            self.stale = true;
            return Task::none();
        }
        self.stale = false;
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

    fn input(&mut self, message: Message) -> Task<Message> {
        let model = &mut self.model;
        match message {
            Message::Input(value) => {
                self.inbox.dismiss();
                model.confirm_clear = false;
                model.error = model.set_input(value).err();
            }
            Message::Edit(action) => {
                if action.is_edit() {
                    self.inbox.dismiss();
                    model.confirm_clear = false;
                }
                model.error = model.edit(action).err();
            }
            Message::Paste => {
                return iced::clipboard::read().map(|value| {
                    let text = std::sync::Arc::new(value.unwrap_or_default());
                    Message::Edit(iced::widget::text_editor::Action::Edit(
                        iced::widget::text_editor::Edit::Paste(text),
                    ))
                });
            }
            _ => (),
        }
        Task::none()
    }

    fn select_tab(&mut self, tab: Tab) -> Task<Message> {
        self.closing = false;
        self.activity.confirm = None;
        self.folders.cancel_confirmation();
        self.inbox.dismiss();
        self.model.tab = tab;
        match tab {
            Tab::Logs => {
                return Task::batch([
                    self.update_logs(logs::Msg::Load),
                    self.update_decisions(decisions::Msg::Load),
                    self.load_insights_for_tab(tab),
                ]);
            }
            Tab::Extraction => return self.update_extraction(extraction::Msg::Load),
            Tab::Automation => {
                return Task::batch([self.load_automation_hub(), self.load_automation()]);
            }
            Tab::Mirrors => return self.load_mirrors(),
            _ => (),
        }
        self.model.confirm_clear = false;
        if tab == Tab::Activity {
            let hist = self.load_insights_for_tab(tab);
            if self.model.idle() {
                return Task::batch([self.activity_update(activity::Msg::Check), hist]);
            }
            return hist;
        }
        if tab == Tab::Settings {
            return self.load_insights_for_tab(tab);
        }
        Task::none()
    }

    fn dispatch(&mut self, message: Message) -> Task<Message> {
        let model = &mut self.model;
        match message {
            Message::Desktop(msg) => return self.desktop_update(msg),
            Message::Activity(msg) => return self.activity_update(msg),
            Message::Folders(msg) => return self.update_folders(msg),
            Message::Inbox(msg) => return self.update_inbox(msg),
            Message::Insights(msg) => return self.insights_update(msg),
            Message::Logs(msg) => return self.update_logs(msg),
            Message::Attention(msg) => return self.update_attention(msg),
            Message::Decisions(msg) => return self.update_decisions(msg),
            Message::Extraction(msg) => return self.update_extraction(msg),
            Message::Cyberfile(msg) => return self.update_cyberfile(msg),
            Message::Automation(msg) => return self.update_automation(msg),
            Message::AutomationHub(msg) => return self.update_automation_hub(msg),
            Message::Mirrors(msg) => return self.update_mirrors(msg),
            Message::Legacy(msg) => return self.update_legacy(msg),
            Message::Media(msg) => return self.update_media(msg),
            Message::Settings(msg) => return self.update_settings(msg),
            Message::Shell(msg) => return self.shell_update(msg),
            Message::Table(msg) => return self.update_table(msg),
            Message::Close(id) => return self.close(id),
            Message::Select(tab) => return self.select_tab(tab),
            message @ (Message::Input(_) | Message::Edit(_) | Message::Paste) => {
                return self.input(message);
            }
            Message::Refresh if model.idle() => {
                model.error = None;
                model.notice = "";
                return Task::batch([self.refresh(), self.update_attention(attention::Msg::Load)]);
            }
            Message::Loaded(result) => {
                model.work = Work::Idle;
                match result {
                    Ok(data) => {
                        let progress = std::mem::take(&mut model.data.jobs);
                        model.data = data;
                        if model.running {
                            keep_progress(&mut model.data.jobs, progress);
                        }
                        self.inbox.sync_links(&model.data.filtered);
                        self.inbox.sync_info(&model.data);
                        self.inbox_base = self.cli.base_folder();
                        self.inbox.pkg.packages.prune(&model.data.links);
                        self.table.reconcile(model);
                    }
                    Err(error) => model.error = Some(error),
                }
                if self.stale {
                    return self.refresh();
                }
            }
            Message::Run(Command::Fetch) => {
                return self.update_inbox(inbox::Msg::Add);
            }
            Message::Run(command @ (Command::Grab | Command::FetchSelected)) => {
                let Some(input) = model.collect(command) else {
                    return Task::none();
                };
                let cli = self.cli.clone();
                return Task::perform(
                    async move {
                        let result = cli.run(command, input.clone()).await;
                        (input, result)
                    },
                    |(input, result)| Message::Collected(input, result),
                );
            }
            Message::Collected(input, result) => {
                let locked = matches!(result, Err(Error::CyberfilePassword));
                model.collected(&input, result);
                if locked {
                    let urls = cyberfile::links(&input);
                    self.ask_cyberfile(urls, cyberfile::Retry::Collect(input));
                }
                return self.refresh();
            }
            Message::Run(command) if model.begin(command) => {
                let cli = self.cli.clone();
                return Task::perform(
                    async move { cli.run(command, String::new()).await },
                    move |result| Message::Finished(command, result),
                );
            }
            Message::Finished(command, result) => {
                let locked = matches!(result, Err(Error::CyberfilePassword));
                model.finish(command, result);
                self.offer_cyberfile(command, locked);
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

fn keep_progress(
    jobs: &mut std::collections::BTreeMap<u64, Job>,
    old: std::collections::BTreeMap<u64, Job>,
) {
    for (id, previous) in old {
        if let Some(job) = jobs.get_mut(&id)
            && job.state == previous.state
        {
            job.detail = previous.detail;
            job.progress = previous.progress;
            job.done_bytes = previous.done_bytes;
            job.total_bytes = previous.total_bytes;
            job.speed_bps = previous.speed_bps;
        }
    }
}
