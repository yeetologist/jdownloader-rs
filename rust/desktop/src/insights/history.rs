use crate::{
    App, Message,
    cli::Error,
    insights::{
        HistoryItemDto, HistoryQueryDto, Msg as RootMsg, RetentionPolicyDto, format_bytes, run_cli,
        safe_reveal_target,
    },
    style::BOLD,
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, checkbox, column, container, row, scrollable, text, text_input},
};
use std::path::PathBuf;

const PAGE_SIZE: usize = 25;

#[derive(Clone, Debug)]
pub struct State {
    pub query: String,
    pub provider: String,
    pub package: String,
    pub integrity: String,
    pub min_size: String,
    pub missing_only: bool,
    pub duplicates_only: bool,
    pub page: usize,
    pub data: HistoryQueryDto,
    pub policy: Option<RetentionPolicyDto>,
    pub retention_mode: String,
    pub retention_value: String,
    pub loading: bool,
    pub notice: Option<String>,
    pub error: Option<Error>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            query: String::new(),
            provider: String::new(),
            package: String::new(),
            integrity: String::new(),
            min_size: String::new(),
            missing_only: false,
            duplicates_only: false,
            page: 0,
            data: HistoryQueryDto::default(),
            policy: None,
            retention_mode: String::from("keep-all"),
            retention_value: String::from("1000"),
            loading: false,
            notice: None,
            error: None,
        }
    }
}

#[derive(Clone)]
pub enum Msg {
    Refresh,
    Loaded(Result<(HistoryQueryDto, RetentionPolicyDto), Error>),
    Query(String),
    Provider(String),
    Package(String),
    Integrity(String),
    MinSize(String),
    MissingOnly(bool),
    DuplicatesOnly(bool),
    ApplyFilters,
    PrevPage,
    NextPage,
    Redownload(u64),
    Reveal(PathBuf),
    Forget(u64),
    RetentionMode(String),
    RetentionValue(String),
    SavePolicy,
    Prune,
    ActionDone(Result<String, Error>),
}

impl State {
    pub fn build_query_args(&self) -> Vec<String> {
        let mut args = vec![
            String::from("history"),
            String::from("--json"),
            String::from("--check-presence"),
            String::from("--offset"),
            (self.page * PAGE_SIZE).to_string(),
            String::from("--limit"),
            PAGE_SIZE.to_string(),
        ];
        if !self.query.trim().is_empty() {
            args.push(String::from("--query"));
            args.push(self.query.trim().to_owned());
        }
        if !self.provider.trim().is_empty() {
            args.push(String::from("--provider"));
            args.push(self.provider.trim().to_owned());
        }
        if !self.package.trim().is_empty() {
            args.push(String::from("--package"));
            args.push(self.package.trim().to_owned());
        }
        if !self.integrity.trim().is_empty() {
            args.push(String::from("--integrity"));
            args.push(self.integrity.trim().to_owned());
        }
        if let Ok(min) = self.min_size.trim().parse::<u64>()
            && min > 0
        {
            args.push(String::from("--min-size"));
            args.push(min.to_string());
        }
        if self.missing_only {
            args.push(String::from("--missing"));
        }
        if self.duplicates_only {
            args.push(String::from("--duplicates"));
        }
        args
    }
}

impl App {
    pub fn insights_history_load(&mut self) -> Task<Message> {
        self.insights.history.loading = true;
        let cli = self.cli.clone();
        let query_args = self.insights.history.build_query_args();
        Task::perform(
            async move {
                let raw_hist = run_cli(cli.clone(), query_args).await?;
                let hist: HistoryQueryDto =
                    serde_json::from_str(&raw_hist).map_err(|_| Error::Format)?;
                let raw_pol = run_cli(
                    cli,
                    vec![
                        String::from("history"),
                        String::from("policy"),
                        String::from("--json"),
                    ],
                )
                .await?;
                let pol: RetentionPolicyDto =
                    serde_json::from_str(&raw_pol).map_err(|_| Error::Format)?;
                Ok((hist, pol))
            },
            |res| Message::Insights(RootMsg::History(Msg::Loaded(res))),
        )
    }

