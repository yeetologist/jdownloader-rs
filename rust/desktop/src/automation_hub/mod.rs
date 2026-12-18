mod history;
pub mod model;
mod scheduler;
mod watch;

use crate::{App, Message, cli::Cli, style::BOLD};
use iced::{
    Alignment::Center,
    Element, Fill, Task,
    widget::{button, column, container, row, scrollable, text},
};
use model::{
    HistoryFilter, MissedPolicyChoice, NotificationItem, RuleAuditItem, ScheduleActionKind,
    ScheduleDraft, ScheduleItem, ScheduleRunItem, SubTab, TriggerKind, WatchDraft, WatchImportItem,
    WatchModeChoice, WatchRootItem,
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub schedules: Vec<ScheduleItem>,
    pub watch_roots: Vec<WatchRootItem>,
    pub schedule_runs: Vec<ScheduleRunItem>,
    pub schedule_notes: Vec<NotificationItem>,
    pub watch_imports: Vec<WatchImportItem>,
    pub rule_audit: Vec<RuleAuditItem>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    SelectSubTab(SubTab),
    Refresh,
    Loaded(Result<Snapshot, String>),
    CommandDone {
        result: Result<String, String>,
        refresh_queue: bool,
    },
    SchedName(String),
    SchedTrigger(TriggerKind),
    SchedTimeParam(String),
    SchedDays(String),
    SchedTimezone(String),
    SchedMissed(MissedPolicyChoice),
    SchedMaxDelay(String),
    SchedAction(ScheduleActionKind),
    SchedActionParam(String),
    SchedActionMessage(String),
    SchedAdd,
    SchedToggle(u64, bool),
    SchedRemove(u64),
    SchedTick,
    WatchPath(String),
    WatchDestination(String),
    WatchProcessed(String),
    WatchStability(String),
    WatchMode(WatchModeChoice),
    WatchAdd,
    WatchToggle(u64, bool),
    WatchRemove(u64),
    WatchScanAll,
    WatchScanRoot(u64),
    WatchSetMode(u64, WatchModeChoice),
    WatchDestDraft(u64, String),
    WatchSaveDestination(u64),
    WatchClearDestination(u64),
    HistoryFilter(HistoryFilter),
}

#[derive(Default)]
pub struct AutomationHub {
    pub subtab: SubTab,
    pub schedules: Vec<ScheduleItem>,
    pub watch_roots: Vec<WatchRootItem>,
    pub schedule_runs: Vec<ScheduleRunItem>,
    pub schedule_notes: Vec<NotificationItem>,
    pub watch_imports: Vec<WatchImportItem>,
    pub rule_audit: Vec<RuleAuditItem>,
    pub schedule_draft: ScheduleDraft,
    pub watch_draft: WatchDraft,
    pub dest_edits: BTreeMap<u64, String>,
    pub history_filter: HistoryFilter,
    pub status: Option<String>,
    pub error: Option<String>,
}

async fn load_snapshot(cli: Cli) -> Result<Snapshot, String> {
    let sched_raw = cli
        .run_raw(&[
            "schedule".to_owned(),
            "list".to_owned(),
            "--json".to_owned(),
        ])
        .await?;
    let watch_raw = cli
        .run_raw(&["watch".to_owned(), "list".to_owned(), "--json".to_owned()])
        .await?;
    let runs_raw = cli
        .run_raw(&[
            "schedule".to_owned(),
            "runs".to_owned(),
            "--json".to_owned(),
        ])
        .await?;
    let notes_raw = cli
        .run_raw(&[
            "schedule".to_owned(),
            "notifications".to_owned(),
            "--json".to_owned(),
        ])
        .await?;
    let imports_raw = cli
        .run_raw(&["watch".to_owned(), "status".to_owned(), "--json".to_owned()])
        .await?;
    let rules_hist_raw = cli
        .run_raw(&[
            "rules".to_owned(),
            "history".to_owned(),
            "--json".to_owned(),
        ])
        .await?;

    Ok(Snapshot {
        schedules: serde_json::from_str(&sched_raw).map_err(|e| e.to_string())?,
        watch_roots: serde_json::from_str(&watch_raw).map_err(|e| e.to_string())?,
        schedule_runs: serde_json::from_str(&runs_raw).map_err(|e| e.to_string())?,
        schedule_notes: serde_json::from_str(&notes_raw).map_err(|e| e.to_string())?,
        watch_imports: serde_json::from_str(&imports_raw).map_err(|e| e.to_string())?,
        rule_audit: serde_json::from_str(&rules_hist_raw).map_err(|e| e.to_string())?,
    })
}

