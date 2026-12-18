use serde::Deserialize;
use std::fmt;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubTab {
    #[default]
    Scheduler,
    FolderWatch,
    EventRules,
    History,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HistoryFilter {
    #[default]
    All,
    Scheduler,
    FolderWatch,
    EventRules,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TriggerKind {
    #[default]
    Daily,
    Weekly,
    Interval,
    Once,
    Startup,
}

impl TriggerKind {
    pub const ALL: [Self; 5] = [
        Self::Daily,
        Self::Weekly,
        Self::Interval,
        Self::Once,
        Self::Startup,
    ];

    pub const fn cli_name(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Interval => "interval",
            Self::Once => "once",
            Self::Startup => "startup",
        }
    }
}

impl fmt::Display for TriggerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Interval => "Interval",
            Self::Once => "Once",
            Self::Startup => "On startup",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum MissedPolicyChoice {
    #[default]
    Skip,
    RunOnce,
}

impl MissedPolicyChoice {
    pub const ALL: [Self; 2] = [Self::Skip, Self::RunOnce];
}

impl fmt::Display for MissedPolicyChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Skip => "Skip missed",
            Self::RunOnce => "Run once if missed",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScheduleActionKind {
    #[default]
    StartQueue,
    PauseQueue,
    ResumeQueue,
    StopQueue,
    SetSpeedLimit,
    ApplySpeedProfile,
    Notify,
}

impl ScheduleActionKind {
    pub const ALL: [Self; 7] = [
        Self::StartQueue,
        Self::PauseQueue,
        Self::ResumeQueue,
        Self::StopQueue,
        Self::SetSpeedLimit,
        Self::ApplySpeedProfile,
        Self::Notify,
    ];
}

impl fmt::Display for ScheduleActionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::StartQueue => "Start queue",
            Self::PauseQueue => "Pause queue",
            Self::ResumeQueue => "Resume queue",
            Self::StopQueue => "Stop queue",
            Self::SetSpeedLimit => "Set speed limit",
            Self::ApplySpeedProfile => "Apply speed profile",
            Self::Notify => "Record notification",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WatchModeChoice {
    #[default]
    LinkGrabber,
    DirectQueue,
}

impl WatchModeChoice {
    pub const ALL: [Self; 2] = [Self::LinkGrabber, Self::DirectQueue];

    pub const fn cli_name(self) -> &'static str {
        match self {
            Self::LinkGrabber => "linkgrabber",
            Self::DirectQueue => "direct-queue",
        }
    }
}

impl fmt::Display for WatchModeChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LinkGrabber => "Stage in LinkGrabber (confirm first)",
            Self::DirectQueue => "Direct queue (legacy auto-queue)",
        })
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ScheduleItem {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub trigger: serde_json::Value,
    pub timezone: String,
    pub missed: serde_json::Value,
    pub action: serde_json::Value,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
}