    pub fn insights_history_update(&mut self, msg: Msg) -> Task<Message> {
        let st = &mut self.insights.history;
        match msg {
            Msg::Refresh | Msg::ApplyFilters => {
                st.page = 0;
                self.insights_history_load()
            }
            Msg::Loaded(Ok((data, policy))) => {
                st.loading = false;
                st.error = None;
                st.data = data;
                st.retention_mode.clone_from(&policy.mode);
                if let Some(n) = policy.max_entries {
                    st.retention_value = n.to_string();
                } else if let Some(d) = policy.max_age_days {
                    st.retention_value = d.to_string();
                }
                st.policy = Some(policy);
                Task::none()
            }
            Msg::Loaded(Err(err)) => {
                st.loading = false;
                st.error = Some(err);
                Task::none()
            }
            Msg::Query(v) => {
                st.query = v;
                Task::none()
            }
            Msg::Provider(v) => {
                st.provider = v;
                st.page = 0;
                self.insights_history_load()
            }
            Msg::Package(v) => {
                st.package = v;
                Task::none()
            }
            Msg::Integrity(v) => {
                st.integrity = v;
                st.page = 0;
                self.insights_history_load()
            }
            Msg::MinSize(v) => {
                st.min_size = v;
                Task::none()
            }
            Msg::MissingOnly(v) => {
                st.missing_only = v;
                st.page = 0;
                self.insights_history_load()
            }
            Msg::DuplicatesOnly(v) => {
                st.duplicates_only = v;
                st.page = 0;
                self.insights_history_load()
            }
            Msg::PrevPage => {
                st.page = st.page.saturating_sub(1);
                self.insights_history_load()
            }
            Msg::NextPage => {
                if (st.page + 1) * PAGE_SIZE < st.data.matched_count {
                    st.page += 1;
                    return self.insights_history_load();
                }
                Task::none()
            }
            other => self.insights_history_action(other),
        }
    }