impl App {
    pub fn load_automation_hub(&self) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(load_snapshot(cli), |res| {
            Message::AutomationHub(Msg::Loaded(res))
        })
    }

    fn run_hub_command(&self, args: Vec<String>, refresh_queue: bool) -> Task<Message> {
        let cli = self.cli.clone();
        Task::perform(async move { cli.run_raw(&args).await }, move |result| {
            Message::AutomationHub(Msg::CommandDone {
                result,
                refresh_queue,
            })
        })
    }

    pub fn update_automation_hub(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::SelectSubTab(tab) => {
                self.hub.subtab = tab;
                Task::batch([self.load_automation_hub(), self.load_automation()])
            }
            Msg::Refresh => Task::batch([self.load_automation_hub(), self.load_automation()]),
            Msg::Loaded(Ok(snap)) => {
                self.hub.schedules = snap.schedules;
                self.hub.watch_roots = snap.watch_roots;
                self.hub.schedule_runs = snap.schedule_runs;
                self.hub.schedule_notes = snap.schedule_notes;
                self.hub.watch_imports = snap.watch_imports;
                self.hub.rule_audit = snap.rule_audit;
                self.hub.error = None;
                Task::none()
            }
            Msg::Loaded(Err(err)) => {
                self.hub.error = Some(err);
                Task::none()
            }
            Msg::CommandDone {
                result,
                refresh_queue,
            } => {
                match result {
                    Ok(out) => {
                        self.hub.error = None;
                        self.hub.status = Some(out.trim().to_owned());
                    }
                    Err(err) => self.hub.error = Some(err),
                }
                let mut tasks = vec![self.load_automation_hub()];
                if refresh_queue {
                    tasks.push(self.refresh());
                }
                Task::batch(tasks)
            }
            Msg::HistoryFilter(filter) => {
                self.hub.history_filter = filter;
                Task::none()
            }
            other => self.update_hub_forms(other),
        }
    }

    fn update_hub_forms(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::SchedName(v) => self.hub.schedule_draft.name = v,
            Msg::SchedTrigger(v) => self.hub.schedule_draft.trigger = v,
            Msg::SchedTimeParam(v) => self.hub.schedule_draft.time_or_param = v,
            Msg::SchedDays(v) => self.hub.schedule_draft.days = v,
            Msg::SchedTimezone(v) => self.hub.schedule_draft.timezone = v,
            Msg::SchedMissed(v) => self.hub.schedule_draft.missed = v,
            Msg::SchedMaxDelay(v) => self.hub.schedule_draft.max_delay = v,
            Msg::SchedAction(v) => self.hub.schedule_draft.action = v,
            Msg::SchedActionParam(v) => self.hub.schedule_draft.action_param = v,
            Msg::SchedActionMessage(v) => self.hub.schedule_draft.action_message = v,
            Msg::SchedAdd => match self.hub.schedule_draft.to_cli_args() {
                Ok(args) => {
                    self.hub.schedule_draft.name.clear();
                    return self.run_hub_command(args, false);
                }
                Err(err) => self.hub.error = Some(err),
            },
            Msg::SchedToggle(id, enabled) => {
                let verb = if enabled { "enable" } else { "disable" };
                return self.run_hub_command(
                    vec!["schedule".to_owned(), verb.to_owned(), id.to_string()],
                    false,
                );
            }
            Msg::SchedRemove(id) => {
                return self.run_hub_command(
                    vec!["schedule".to_owned(), "remove".to_owned(), id.to_string()],
                    false,
                );
            }
            Msg::SchedTick => {
                return self.run_hub_command(vec!["schedule".to_owned(), "tick".to_owned()], true);
            }
            other => return self.update_watch_msg(other),
        }
        Task::none()
    }

    fn update_watch_msg(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::WatchPath(v) => self.hub.watch_draft.path = v,
            Msg::WatchDestination(v) => self.hub.watch_draft.destination = v,
            Msg::WatchProcessed(v) => self.hub.watch_draft.processed = v,
            Msg::WatchStability(v) => self.hub.watch_draft.stability_secs = v,
            Msg::WatchMode(v) => self.hub.watch_draft.mode = v,
            Msg::WatchAdd => match self.hub.watch_draft.to_cli_args() {
                Ok(args) => {
                    self.hub.watch_draft.path.clear();
                    self.hub.watch_draft.destination.clear();
                    self.hub.watch_draft.processed.clear();
                    return self.run_hub_command(args, false);
                }
                Err(err) => self.hub.error = Some(err),
            },
            Msg::WatchToggle(id, enabled) => {
                let verb = if enabled { "enable" } else { "disable" };
                return self.run_hub_command(
                    vec!["watch".to_owned(), verb.to_owned(), id.to_string()],
                    false,
                );
            }
            Msg::WatchRemove(id) => {
                return self.run_hub_command(
                    vec!["watch".to_owned(), "remove".to_owned(), id.to_string()],
                    false,
                );
            }
            Msg::WatchScanAll => {
                return self.run_hub_command(vec!["watch".to_owned(), "scan".to_owned()], true);
            }
            Msg::WatchScanRoot(id) => {
                return self.run_hub_command(
                    vec![
                        "watch".to_owned(),
                        "scan".to_owned(),
                        "--root".to_owned(),
                        id.to_string(),
                    ],
                    true,
                );
            }
            Msg::WatchSetMode(id, mode) => {
                return self.run_hub_command(
                    vec![
                        "watch".to_owned(),
                        "set-mode".to_owned(),
                        id.to_string(),
                        mode.cli_name().to_owned(),
                    ],
                    false,
                );
            }
            Msg::WatchDestDraft(id, val) => {
                self.hub.dest_edits.insert(id, val);
            }
            Msg::WatchSaveDestination(id) => {
                let dest = self
                    .hub
                    .dest_edits
                    .get(&id)
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                if dest.is_empty() {
                    self.hub.error =
                        Some("Enter a destination path or use Clear destination".to_owned());
                } else {
                    return self.run_hub_command(
                        vec![
                            "watch".to_owned(),
                            "set-destination".to_owned(),
                            id.to_string(),
                            dest,
                        ],
                        false,
                    );
                }
            }
            Msg::WatchClearDestination(id) => {
                self.hub.dest_edits.remove(&id);
                return self.run_hub_command(
                    vec![
                        "watch".to_owned(),
                        "set-destination".to_owned(),
                        id.to_string(),
                        "--clear".to_owned(),
                    ],
                    false,
                );
            }
            _ => {}
        }
        Task::none()
    }

    pub fn automation_tab(&self) -> Element<'_, Message> {
        let sub = self.hub.subtab;
        let nav = row![
            subtab_btn(
                sub,
                SubTab::Scheduler,
                format!("Scheduler ({})", self.hub.schedules.len())
            ),
            subtab_btn(
                sub,
                SubTab::FolderWatch,
                format!("Folder Watch ({})", self.hub.watch_roots.len())
            ),
            subtab_btn(
                sub,
                SubTab::EventRules,
                format!("Event Rules ({})", self.automation.rules.len())
            ),
            subtab_btn(
                sub,
                SubTab::History,
                format!(
                    "History ({})",
                    self.hub.schedule_runs.len()
                        + self.hub.watch_imports.len()
                        + self.hub.rule_audit.len()
                )
            ),
            button(text("Refresh").size(12).font(BOLD))
                .padding([6, 12])
                .style(button::secondary)
                .on_press(Message::AutomationHub(Msg::Refresh)),
        ]
        .spacing(8)
        .align_y(Center)
        .wrap();

        let mut header = column![
            row![
                text("Automation").size(18).font(BOLD),
                text("Safe declarative schedules, watched folders, event rules, and execution history. No arbitrary scripting or automatic OS power actions.")
                    .size(12)
                    .style(text::secondary),
            ]
            .spacing(12)
            .align_y(Center),
            nav,
        ]
        .spacing(10);

        if let Some(err) = &self.hub.error {
            header = header.push(
                container(text(err.as_str()).size(13).font(BOLD))
                    .style(container::danger)
                    .padding([6, 10])
                    .width(Fill),
            );
        }
        if let Some(status) = &self.hub.status {
            header = header.push(
                container(text(status.as_str()).size(12))
                    .style(container::bordered_box)
                    .padding([6, 10])
                    .width(Fill),
            );
        }

        let body: Element<'_, Message> = match sub {
            SubTab::Scheduler => scheduler::view(&self.hub).map(Message::AutomationHub),
            SubTab::FolderWatch => watch::view(&self.hub).map(Message::AutomationHub),
            SubTab::EventRules => self.automation_panel(),
            SubTab::History => history::view(&self.hub).map(Message::AutomationHub),
        };

        column![header, scrollable(body).height(Fill).width(Fill)]
            .spacing(12)
            .height(Fill)
            .width(Fill)
            .into()
    }
}

