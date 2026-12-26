use crate::{
    App, Message,
    cli::Error,
    insights::{
        DiskOverviewDto, Msg as RootMsg, TroubleshootItemDto, TroubleshootSummaryDto,
        VolumeOverviewDto, format_bytes, format_countdown, run_cli,
    },
    style::BOLD,
};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, column, container, row, scrollable, text},
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubView {
    #[default]
    Troubleshoot,
    Disk,
    Conflicts,
    RawLog,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub subview: SubView,
    pub summary: TroubleshootSummaryDto,
    pub disk: DiskOverviewDto,
    pub loading: bool,
    pub notice: Option<String>,
    pub error: Option<Error>,
}

#[derive(Clone)]
pub enum Msg {
    Select(SubView),
    Refresh,
    Loaded(Result<(TroubleshootSummaryDto, DiskOverviewDto), Error>),
    Resume(u64),
    Retry(u64),
    ClearHostWait(String),
    CopyDiagnostics,
    Exported(Result<String, Error>),
    ActionDone(Result<String, Error>),
}

impl App {
    pub fn insights_diagnostics_load(&mut self) -> Task<Message> {
        self.insights.diagnostics.loading = true;
        let cli = self.cli.clone();
        Task::perform(
            async move {
                let raw_tr = run_cli(
                    cli.clone(),
                    vec![String::from("troubleshoot"), String::from("--json")],
                )
                .await?;
                let tr: TroubleshootSummaryDto =
                    serde_json::from_str(&raw_tr).map_err(|_| Error::Format)?;
                let raw_disk =
                    run_cli(cli, vec![String::from("disk"), String::from("--json")]).await?;
                let disk: DiskOverviewDto =
                    serde_json::from_str(&raw_disk).map_err(|_| Error::Format)?;
                Ok((tr, disk))
            },
            |res| Message::Insights(RootMsg::Diagnostics(Msg::Loaded(res))),
        )
    }

    pub fn insights_diagnostics_update(&mut self, msg: Msg) -> Task<Message> {
        let st = &mut self.insights.diagnostics;
        match msg {
            Msg::Select(view) => {
                st.subview = view;
                if view == SubView::RawLog {
                    return self.update_logs(crate::logs::Msg::Load);
                }
                if view == SubView::Conflicts {
                    return self.update_decisions(crate::decisions::Msg::Load);
                }
                self.insights_diagnostics_load()
            }
            Msg::Refresh => self.insights_diagnostics_load(),
            Msg::Loaded(Ok((summary, disk))) => {
                st.loading = false;
                st.error = None;
                st.summary = summary;
                st.disk = disk;
                Task::none()
            }
            Msg::Loaded(Err(err)) => {
                st.loading = false;
                st.error = Some(err);
                Task::none()
            }
            Msg::Resume(id) => {
                let cli = self.cli.clone();
                Task::perform(
                    async move { run_cli(cli, vec![String::from("resume"), id.to_string()]).await },
                    |res| Message::Insights(RootMsg::Diagnostics(Msg::ActionDone(res))),
                )
            }
            Msg::Retry(id) => {
                let cli = self.cli.clone();
                Task::perform(
                    async move { run_cli(cli, vec![String::from("retry"), id.to_string()]).await },
                    |res| Message::Insights(RootMsg::Diagnostics(Msg::ActionDone(res))),
                )
            }
            Msg::ClearHostWait(host) => {
                let cli = self.cli.clone();
                Task::perform(
                    async move { run_cli(cli, clear_host_args(host)).await },
                    |res| Message::Insights(RootMsg::Diagnostics(Msg::ActionDone(res))),
                )
            }
            Msg::CopyDiagnostics => {
                let cli = self.cli.clone();
                Task::perform(
                    async move {
                        run_cli(
                            cli,
                            vec![String::from("troubleshoot"), String::from("--export")],
                        )
                        .await
                    },
                    |res| Message::Insights(RootMsg::Diagnostics(Msg::Exported(res))),
                )
            }
            Msg::Exported(Ok(report)) => {
                st.notice = Some(String::from(
                    "Copied sanitized diagnostics report (no tokens or credentials).",
                ));
                iced::clipboard::write(report)
            }
            Msg::Exported(Err(err)) | Msg::ActionDone(Err(err)) => {
                st.error = Some(err);
                Task::none()
            }
            Msg::ActionDone(Ok(out)) => {
                st.notice = Some(if out.trim().is_empty() {
                    String::from("Action applied.")
                } else {
                    out.trim().to_owned()
                });
                self.insights_diagnostics_load()
            }
        }
    }