    fn insights_history_action(&mut self, msg: Msg) -> Task<Message> {
        let st = &mut self.insights.history;
        match msg {
            Msg::Redownload(id) => self.history_cli_task(vec![
                String::from("history"),
                String::from("redownload"),
                id.to_string(),
            ]),
            Msg::Reveal(path) => {
                let Some(target) = safe_reveal_target(&path) else {
                    st.notice = Some(String::from("File and parent folder are missing on disk."));
                    return Task::none();
                };
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || opener::reveal(target))
                            .await
                            .map_err(|_| Error::Control)?
                            .map_err(|_| Error::Control)?;
                        Ok(String::from("Revealed in file manager."))
                    },
                    |res| Message::Insights(RootMsg::History(Msg::ActionDone(res))),
                )
            }
            Msg::Forget(id) => self.history_cli_task(vec![String::from("forget"), id.to_string()]),
            Msg::RetentionMode(mode) => {
                st.retention_mode = mode;
                Task::none()
            }
            Msg::RetentionValue(v) => {
                st.retention_value = v;
                Task::none()
            }
            Msg::SavePolicy => {
                let mut args = vec![
                    String::from("history"),
                    String::from("policy"),
                    String::from("--mode"),
                    st.retention_mode.clone(),
                ];
                if st.retention_mode == "max-entries" {
                    args.push(String::from("--max-entries"));
                    args.push(st.retention_value.trim().to_owned());
                } else if st.retention_mode == "max-age-days" {
                    args.push(String::from("--max-age-days"));
                    args.push(st.retention_value.trim().to_owned());
                }
                self.history_cli_task(args)
            }
            Msg::Prune => {
                self.history_cli_task(vec![String::from("history"), String::from("prune")])
            }
            Msg::ActionDone(Ok(out)) => {
                st.notice = Some(out.trim().to_owned());
                st.error = None;
                self.insights_history_load()
            }
            Msg::ActionDone(Err(err)) => {
                st.error = Some(err);
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn history_cli_task(&self, args: Vec<String>) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(async move { run_cli(cli, args).await }, |res| {
            Message::Insights(RootMsg::History(Msg::ActionDone(res)))
        })
    }

    pub fn insights_history_panel(&self) -> Element<'_, Message> {
        let st = &self.insights.history;
        let filters = column![
            row![
                text("Download History").size(18).font(BOLD),
                text(format!(
                    "{} matched / {} total",
                    st.data.matched_count, st.data.total_records
                ))
                .size(13),
                button(text("Refresh").size(13))
                    .on_press(Message::Insights(RootMsg::History(Msg::Refresh))),
            ]
            .spacing(12)
            .align_y(Center),
            row![
                text_input("Search filename, source, destination...", &st.query)
                    .on_input(|v| Message::Insights(RootMsg::History(Msg::Query(v))))
                    .on_submit(Message::Insights(RootMsg::History(Msg::ApplyFilters)))
                    .width(Fill),
                text_input("Package", &st.package)
                    .on_input(|v| Message::Insights(RootMsg::History(Msg::Package(v))))
                    .on_submit(Message::Insights(RootMsg::History(Msg::ApplyFilters)))
                    .width(140),
                text_input("Min bytes", &st.min_size)
                    .on_input(|v| Message::Insights(RootMsg::History(Msg::MinSize(v))))
                    .on_submit(Message::Insights(RootMsg::History(Msg::ApplyFilters)))
                    .width(100),
                button(text("Filter").size(13))
                    .on_press(Message::Insights(RootMsg::History(Msg::ApplyFilters))),
            ]
            .spacing(8)
            .align_y(Center),
            history_facets(st),
        ]
        .spacing(8);

        let retention = retention_bar(st);

        let mut list = column![].spacing(6);
        if st.data.items.is_empty() {
            list = list.push(text("No history entries match the current filters.").size(14));
        } else {
            for item in &st.data.items {
                list = list.push(history_row(item));
            }
        }

        let pager = row![
            button(text("Prev").size(13)).on_press_maybe(
                (st.page > 0).then_some(Message::Insights(RootMsg::History(Msg::PrevPage)))
            ),
            text(format!("Page {}", st.page + 1)).size(13),
            button(text("Next").size(13)).on_press_maybe(
                ((st.page + 1) * PAGE_SIZE < st.data.matched_count)
                    .then_some(Message::Insights(RootMsg::History(Msg::NextPage)))
            ),
        ]
        .spacing(10)
        .align_y(Center);

        let mut body = column![filters, retention].spacing(10);
        if let Some(notice) = &st.notice {
            body = body.push(text(notice).size(13));
        }
        if let Some(err) = st.error {
            body = body.push(text(err.to_string()).size(13));
        }
        body = body.push(scrollable(list).height(Fill)).push(pager);
        container(body)
            .padding(12)
            .style(container::bordered_box)
            .width(Fill)
            .height(Fill)
            .into()
    }
}

fn retention_bar(st: &State) -> Element<'_, Message> {
    row![
        text("Retention:").size(13).font(BOLD),
        mode_chip(&st.retention_mode, "keep-all", "Keep all (default)"),
        mode_chip(&st.retention_mode, "max-entries", "Max entries"),
        mode_chip(&st.retention_mode, "max-age-days", "Max age (days)"),
        text_input("Limit", &st.retention_value)
            .on_input(|v| Message::Insights(RootMsg::History(Msg::RetentionValue(v))))
            .width(80),
        button(text("Save policy").size(13))
            .on_press(Message::Insights(RootMsg::History(Msg::SavePolicy))),
        button(text("Prune now").size(13))
            .on_press(Message::Insights(RootMsg::History(Msg::Prune))),
    ]
    .spacing(6)
    .align_y(Center)
    .wrap()
    .into()
}

fn provider_chip<'a>(
    current: &str,
    value: &'static str,
    label: &'static str,
) -> Element<'a, Message> {
    let active = current == value;
    button(
        text(if active {
            format!("[{label}]")
        } else {
            label.to_owned()
        })
        .size(12),
    )
    .on_press(Message::Insights(RootMsg::History(Msg::Provider(
        value.to_owned(),
    ))))
    .into()
}

fn integrity_chip<'a>(
    current: &str,
    value: &'static str,
    label: &'static str,
) -> Element<'a, Message> {
    let active = current == value;
    button(
        text(if active {
            format!("[{label}]")
        } else {
            label.to_owned()
        })
        .size(12),
    )
    .on_press(Message::Insights(RootMsg::History(Msg::Integrity(
        value.to_owned(),
    ))))
    .into()
}