fn subtab_btn(current: SubTab, target: SubTab, label: String) -> Element<'static, Message> {
    button(text(label).size(13).font(BOLD))
        .padding([6, 12])
        .style(if current == target {
            button::primary
        } else {
            button::subtle
        })
        .on_press(Message::AutomationHub(Msg::SelectSubTab(target)))
        .into()
}

#[cfg(test)]
mod tests {
    use super::model::*;

    #[test]
    fn watch_draft_defaults_to_linkgrabber_and_builds_cli_args() {
        let mut draft = WatchDraft::default();
        assert_eq!(draft.mode, WatchModeChoice::LinkGrabber);
        assert!(draft.to_cli_args().is_err());
        draft.path = "/tmp/watch".to_owned();
        draft.destination = "/tmp/dest".to_owned();
        let args = draft.to_cli_args().unwrap();
        assert!(args.contains(&"linkgrabber".to_owned()));
        assert!(args.contains(&"--destination".to_owned()));
        assert!(args.contains(&"/tmp/dest".to_owned()));
    }

    #[test]
    fn schedule_draft_builds_profile_and_missed_policy_args() {
        let draft = ScheduleDraft {
            name: "Night".to_owned(),
            trigger: TriggerKind::Daily,
            time_or_param: "23:15".to_owned(),
            timezone: "America/New_York".to_owned(),
            missed: MissedPolicyChoice::RunOnce,
            max_delay: "900".to_owned(),
            action: ScheduleActionKind::ApplySpeedProfile,
            action_param: "NightFast".to_owned(),
            ..ScheduleDraft::default()
        };
        let args = draft.to_cli_args().unwrap();
        assert!(args.contains(&"--tz".to_owned()));
        assert!(args.contains(&"America/New_York".to_owned()));
        assert!(args.contains(&"run-once".to_owned()));
        assert!(args.contains(&"profile".to_owned()));
        assert!(args.contains(&"NightFast".to_owned()));
    }

