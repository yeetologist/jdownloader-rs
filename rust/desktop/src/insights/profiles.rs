use crate::{
    App, Message,
    cli::Error,
    insights::{Msg as RootMsg, ProfileStoreDto, SpeedProfileDto, format_bytes, run_cli},
    style::BOLD,
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, column, container, row, text, text_input},
};

#[derive(Clone, Debug, Default)]
pub struct State {
    pub store: ProfileStoreDto,
    pub name: String,
    pub speed: String,
    pub jobs: String,
    pub per_host: String,
    pub connections: String,
    pub host_profile: String,
    pub host_pattern: String,
    pub host_speed: String,
    pub host_per_host: String,
    pub host_connections: String,
    pub notice: Option<String>,
    pub error: Option<Error>,
}

#[derive(Clone)]
pub enum Msg {
    Refresh,
    Loaded(Result<ProfileStoreDto, Error>),
    Name(String),
    Speed(String),
    Jobs(String),
    PerHost(String),
    Connections(String),
    SaveProfile,
    HostProfile(String),
    HostPattern(String),
    HostSpeed(String),
    HostPerHost(String),
    HostConnections(String),
    SaveHostPolicy,
    Activate(String),
    Deactivate,
    Remove(String),
    ActionDone(Result<String, Error>),
}

impl App {
    pub fn insights_profiles_load(&mut self) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let raw = run_cli(
                    cli,
                    vec![
                        String::from("profile"),
                        String::from("list"),
                        String::from("--json"),
                    ],
                )
                .await?;
                serde_json::from_str(&raw).map_err(|_| Error::Format)
            },
            |res| Message::Insights(RootMsg::Profiles(Msg::Loaded(res))),
        )
    }

    pub fn insights_profiles_update(&mut self, msg: Msg) -> Task<Message> {
        let st = &mut self.insights.profiles;
        match msg {
            Msg::Refresh => self.insights_profiles_load(),
            Msg::Loaded(Ok(store)) => {
                st.store = store;
                st.error = None;
                Task::none()
            }
            Msg::Loaded(Err(err)) | Msg::ActionDone(Err(err)) => {
                st.error = Some(err);
                Task::none()
            }
            Msg::Name(v) => {
                st.name = v;
                Task::none()
            }
            Msg::Speed(v) => {
                st.speed = v;
                Task::none()
            }
            Msg::Jobs(v) => {
                st.jobs = v;
                Task::none()
            }
            Msg::PerHost(v) => {
                st.per_host = v;
                Task::none()
            }
            Msg::Connections(v) => {
                st.connections = v;
                Task::none()
            }
            Msg::HostProfile(v) => {
                st.host_profile = v;
                Task::none()
            }
            Msg::HostPattern(v) => {
                st.host_pattern = v;
                Task::none()
            }
            Msg::HostSpeed(v) => {
                st.host_speed = v;
                Task::none()
            }
            Msg::HostPerHost(v) => {
                st.host_per_host = v;
                Task::none()
            }
            Msg::HostConnections(v) => {
                st.host_connections = v;
                Task::none()
            }
            Msg::SaveProfile => self.save_profile_task(),
            Msg::SaveHostPolicy => self.save_host_policy_task(),
            Msg::Activate(name) => self.profile_cli_task(vec![
                String::from("profile"),
                String::from("activate"),
                name,
            ]),
            Msg::Deactivate => {
                self.profile_cli_task(vec![String::from("profile"), String::from("deactivate")])
            }
            Msg::Remove(name) => {
                self.profile_cli_task(vec![String::from("profile"), String::from("remove"), name])
            }
            Msg::ActionDone(Ok(out)) => {
                st.notice = Some(out.trim().to_owned());
                st.error = None;
                self.insights_profiles_load()
            }
        }
    }

    fn save_profile_task(&mut self) -> Task<Message> {
        let st = &mut self.insights.profiles;
        let name = st.name.trim().to_owned();
        if name.is_empty() {
            st.notice = Some(String::from("Enter a profile name first."));
            return Task::none();
        }
        let mut args = vec![String::from("profile"), String::from("save"), name];
        push_opt(&mut args, "--speed", &st.speed);
        push_opt(&mut args, "--jobs", &st.jobs);
        push_opt(&mut args, "--per-host", &st.per_host);
        push_opt(&mut args, "--connections", &st.connections);
        self.profile_cli_task(args)
    }

    fn save_host_policy_task(&mut self) -> Task<Message> {
        let st = &mut self.insights.profiles;
        let pname = st.host_profile.trim().to_owned();
        let pat = st.host_pattern.trim().to_owned();
        if pname.is_empty() || pat.is_empty() {
            st.notice = Some(String::from("Enter both profile name and host pattern."));
            return Task::none();
        }
        let mut args = vec![String::from("profile"), String::from("host"), pname, pat];
        push_opt(&mut args, "--speed", &st.host_speed);
        push_opt(&mut args, "--per-host", &st.host_per_host);
        push_opt(&mut args, "--connections", &st.host_connections);
        self.profile_cli_task(args)
    }

    fn profile_cli_task(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(async move { run_cli(cli, args).await }, |res| {
            Message::Insights(RootMsg::Profiles(Msg::ActionDone(res)))
        })
    }

    pub fn insights_profiles_panel(&self) -> Element<'_, Message> {
        let st = &self.insights.profiles;
        let active_label = st
            .store
            .active
            .as_deref()
            .unwrap_or("None (global defaults unchanged)");

        let mut col = column![
            row![
                text("Speed & Host Profiles").size(18).font(BOLD),
                text(format!("Active: {active_label}")).size(13),
                button(text("Deactivate").size(12))
                    .on_press_maybe(st.store.active.as_ref().map(|_| {
                        Message::Insights(RootMsg::Profiles(Msg::Deactivate))
                    })),
                button(text("Refresh").size(12))
                    .on_press(Message::Insights(RootMsg::Profiles(Msg::Refresh))),
            ]
            .spacing(10)
            .align_y(Center),
            text("Hard provider caps are always enforced: Bunkr <= 1 conn, Pixeldrain <= 1 conn / 5 jobs, GoFile <= 3 conn, Filester <= 4 conn, CyberFile <= 1 conn, KatFile <= 1 conn / 1 job, UploadRAR and LuluStream <= 20 conn, Global <= 40 jobs.")
                .size(12),
            row![
                text_input("Profile name", &st.name)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::Name(v))))
                    .width(130),
                text_input("Speed (e.g. 500KB/s)", &st.speed)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::Speed(v))))
                    .width(140),
                text_input("Jobs", &st.jobs)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::Jobs(v))))
                    .width(65),
                text_input("Per-host", &st.per_host)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::PerHost(v))))
                    .width(75),
                text_input("Conn", &st.connections)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::Connections(v))))
                    .width(65),
                button(text("Save Profile").size(12))
                    .on_press(Message::Insights(RootMsg::Profiles(Msg::SaveProfile))),
            ]
            .spacing(6)
            .align_y(Center)
            .wrap(),
            row![
                text_input("Target profile", &st.host_profile)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::HostProfile(v))))
                    .width(130),
                text_input("Host/provider (e.g. pixeldrain)", &st.host_pattern)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::HostPattern(v))))
                    .width(180),
                text_input("Host speed", &st.host_speed)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::HostSpeed(v))))
                    .width(100),
                text_input("Host jobs", &st.host_per_host)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::HostPerHost(v))))
                    .width(75),
                text_input("Host conn", &st.host_connections)
                    .on_input(|v| Message::Insights(RootMsg::Profiles(Msg::HostConnections(v))))
                    .width(75),
                button(text("Save Host Rule").size(12))
                    .on_press(Message::Insights(RootMsg::Profiles(Msg::SaveHostPolicy))),
            ]
            .spacing(6)
            .align_y(Center)
            .wrap(),
        ]
        .spacing(8);

        if let Some(notice) = &st.notice {
            col = col.push(text(notice).size(12));
        }
        if let Some(err) = st.error {
            col = col.push(text(err.to_string()).size(12));
        }
        for profile in &st.store.profiles {
            let is_active = st.store.active.as_deref() == Some(profile.name.as_str());
            col = col.push(profile_row(profile, is_active));
        }

        container(col)
            .padding(12)
            .style(container::bordered_box)
            .width(Fill)
            .into()
    }
}