    pub fn insights_diagnostics_screen(&self) -> Element<'_, Message> {
        let st = &self.insights.diagnostics;
        let nav = row![
            sub_btn(st.subview, SubView::Troubleshoot, "Troubleshooting"),
            sub_btn(st.subview, SubView::Disk, "Disk Overview"),
            sub_btn(st.subview, SubView::Conflicts, "Existing Files"),
            sub_btn(st.subview, SubView::RawLog, "Raw Diagnostic Log"),
            button(text("Refresh").size(13))
                .on_press(Message::Insights(RootMsg::Diagnostics(Msg::Refresh))),
            button(text("Copy Sanitized Diagnostics").size(13)).on_press(Message::Insights(
                RootMsg::Diagnostics(Msg::CopyDiagnostics)
            )),
        ]
        .spacing(8)
        .align_y(Center)
        .wrap();

        let content: Element<'_, Message> = match st.subview {
            SubView::Troubleshoot => troubleshoot_view(&st.summary),
            SubView::Disk => disk_view(&st.disk),
            SubView::Conflicts => self.decisions(),
            SubView::RawLog => self.logs(),
        };

        let mut root = column![nav].spacing(10);
        if self.attention.summary.pending > 0 || self.attention.summary.expired > 0 {
            root = root.push(self.attention_diagnostics_summary());
        }
        if let Some(notice) = &st.notice {
            root = root.push(text(notice).size(13));
        }
        if let Some(err) = st.error {
            root = root.push(text(err.to_string()).size(13));
        }
        root.push(content).height(Fill).width(Fill).into()
    }
}

fn clear_host_args(host: String) -> Vec<String> {
    vec![
        String::from("waits"),
        String::from("clear"),
        String::from("--host"),
        host,
    ]
}

fn sub_btn<'a>(current: SubView, target: SubView, label: &'static str) -> Element<'a, Message> {
    let text_label = if current == target {
        format!("[{label}]")
    } else {
        label.to_owned()
    };
    button(text(text_label).size(13).font(BOLD))
        .on_press(Message::Insights(RootMsg::Diagnostics(Msg::Select(target))))
        .into()
}

fn troubleshoot_view(summary: &TroubleshootSummaryDto) -> Element<'_, Message> {
    let mut col = column![].spacing(8);
    if !summary.host_cooldowns.is_empty() {
        col = col.push(text("Active Host Cooldowns").size(15).font(BOLD));
        for cd in &summary.host_cooldowns {
            col = col.push(
                container(
                    row![
                        text(format!(
                            "{} · {} · remaining {} · {}",
                            cd.host,
                            cd.cause,
                            format_countdown(cd.remaining_secs),
                            cd.meaningful_cause
                        ))
                        .size(13)
                        .width(Fill),
                        button(text("Clear wait").size(12)).on_press(Message::Insights(
                            RootMsg::Diagnostics(Msg::ClearHostWait(cd.host.clone()))
                        )),
                    ]
                    .spacing(10)
                    .align_y(Center),
                )
                .padding(8)
                .style(container::bordered_box)
                .width(Fill),
            );
        }
    }
    col = col.push(text("Jobs Requiring Attention").size(15).font(BOLD));
    if summary.items.is_empty() {
        col = col.push(text("No failed, paused, blocked or waiting downloads.").size(14));
    } else {
        for item in &summary.items {
            col = col.push(troubleshoot_card(item));
        }
    }
    scrollable(col).height(Fill).width(Fill).into()
}

fn troubleshoot_card(item: &TroubleshootItemDto) -> Element<'_, Message> {
    let cd = item.cooldown_remaining_secs.map_or_else(String::new, |s| {
        format!(" · cooldown {}", format_countdown(s))
    });
    let info = column![
        text(format!(
            "#{} {} · {} · {} ({}){}",
            item.job_id, item.filename, item.provider, item.engine_status, item.category, cd
        ))
        .size(13)
        .font(BOLD),
        text(&item.meaningful_cause).size(13),
        text(if item.routing.is_empty() {
            format!("Source (sanitized): {}", item.sanitized_source)
        } else {
            format!(
                "Source (sanitized): {} · {}",
                item.sanitized_source, item.routing
            )
        })
        .size(12),
    ]
    .spacing(3)
    .width(Fill);

    let mut actions = row![].spacing(6);
    if item
        .actions
        .iter()
        .any(|a| a == "retry" || a == "clear-wait")
    {
        actions = actions.push(
            button(text("Retry now").size(12)).on_press(Message::Insights(RootMsg::Diagnostics(
                Msg::Retry(item.job_id),
            ))),
        );
    }
    if item.actions.iter().any(|a| a == "resume") {
        actions = actions.push(button(text("Resume").size(12)).on_press(Message::Insights(
            RootMsg::Diagnostics(Msg::Resume(item.job_id)),
        )));
    }
    if item.actions.iter().any(|a| a == "check-disk") {
        actions = actions.push(
            button(text("Disk Overview").size(12)).on_press(Message::Insights(
                RootMsg::Diagnostics(Msg::Select(SubView::Disk)),
            )),
        );
    }

    container(row![info, actions].spacing(10).align_y(Center))
        .padding(10)
        .style(container::bordered_box)
        .width(Fill)
        .into()
}