    fn write_automation_fixtures(state: &std::path::Path) {
        std::fs::write(
            state.join("speed-profiles.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "version": 1,
                "profiles": [{
                    "name": "EcoNight",
                    "global_limit_bps": 256_000,
                    "max_jobs": 2,
                    "per_host": 1,
                    "connections": 1
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        std::fs::write(
            state.join("collection-rules.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "schema_version": 1,
                "rules": [{
                    "id": "deny-spam",
                    "name": "Deny spam",
                    "kind": "deny_filter",
                    "enabled": true,
                    "op": "contains",
                    "pattern": "spam.example",
                    "package_name": "",
                    "folder": "",
                    "rename": "",
                    "priority": 0
                }]
            }))
            .unwrap(),
        )
        .unwrap();
    }

    #[test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI pointing at a built jd-cli"]
    fn desktop_automation_scheduler_watch_and_history_end_to_end() {
        use super::*;
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let watch_dir = dir.path().join("watch");
        let dest_dir = dir.path().join("dest");
        fs::create_dir_all(&state).unwrap();
        fs::create_dir_all(&watch_dir).unwrap();
        fs::create_dir_all(&dest_dir).unwrap();
        write_automation_fixtures(&state);

        let cli = Cli::with_program(
            std::path::PathBuf::from(std::env::var_os("JD_DESKTOP_TEST_CLI").unwrap())
                .canonicalize()
                .unwrap(),
            state,
        );
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        runtime.block_on(async {
            let sched_args = ScheduleDraft {
                name: "NightProfile".to_owned(),
                trigger: TriggerKind::Daily,
                time_or_param: "23:45".to_owned(),
                timezone: "UTC".to_owned(),
                missed: MissedPolicyChoice::RunOnce,
                max_delay: "1200".to_owned(),
                action: ScheduleActionKind::ApplySpeedProfile,
                action_param: "EcoNight".to_owned(),
                ..ScheduleDraft::default()
            }
            .to_cli_args()
            .unwrap();
            cli.run_raw(&sched_args).await.unwrap();

            let self_loop = WatchDraft {
                path: watch_dir.display().to_string(),
                destination: watch_dir.display().to_string(),
                stability_secs: "0".to_owned(),
                ..WatchDraft::default()
            }
            .to_cli_args()
            .unwrap();
            assert!(cli.run_raw(&self_loop).await.is_err());

            let watch_args = WatchDraft {
                path: watch_dir.display().to_string(),
                destination: dest_dir.display().to_string(),
                stability_secs: "0".to_owned(),
                ..WatchDraft::default()
            }
            .to_cli_args()
            .unwrap();
            cli.run_raw(&watch_args).await.unwrap();

            fs::write(
                watch_dir.join("drop.urls"),
                "http://127.0.0.1:9/good.bin\nhttp://spam.example/bad.bin\n",
            )
            .unwrap();
            cli.run_raw(&[
                "watch".to_owned(),
                "scan".to_owned(),
                "--root".to_owned(),
                "1".to_owned(),
                "--json".to_owned(),
            ])
            .await
            .unwrap();

            let snap = load_snapshot(cli.clone()).await.unwrap();
            assert_eq!(snap.schedules.len(), 1);
            assert!(snap.schedules[0].next_run_at.is_some());
            assert!(!snap.watch_roots[0].is_direct_queue());
            assert_eq!(snap.watch_imports.len(), 1);

            let queued = cli.run_raw(&["list".to_owned()]).await.unwrap();
            assert_eq!(queued.trim(), "");
            let links = cli.run_raw(&["links".to_owned()]).await.unwrap();
            assert!(links.contains("good.bin"));
            assert!(!links.contains("spam.example"));

            cli.run_raw(&["add-link".to_owned(), "1".to_owned()])
                .await
                .unwrap();
            let after_promote = cli.run_raw(&["list".to_owned()]).await.unwrap();
            assert!(after_promote.contains(&dest_dir.join("good.bin").display().to_string()));

            cli.run_raw(&[
                "schedule".to_owned(),
                "tick".to_owned(),
                "--now".to_owned(),
                "2099-08-01T23:45:10Z".to_owned(),
                "--boot-id".to_owned(),
                "desk-e2e".to_owned(),
            ])
            .await
            .unwrap();
            let restarted = load_snapshot(cli.clone()).await.unwrap();
            assert_eq!(restarted.schedule_runs.len(), 1);
            assert!(restarted.schedule_runs[0].detail.contains("EcoNight"));

            let (mut app, _) = App::boot(cli.clone());
            app.model.running = true;
            let _ = app.update_automation_hub(Msg::SelectSubTab(SubTab::FolderWatch));
            assert_eq!(app.hub.subtab, SubTab::FolderWatch);
        });
    }
}