fn push_opt(args: &mut Vec<String>, flag: &str, value: &str) {
    let v = value.trim();
    if !v.is_empty() {
        args.push(flag.to_owned());
        args.push(v.to_owned());
    }
}

fn profile_row(profile: &SpeedProfileDto, active: bool) -> Element<'_, Message> {
    let speed = profile.global_speed_bps.map_or_else(
        || String::from("unlimited"),
        |b| format!("{}/s", format_bytes(b)),
    );
    let summary = format!(
        "{}{} · speed={} · jobs={:?} · per_host={:?} · conn={:?} · host rules={}",
        if active { "[ACTIVE] " } else { "" },
        profile.name,
        speed,
        profile.max_jobs,
        profile.max_per_host,
        profile.max_connections,
        profile.host_policies.len()
    );
    let mut col = column![
        row![
            text(summary).size(13).font(BOLD).width(Fill),
            button(text("Activate").size(12)).on_press(Message::Insights(RootMsg::Profiles(
                Msg::Activate(profile.name.clone(),)
            ))),
            button(text("Remove").size(12)).on_press(Message::Insights(RootMsg::Profiles(
                Msg::Remove(profile.name.clone(),)
            ))),
        ]
        .spacing(8)
        .align_y(Center),
    ]
    .spacing(4);
    for rule in &profile.host_policies {
        let r_speed = rule
            .speed_bps
            .map_or_else(|| String::from("-"), |b| format!("{}/s", format_bytes(b)));
        col = col.push(
            text(format!(
                "  host={} enabled={} speed={} jobs={:?} conn={:?}",
                rule.host_pattern,
                rule.enabled,
                r_speed,
                rule.max_simultaneous,
                rule.max_connections
            ))
            .size(12),
        );
    }
    container(col)
        .padding(8)
        .style(container::bordered_box)
        .width(Fill)
        .into()
}