fn disk_view(disk: &DiskOverviewDto) -> Element<'_, Message> {
    let mut col = column![
        text(format!(
            "Disk Overview · Forced free margin: {} · Known required: {} · Extraction est: {} · Unknown-size jobs: {}",
            format_bytes(disk.forced_free_bytes),
            format_bytes(disk.total_known_required_bytes),
            format_bytes(disk.total_extraction_estimate_bytes),
            disk.total_unknown_size_jobs
        ))
        .size(14)
        .font(BOLD),
    ]
    .spacing(8);

    if disk.volumes.is_empty() {
        col = col.push(text("No volume data available.").size(14));
    } else {
        for vol in &disk.volumes {
            col = col.push(volume_card(vol));
        }
    }
    scrollable(col).height(Fill).width(Fill).into()
}

fn volume_card(vol: &VolumeOverviewDto) -> Element<'_, Message> {
    let shortage = if vol.shortage_bytes > 0 {
        format!(" · SHORTAGE {}", format_bytes(vol.shortage_bytes))
    } else {
        String::new()
    };
    container(
        column![
            text(format!(
                "{} ({}) · status: {}{}",
                vol.volume_id,
                vol.sample_path.display(),
                vol.status,
                shortage
            ))
            .size(14)
            .font(BOLD),
            text(format!(
                "Available: {} · Total required (incl. forced free): {} · Projected free: {}",
                format_bytes(vol.available_bytes),
                format_bytes(vol.total_required_bytes),
                format_bytes(vol.projected_free_bytes),
            ))
            .size(13),
            text(format!(
                "Remaining downloads: {} ({} jobs, {} unknown size) · Already staged: {} · Extraction est: {} ({} archives) · Extra reservations: {}",
                format_bytes(vol.known_download_remaining_bytes),
                vol.job_count,
                vol.unknown_size_jobs,
                format_bytes(vol.already_staged_bytes),
                format_bytes(vol.extraction_estimate_bytes),
                vol.extraction_count,
                format_bytes(vol.active_reservation_bytes),
            ))
            .size(12),
        ]
        .spacing(4),
    )
    .padding(10)
    .style(container::bordered_box)
    .width(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Error};

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI"]
    fn host_waits_clear_and_conflicts_open_from_diagnostics() {
        let dir = tempfile::tempdir().unwrap();
        let cli = Cli::built(dir.path()).unwrap();
        std::fs::create_dir_all(&cli.state).unwrap();
        let until = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
            + 3_600_000;
        let waits = format!(
            r#"{{"version":1,"entries":[{{"scope":{{"host":"example.test"}},"cause":"ip-blocked","since_ms":1,"until_ms":{until},"detail":"Retry-After","retries":1}}]}}"#
        );
        std::fs::write(cli.state.join("waits.json"), waits).unwrap();
        let (mut app, _) = crate::App::boot(cli.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let call = |args: Vec<String>| {
            runtime.block_on(async {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                cli.call(&args, None, Error::Control).await
            })
        };
        let summary: TroubleshootSummaryDto =
            serde_json::from_str(&call(vec!["troubleshoot".into(), "--json".into()]).unwrap())
                .unwrap();
        assert_eq!(summary.host_cooldowns.len(), 1);
        assert_eq!(summary.host_cooldowns[0].host, "example.test");
        let _ = app.insights_diagnostics_update(Msg::ClearHostWait("example.test".into()));
        let cleared = call(clear_host_args("example.test".into())).unwrap();
        assert_eq!(cleared.trim(), "1");
        let summary: TroubleshootSummaryDto =
            serde_json::from_str(&call(vec!["troubleshoot".into(), "--json".into()]).unwrap())
                .unwrap();
        assert_eq!(summary.host_cooldowns.len(), 0);
        let _ = app.insights_diagnostics_update(Msg::Select(SubView::Conflicts));
        assert_eq!(app.insights.diagnostics.subview, SubView::Conflicts);
        let _ = app.insights_diagnostics_screen();
    }
}