fn mode_chip<'a>(current: &str, value: &'static str, label: &'static str) -> Element<'a, Message> {
    let active = current == value;
    button(
        text(if active {
            format!("[{label}]")
        } else {
            label.to_owned()
        })
        .size(12),
    )
    .on_press(Message::Insights(RootMsg::History(Msg::RetentionMode(
        value.to_owned(),
    ))))
    .into()
}

fn history_row(item: &HistoryItemDto) -> Element<'_, Message> {
    let rec = &item.record;
    let size_label = rec
        .size_bytes
        .map_or_else(|| String::from("size unknown"), format_bytes);
    let pkg_label = rec
        .package
        .as_deref()
        .map_or_else(String::new, |p| format!(" · pkg:{p}"));
    let dup_label = if !item.duplicates.is_empty() {
        format!(" · DUP ({})", item.duplicates[0].tier)
    } else if !item.weak_hints.is_empty() {
        String::from(" · name/size hint only")
    } else {
        String::new()
    };

    let info = column![
        text(format!(
            "#{} {} · {} · {} · {} · {}{}{}",
            rec.job_id,
            rec.filename,
            rec.provider,
            size_label,
            rec.integrity,
            item.presence,
            pkg_label,
            dup_label
        ))
        .size(13)
        .font(BOLD),
        text(format!(
            "{}  <-  {}",
            rec.destination.display(),
            rec.sanitized_source
        ))
        .size(12),
    ]
    .spacing(2)
    .width(Fill);

    let actions = row![
        button(text("Redownload").size(12)).on_press(Message::Insights(RootMsg::History(
            Msg::Redownload(rec.job_id)
        ))),
        button(text("Reveal").size(12)).on_press(Message::Insights(RootMsg::History(Msg::Reveal(
            rec.destination.clone(),
        )))),
        button(text("Forget").size(12))
            .on_press(Message::Insights(RootMsg::History(Msg::Forget(rec.job_id)))),
    ]
    .spacing(6);

    container(row![info, actions].spacing(10).align_y(Center))
        .padding(8)
        .style(container::bordered_box)
        .width(Fill)
        .into()
}

fn history_facets(st: &State) -> Element<'_, Message> {
    row![
        provider_chip(&st.provider, "", "All providers"),
        provider_chip(&st.provider, "direct", "Direct"),
        provider_chip(&st.provider, "gofile", "GoFile"),
        provider_chip(&st.provider, "bunkr", "Bunkr"),
        provider_chip(&st.provider, "pixeldrain", "Pixeldrain"),
        provider_chip(&st.provider, "filester", "Filester"),
        provider_chip(&st.provider, "cyberfile", "CyberFile"),
        provider_chip(&st.provider, "uploadrar", "UploadRAR"),
        provider_chip(&st.provider, "katfile", "KatFile"),
        provider_chip(&st.provider, "lulustream", "LuluStream"),
        provider_chip(&st.provider, "kvs-demo", "KVS Demo"),
        provider_chip(&st.provider, "streamcash", "StreamCash"),
        provider_chip(&st.provider, "my3cloud", "My3Cloud"),
        provider_chip(&st.provider, "rapidgator", "RapidGator"),
        provider_chip(&st.provider, "google_drive", "Google Drive"),
        provider_chip(&st.provider, "mediafire", "MediaFire"),
        provider_chip(&st.provider, "keep2share", "Keep2Share"),
        provider_chip(&st.provider, "turbobit", "Turbobit"),
        integrity_chip(&st.integrity, "", "Any integrity"),
        integrity_chip(&st.integrity, "verified-sha256", "SHA-256"),
        integrity_chip(&st.integrity, "unverified", "Unverified"),
        checkbox(st.missing_only)
            .label("Missing only")
            .on_toggle(|v| Message::Insights(RootMsg::History(Msg::MissingOnly(v)))),
        checkbox(st.duplicates_only)
            .label("Strong duplicates only")
            .on_toggle(|v| Message::Insights(RootMsg::History(Msg::DuplicatesOnly(v)))),
    ]
    .spacing(6)
    .align_y(Center)
    .wrap()
    .into()
}