impl ScheduleItem {
    #[must_use]
    pub fn trigger_summary(&self) -> String {
        match self.trigger.get("kind").and_then(serde_json::Value::as_str) {
            Some("daily") => {
                let h = self
                    .trigger
                    .get("hour")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let m = self
                    .trigger
                    .get("minute")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                format!("Daily {h:02}:{m:02}")
            }
            Some("weekly") => {
                let h = self
                    .trigger
                    .get("hour")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let m = self
                    .trigger
                    .get("minute")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                let days = self
                    .trigger
                    .get("days")
                    .and_then(serde_json::Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(serde_json::Value::as_str)
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                format!("Weekly ({days}) {h:02}:{m:02}")
            }
            Some("interval") => {
                let secs = self
                    .trigger
                    .get("every_secs")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                format!("Every {secs}s")
            }
            Some("once") => {
                let at = self
                    .trigger
                    .get("at_utc")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("-");
                format!("Once at {at}")
            }
            Some("startup") => "On daemon startup".to_owned(),
            _ => "Schedule".to_owned(),
        }
    }

    #[must_use]
    pub fn missed_summary(&self) -> String {
        match self.missed.get("kind").and_then(serde_json::Value::as_str) {
            Some("run_once_if_missed") => {
                if let Some(secs) = self
                    .missed
                    .get("max_delay_secs")
                    .and_then(serde_json::Value::as_u64)
                {
                    format!("Run once (max {secs}s delay)")
                } else {
                    "Run once if missed".to_owned()
                }
            }
            _ => "Skip missed".to_owned(),
        }
    }

    #[must_use]
    pub fn action_summary(&self) -> String {
        match self.action.get("kind").and_then(serde_json::Value::as_str) {
            Some("start_queue") => "Start queue".to_owned(),
            Some("pause_queue") => "Pause queue".to_owned(),
            Some("resume_queue") => "Resume queue".to_owned(),
            Some("stop_queue") => "Stop queue".to_owned(),
            Some("set_speed_limit") => {
                let bps = self
                    .action
                    .get("bytes_per_second")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                format!("Speed limit {bps} B/s")
            }
            Some("apply_speed_profile") => {
                let name = self
                    .action
                    .get("profile_name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("-");
                format!("Speed profile: {name}")
            }
            Some("set_package_state") => {
                let pkg = self
                    .action
                    .get("package")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("-");
                let on = self
                    .action
                    .get("enabled")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                format!("Package {pkg} enabled={on}")
            }
            Some("set_concurrency") => "Update concurrency".to_owned(),
            Some("notify") => {
                let title = self
                    .action
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("-");
                format!("Notify: {title}")
            }
            _ => "Action".to_owned(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct WatchRootItem {
    pub id: u64,
    pub path: String,
    pub enabled: bool,
    pub processed_dir: Option<String>,
    pub destination_dir: Option<String>,
    pub import_mode: String,
    pub stability_secs: u64,
}

impl WatchRootItem {
    #[must_use]
    pub fn is_direct_queue(&self) -> bool {
        self.import_mode == "direct_queue"
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct ScheduleRunItem {
    pub id: u64,
    pub schedule_id: u64,
    pub slot_key: String,
    pub executed_at: String,
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NotificationItem {
    pub id: u64,
    pub schedule_id: u64,
    pub created_at: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct WatchImportItem {
    pub id: u64,
    pub root_id: u64,
    pub source_path: String,
    pub status: String,
    pub imported_count: usize,
    pub skipped_duplicates: usize,
    pub unsupported: Vec<serde_json::Value>,
    pub diagnostics: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RuleAuditItem {
    pub timestamp_unix_secs: u64,
    pub rule_id: String,
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct ScheduleDraft {
    pub name: String,
    pub trigger: TriggerKind,
    pub time_or_param: String,
    pub days: String,
    pub timezone: String,
    pub missed: MissedPolicyChoice,
    pub max_delay: String,
    pub action: ScheduleActionKind,
    pub action_param: String,
    pub action_message: String,
}

impl Default for ScheduleDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            trigger: TriggerKind::Daily,
            time_or_param: "23:00".to_owned(),
            days: "mon,tue,wed,thu,fri".to_owned(),
            timezone: "UTC".to_owned(),
            missed: MissedPolicyChoice::Skip,
            max_delay: "1800".to_owned(),
            action: ScheduleActionKind::StartQueue,
            action_param: String::new(),
            action_message: String::new(),
        }
    }
}

impl ScheduleDraft {
    pub fn to_cli_args(&self) -> Result<Vec<String>, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Schedule name is required".to_owned());
        }
        let tz = self.timezone.trim();
        if tz.is_empty() {
            return Err("IANA timezone is required (e.g. UTC or America/New_York)".to_owned());
        }
        let mut args = vec![
            "schedule".to_owned(),
            "add".to_owned(),
            "--name".to_owned(),
            name.to_owned(),
            "--trigger".to_owned(),
            self.trigger.cli_name().to_owned(),
            "--tz".to_owned(),
            tz.to_owned(),
        ];
        match self.trigger {
            TriggerKind::Daily => {
                args.push("--time".to_owned());
                args.push(self.time_or_param.trim().to_owned());
            }
            TriggerKind::Weekly => {
                args.push("--time".to_owned());
                args.push(self.time_or_param.trim().to_owned());
                args.push("--days".to_owned());
                args.push(self.days.trim().to_owned());
            }
            TriggerKind::Interval => {
                args.push("--every-secs".to_owned());
                args.push(self.time_or_param.trim().to_owned());
            }
            TriggerKind::Once => {
                args.push("--at".to_owned());
                args.push(self.time_or_param.trim().to_owned());
            }
            TriggerKind::Startup => {}
        }
        match self.missed {
            MissedPolicyChoice::Skip => {
                args.push("--missed".to_owned());
                args.push("skip".to_owned());
            }
            MissedPolicyChoice::RunOnce => {
                args.push("--missed".to_owned());
                args.push("run-once".to_owned());
                let max = self.max_delay.trim();
                if !max.is_empty() {
                    args.push("--max-delay".to_owned());
                    args.push(max.to_owned());
                }
            }
        }
        append_action_args(&mut args, self)?;
        Ok(args)
    }
}

fn append_action_args(args: &mut Vec<String>, draft: &ScheduleDraft) -> Result<(), String> {
    match draft.action {
        ScheduleActionKind::StartQueue => {
            args.extend(["--action".to_owned(), "start".to_owned()]);
        }
        ScheduleActionKind::PauseQueue => {
            args.extend(["--action".to_owned(), "pause".to_owned()]);
        }
        ScheduleActionKind::ResumeQueue => {
            args.extend(["--action".to_owned(), "resume".to_owned()]);
        }
        ScheduleActionKind::StopQueue => {
            args.extend(["--action".to_owned(), "stop".to_owned()]);
        }
        ScheduleActionKind::SetSpeedLimit => {
            let rate = draft.action_param.trim();
            if rate.is_empty() {
                return Err("Speed limit rate is required (e.g. 512K or 2M)".to_owned());
            }
            args.extend([
                "--action".to_owned(),
                "limit".to_owned(),
                "--rate".to_owned(),
                rate.to_owned(),
            ]);
        }
        ScheduleActionKind::ApplySpeedProfile => {
            let profile = draft.action_param.trim();
            if profile.is_empty() {
                return Err("Speed profile name is required".to_owned());
            }
            args.extend([
                "--action".to_owned(),
                "profile".to_owned(),
                "--profile".to_owned(),
                profile.to_owned(),
            ]);
        }
        ScheduleActionKind::Notify => {
            let title = draft.action_param.trim();
            if title.is_empty() {
                return Err("Notification title is required".to_owned());
            }
            args.extend([
                "--action".to_owned(),
                "notify".to_owned(),
                "--title".to_owned(),
                title.to_owned(),
                "--message".to_owned(),
                draft.action_message.trim().to_owned(),
            ]);
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct WatchDraft {
    pub path: String,
    pub destination: String,
    pub processed: String,
    pub stability_secs: String,
    pub mode: WatchModeChoice,
}

impl Default for WatchDraft {
    fn default() -> Self {
        Self {
            path: String::new(),
            destination: String::new(),
            processed: String::new(),
            stability_secs: "2".to_owned(),
            mode: WatchModeChoice::LinkGrabber,
        }
    }
}

impl WatchDraft {
    pub fn to_cli_args(&self) -> Result<Vec<String>, String> {
        let dir = self.path.trim();
        if dir.is_empty() {
            return Err("Watch directory path is required".to_owned());
        }
        let mut args = vec![
            "watch".to_owned(),
            "add".to_owned(),
            dir.to_owned(),
            "--mode".to_owned(),
            self.mode.cli_name().to_owned(),
        ];
        let dest = self.destination.trim();
        if !dest.is_empty() {
            args.push("--destination".to_owned());
            args.push(dest.to_owned());
        }
        let proc_dir = self.processed.trim();
        if !proc_dir.is_empty() {
            args.push("--processed".to_owned());
            args.push(proc_dir.to_owned());
        }
        let stab = self.stability_secs.trim();
        if !stab.is_empty() {
            args.push("--stability".to_owned());
            args.push(stab.to_owned());
        }
        Ok(args)
    }
}
