use iced::Element;
use iced::widget::{button, checkbox, column, pick_list, row, text, text_input};
use serde::{Deserialize, Serialize};

pub const MIN_COUNTDOWN_SECS: u16 = 5;
pub const MAX_COUNTDOWN_SECS: u16 = 600;
pub const DEFAULT_COUNTDOWN_SECS: u16 = 60;
const TRIGGERS: [TriggerChoice; 6] = [
    TriggerChoice::FileCompleted,
    TriggerChoice::PackageCompleted,
    TriggerChoice::TransferFailed,
    TriggerChoice::LowDiskSpace,
    TriggerChoice::AllWorkDone,
    TriggerChoice::MediaReady,
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerChoice {
    #[default]
    FileCompleted,
    PackageCompleted,
    TransferFailed,
    LowDiskSpace,
    AllWorkDone,
    MediaReady,
}

impl TriggerChoice {
    #[must_use]
    pub const fn cli_name(self) -> &'static str {
        match self {
            Self::FileCompleted => "file_completed",
            Self::PackageCompleted => "package_completed",
            Self::TransferFailed => "transfer_failed",
            Self::LowDiskSpace => "low_disk_space",
            Self::AllWorkDone => "all_work_done",
            Self::MediaReady => "media_ready",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::FileCompleted => "File completed",
            Self::PackageCompleted => "Package completed",
            Self::TransferFailed => "Transfer failed",
            Self::LowDiskSpace => "Low disk space",
            Self::AllWorkDone => "All work done",
            Self::MediaReady => "Media ready",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerChoice {
    #[default]
    Standby,
    Shutdown,
    Hibernate,
    Logoff,
    CloseApp,
}

impl PowerChoice {
    #[must_use]
    pub const fn cli_name(self) -> &'static str {
        match self {
            Self::Standby => "standby",
            Self::Shutdown => "shutdown",
            Self::Hibernate => "hibernate",
            Self::Logoff => "logoff",
            Self::CloseApp => "close_app",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ActionDraft {
    Notify {
        title: String,
        body: String,
    },
    MoveApproved {
        alias: String,
        subpath: String,
    },
    PauseQueue {
        reason: String,
    },
    ExtractArchive {
        delete_archive: bool,
    },
    ConvertPreset {
        preset: String,
    },
    Power {
        mode: PowerChoice,
        countdown_secs: u16,
    },
}

impl ActionDraft {
    pub fn to_cli_spec(&self) -> Result<String, String> {
        match self {
            Self::Notify { title, body } => {
                if title.trim().is_empty() || body.trim().is_empty() {
                    return Err(String::from("Notification title and body are required"));
                }
                Ok(format!("notify:{title}:{body}"))
            }
            Self::MoveApproved { alias, subpath } => {
                if alias.trim().is_empty() {
                    return Err(String::from("Approved destination alias is required"));
                }
                if subpath.contains("..") || subpath.starts_with('/') || subpath.contains('\\') {
                    return Err(String::from(
                        "Subpath must be relative without path traversal",
                    ));
                }
                if subpath.trim().is_empty() {
                    Ok(format!("move:{alias}"))
                } else {
                    Ok(format!("move:{alias}:{subpath}"))
                }
            }
            Self::PauseQueue { reason } => {
                if reason.trim().is_empty() {
                    return Err(String::from("Pause reason is required"));
                }
                Ok(format!("pause:{reason}"))
            }
            Self::ExtractArchive { delete_archive } => {
                if *delete_archive {
                    Ok(String::from("extract:fail:delete"))
                } else {
                    Ok(String::from("extract:fail"))
                }
            }
            Self::ConvertPreset { preset } => {
                if matches!(preset.as_str(), "mp3" | "opus" | "mp4" | "mkv" | "aac") {
                    Ok(format!("convert:{preset}"))
                } else {
                    Err(String::from(
                        "Conversion preset must be one of mp3, opus, mp4, mkv, aac",
                    ))
                }
            }
            Self::Power {
                mode,
                countdown_secs,
            } => {
                if !(MIN_COUNTDOWN_SECS..=MAX_COUNTDOWN_SECS).contains(countdown_secs) {
                    return Err(format!(
                        "Countdown must be between {MIN_COUNTDOWN_SECS} and {MAX_COUNTDOWN_SECS}s"
                    ));
                }
                Ok(format!("power:{}:{countdown_secs}", mode.cli_name()))
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleRow {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub trigger: TriggerChoice,
    pub summary: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountdownBanner {
    pub mode: PowerChoice,
    pub remaining_secs: u16,
    pub cancelled: bool,
}

#[derive(Clone, Debug)]
pub enum AutomationMessage {
    IdChanged(String),
    NameChanged(String),
    FilenameFilterChanged(String),
    TriggerSelected(TriggerChoice),
    EnabledToggled(bool),
    SaveDraft,
    ToggleRule { id: String, enabled: bool },
    DeleteRule(String),
    DryRunSelected(String),
    PowerConsentChanged(bool),
    PowerCountdownChanged(String),
    CancelPowerCountdown,
    ActionKindSelected(ActionKind),
    ActionParam(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionKind {
    Notify,
    MoveApproved,
    PauseQueue,
    ExtractArchive,
    ConvertPreset,
    Standby,
    Hibernate,
    Shutdown,
}

impl ActionKind {
    pub const ALL: [Self; 8] = [
        Self::Notify,
        Self::MoveApproved,
        Self::PauseQueue,
        Self::ExtractArchive,
        Self::ConvertPreset,
        Self::Standby,
        Self::Hibernate,
        Self::Shutdown,
    ];

    fn draft(self, param: &str, countdown: u16) -> ActionDraft {
        let power = |mode| ActionDraft::Power {
            mode,
            countdown_secs: countdown,
        };
        match self {
            Self::Notify => ActionDraft::Notify {
                title: String::from("Download complete"),
                body: if param.trim().is_empty() {
                    String::from("Rule matched")
                } else {
                    param.to_owned()
                },
            },
            Self::MoveApproved => ActionDraft::MoveApproved {
                alias: param.to_owned(),
                subpath: String::new(),
            },
            Self::PauseQueue => ActionDraft::PauseQueue {
                reason: param.to_owned(),
            },
            Self::ExtractArchive => ActionDraft::ExtractArchive {
                delete_archive: false,
            },
            Self::ConvertPreset => ActionDraft::ConvertPreset {
                preset: param.to_owned(),
            },
            Self::Standby => power(PowerChoice::Standby),
            Self::Hibernate => power(PowerChoice::Hibernate),
            Self::Shutdown => power(PowerChoice::Shutdown),
        }
    }

    const fn of(draft: &ActionDraft) -> Self {
        match draft {
            ActionDraft::Notify { .. } => Self::Notify,
            ActionDraft::MoveApproved { .. } => Self::MoveApproved,
            ActionDraft::PauseQueue { .. } => Self::PauseQueue,
            ActionDraft::ExtractArchive { .. } => Self::ExtractArchive,
            ActionDraft::ConvertPreset { .. } => Self::ConvertPreset,
            ActionDraft::Power {
                mode: PowerChoice::Hibernate,
                ..
            } => Self::Hibernate,
            ActionDraft::Power {
                mode: PowerChoice::Shutdown,
                ..
            } => Self::Shutdown,
            ActionDraft::Power { .. } => Self::Standby,
        }
    }
}

impl std::fmt::Display for ActionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Notify => "Notify",
            Self::MoveApproved => "Move to approved folder",
            Self::PauseQueue => "Pause queue",
            Self::ExtractArchive => "Extract archive",
            Self::ConvertPreset => "Convert media (preset)",
            Self::Standby => "Standby (needs consent)",
            Self::Hibernate => "Hibernate (needs consent)",
            Self::Shutdown => "Shutdown (needs consent)",
        })
    }
}

impl std::fmt::Display for TriggerChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Clone, Debug)]
pub struct AutomationEditorState {
    pub rules: Vec<RuleRow>,
    pub draft_id: String,
    pub draft_name: String,
    pub draft_filename: String,
    pub draft_trigger: TriggerChoice,
    pub draft_enabled: bool,
    pub draft_action: ActionDraft,
    pub draft_param: String,
    pub power_consent_enabled: bool,
    pub power_countdown_input: String,
    pub active_countdown: Option<CountdownBanner>,
    pub status_message: Option<String>,
    pub validation_error: Option<String>,
}

impl Default for AutomationEditorState {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            draft_id: String::new(),
            draft_name: String::new(),
            draft_filename: String::new(),
            draft_trigger: TriggerChoice::FileCompleted,
            draft_enabled: false,
            draft_action: ActionDraft::Notify {
                title: String::from("Download complete"),
                body: String::from("Rule matched"),
            },
            draft_param: String::new(),
            power_consent_enabled: false,
            power_countdown_input: DEFAULT_COUNTDOWN_SECS.to_string(),
            active_countdown: None,
            status_message: None,
            validation_error: None,
        }
    }
}

impl AutomationEditorState {
    pub fn build_create_cli_args(&self) -> Result<Vec<String>, String> {
        if self.draft_id.trim().is_empty() {
            return Err(String::from("Rule ID is required"));
        }
        if self.draft_name.trim().is_empty() {
            return Err(String::from("Rule name is required"));
        }
        let action_spec = self.draft_action.to_cli_spec()?;
        let mut args = vec![
            String::from("rules"),
            String::from("create"),
            String::from("--id"),
            self.draft_id.trim().to_owned(),
            String::from("--name"),
            self.draft_name.trim().to_owned(),
            String::from("--trigger"),
            self.draft_trigger.cli_name().to_owned(),
            String::from("--action"),
            action_spec,
        ];
        if !self.draft_filename.trim().is_empty() {
            args.push(String::from("--filename"));
            args.push(self.draft_filename.trim().to_owned());
        }
        if self.draft_enabled {
            args.push(String::from("--enabled"));
        }
        Ok(args)
    }

    pub fn build_power_consent_cli_args(&self, mode: PowerChoice) -> Result<Vec<String>, String> {
        if !self.power_consent_enabled {
            return Ok(vec![
                String::from("rules"),
                String::from("power-consent"),
                String::from("revoke"),
            ]);
        }
        let secs = self
            .power_countdown_input
            .trim()
            .parse::<u16>()
            .map_err(|_| String::from("Countdown must be an integer in 5..=600"))?;
        if !(MIN_COUNTDOWN_SECS..=MAX_COUNTDOWN_SECS).contains(&secs) {
            return Err(format!(
                "Countdown must be in {MIN_COUNTDOWN_SECS}..={MAX_COUNTDOWN_SECS} seconds"
            ));
        }
        Ok(vec![
            String::from("rules"),
            String::from("power-consent"),
            String::from("grant"),
            String::from("--mode"),
            mode.cli_name().to_owned(),
            String::from("--countdown"),
            secs.to_string(),
            String::from("--note"),
            String::from("explicit desktop consent"),
        ])
    }

    #[cfg(test)]
    pub fn start_countdown(&mut self, mode: PowerChoice, seconds: u16) {
        self.active_countdown = Some(CountdownBanner {
            mode,
            remaining_secs: seconds.clamp(MIN_COUNTDOWN_SECS, MAX_COUNTDOWN_SECS),
            cancelled: false,
        });
    }

    #[cfg(test)]
    pub fn tick_countdown(&mut self) -> bool {
        let Some(banner) = &mut self.active_countdown else {
            return false;
        };
        if banner.cancelled {
            return false;
        }
        banner.remaining_secs = banner.remaining_secs.saturating_sub(1);
        banner.remaining_secs == 0
    }

    pub fn update(&mut self, message: AutomationMessage) {
        match message {
            AutomationMessage::IdChanged(id) => self.draft_id = id,
            AutomationMessage::NameChanged(name) => self.draft_name = name,
            AutomationMessage::FilenameFilterChanged(filter) => self.draft_filename = filter,
            AutomationMessage::TriggerSelected(trigger) => self.draft_trigger = trigger,
            AutomationMessage::EnabledToggled(enabled) => self.draft_enabled = enabled,
            AutomationMessage::SaveDraft => match self.build_create_cli_args() {
                Ok(_) => {
                    let row = RuleRow {
                        id: self.draft_id.trim().to_owned(),
                        name: self.draft_name.trim().to_owned(),
                        enabled: self.draft_enabled,
                        trigger: self.draft_trigger,
                        summary: self.draft_trigger.label().to_owned(),
                    };
                    self.rules.retain(|r| r.id != row.id);
                    self.rules.push(row);
                    self.validation_error = None;
                    self.status_message = Some(String::from("Saved rule draft"));
                }
                Err(err) => {
                    self.validation_error = Some(err);
                }
            },
            AutomationMessage::ToggleRule { id, enabled } => {
                if let Some(rule) = self.rules.iter_mut().find(|r| r.id == id) {
                    rule.enabled = enabled;
                }
            }
            AutomationMessage::DeleteRule(id) => {
                self.rules.retain(|r| r.id != id);
            }
            AutomationMessage::DryRunSelected(id) => {
                self.status_message = Some(format!("Prepared dry-run for rule {id}"));
            }
            AutomationMessage::PowerConsentChanged(enabled) => {
                self.power_consent_enabled = enabled;
                if !enabled {
                    self.active_countdown = None;
                }
            }
            AutomationMessage::PowerCountdownChanged(val) => {
                self.power_countdown_input = val;
            }
            AutomationMessage::ActionKindSelected(kind) => {
                let countdown = self
                    .power_countdown_input
                    .trim()
                    .parse()
                    .unwrap_or(DEFAULT_COUNTDOWN_SECS);
                self.draft_action = kind.draft(&self.draft_param, countdown);
            }
            AutomationMessage::ActionParam(param) => {
                let countdown = self
                    .power_countdown_input
                    .trim()
                    .parse()
                    .unwrap_or(DEFAULT_COUNTDOWN_SECS);
                self.draft_action = ActionKind::of(&self.draft_action).draft(&param, countdown);
                self.draft_param = param;
            }
            AutomationMessage::CancelPowerCountdown => {
                if let Some(banner) = &mut self.active_countdown {
                    banner.cancelled = true;
                }
                self.status_message = Some(String::from("Cancelled pending power action"));
            }
        }
    }

    #[must_use]
    pub fn view(&self) -> Element<'_, AutomationMessage> {
        let mut content = column![
            text("Event Automation Rules (Safe Declarative)"),
            row![
                text_input("Rule ID", &self.draft_id).on_input(AutomationMessage::IdChanged),
                text_input("Rule Name", &self.draft_name).on_input(AutomationMessage::NameChanged),
                text_input("Filename wildcard (optional)", &self.draft_filename)
                    .on_input(AutomationMessage::FilenameFilterChanged),
            ]
            .spacing(8),
            row![
                pick_list(
                    &TRIGGERS[..],
                    Some(self.draft_trigger),
                    AutomationMessage::TriggerSelected
                ),
                pick_list(
                    &ActionKind::ALL[..],
                    Some(ActionKind::of(&self.draft_action)),
                    AutomationMessage::ActionKindSelected
                ),
                text_input(
                    "Action detail (message, folder alias, reason or preset)",
                    &self.draft_param
                )
                .on_input(AutomationMessage::ActionParam),
            ]
            .spacing(8),
            row![
                checkbox(self.draft_enabled)
                    .label("Enabled (opt-in)")
                    .on_toggle(AutomationMessage::EnabledToggled),
                button("Save Rule").on_press(AutomationMessage::SaveDraft),
            ]
            .spacing(12),
            row![
                checkbox(self.power_consent_enabled)
                    .label("Explicit consent for verified-success power actions (off by default)")
                    .on_toggle(AutomationMessage::PowerConsentChanged),
                text_input("Countdown (5-600s)", &self.power_countdown_input)
                    .on_input(AutomationMessage::PowerCountdownChanged),
            ]
            .spacing(12),
        ]
        .spacing(10);

        if let Some(err) = &self.validation_error {
            content = content.push(text(format!("Validation error: {err}")));
        }
        if let Some(status) = &self.status_message {
            content = content.push(text(status.as_str()));
        }
        if let Some(banner) = &self.active_countdown
            && !banner.cancelled
        {
            content = content.push(
                row![
                    text(format!(
                        "Pending power action {:?} in {}s",
                        banner.mode, banner.remaining_secs
                    )),
                    button("Cancel Power Action").on_press(AutomationMessage::CancelPowerCountdown),
                ]
                .spacing(12),
            );
        }
        for rule in &self.rules {
            let id_toggle = rule.id.clone();
            let id_dry = rule.id.clone();
            let id_del = rule.id.clone();
            content = content.push(
                row![
                    checkbox(rule.enabled).on_toggle(move |val| AutomationMessage::ToggleRule {
                        id: id_toggle.clone(),
                        enabled: val,
                    }),
                    text(format!("{} — {} ({})", rule.id, rule.name, rule.summary)),
                    button("Dry-run").on_press(AutomationMessage::DryRunSelected(id_dry)),
                    button("Remove").on_press(AutomationMessage::DeleteRule(id_del)),
                ]
                .spacing(8),
            );
        }
        content.into()
    }
}

#[derive(Clone, Debug)]
pub enum Msg {
    Edit(AutomationMessage),
    Done(Result<String, crate::cli::Error>),
    Loaded(Result<String, crate::cli::Error>),
}

impl TriggerChoice {
    fn from_debug(raw: &str) -> Option<Self> {
        [
            Self::FileCompleted,
            Self::PackageCompleted,
            Self::TransferFailed,
            Self::LowDiskSpace,
            Self::AllWorkDone,
            Self::MediaReady,
        ]
        .into_iter()
        .find(|choice| format!("{choice:?}") == raw)
    }
}

pub fn parse_rules(listing: &str) -> Vec<RuleRow> {
    listing
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("rule ")?;
            let (id, rest) = rest.split_once(' ')?;
            let (state, rest) = rest.split_once(' ')?;
            let (trigger, rest) = rest.split_once(' ')?;
            let trigger = TriggerChoice::from_debug(trigger)?;
            let name = rest.split_once(" name=").map_or("", |(_, n)| n);
            Some(RuleRow {
                id: id.to_owned(),
                name: name.to_owned(),
                enabled: state == "enabled",
                trigger,
                summary: trigger.label().to_owned(),
            })
        })
        .collect()
}

impl AutomationEditorState {
    pub fn cli_args(&self, message: &AutomationMessage) -> Option<Vec<String>> {
        let rules =
            |verb: &str, id: &str| Some(vec!["rules".to_owned(), verb.to_owned(), id.to_owned()]);
        match message {
            AutomationMessage::SaveDraft => self.build_create_cli_args().ok(),
            AutomationMessage::ToggleRule { id, enabled } => {
                rules(if *enabled { "enable" } else { "disable" }, id)
            }
            AutomationMessage::DeleteRule(id) => rules("remove", id),
            AutomationMessage::PowerConsentChanged(false) => self
                .build_power_consent_cli_args(PowerChoice::Standby)
                .ok()
                .map(|_| {
                    vec![
                        "rules".to_owned(),
                        "power-consent".to_owned(),
                        "revoke".to_owned(),
                    ]
                }),
            AutomationMessage::PowerConsentChanged(true) => match self.draft_action {
                ActionDraft::Power { mode, .. } => {
                    let mut granted = self.clone();
                    granted.power_consent_enabled = true;
                    granted.build_power_consent_cli_args(mode).ok()
                }
                _ => None,
            },
            _ => None,
        }
    }
}

impl crate::App {
    pub fn load_automation(&self) -> iced::Task<crate::Message> {
        let cli = self.cli.clone();
        iced::Task::perform(
            async move { cli.rules(&["rules".to_owned(), "list".to_owned()]).await },
            |r| crate::Message::Automation(Msg::Loaded(r)),
        )
    }

    pub fn update_automation(&mut self, msg: Msg) -> iced::Task<crate::Message> {
        match msg {
            Msg::Edit(message) => {
                let args = self.automation.cli_args(&message);
                self.automation.update(message);
                if let Some(args) = args {
                    let cli = self.cli.clone();
                    return iced::Task::perform(async move { cli.rules(&args).await }, |r| {
                        crate::Message::Automation(Msg::Done(r))
                    });
                }
            }
            Msg::Done(result) => {
                self.automation.status_message = Some(match result {
                    Ok(out) => out.trim().to_owned(),
                    Err(error) => error.to_string(),
                });
                return self.load_automation();
            }
            Msg::Loaded(Ok(listing)) => self.automation.rules = parse_rules(&listing),
            Msg::Loaded(Err(error)) => self.automation.validation_error = Some(error.to_string()),
        }
        iced::Task::none()
    }

    pub fn automation_panel(&self) -> Element<'_, crate::Message> {
        self.automation
            .view()
            .map(|m| crate::Message::Automation(Msg::Edit(m)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_validation_and_cli_args_reject_unsafe_inputs() {
        let mut state = AutomationEditorState {
            draft_id: String::from("move-1"),
            draft_name: String::from("Move safely"),
            draft_action: ActionDraft::MoveApproved {
                alias: String::from("vault"),
                subpath: String::from("../escape"),
            },
            ..AutomationEditorState::default()
        };
        assert!(state.build_create_cli_args().is_err());

        state.draft_action = ActionDraft::MoveApproved {
            alias: String::from("vault"),
            subpath: String::from("sorted"),
        };
        let args = state.build_create_cli_args();
        assert!(args.is_ok());
    }

    #[test]
    fn power_consent_defaults_off_and_countdown_is_cancellable() {
        let mut state = AutomationEditorState::default();
        assert!(!state.power_consent_enabled);
        assert_eq!(
            state.build_power_consent_cli_args(PowerChoice::Standby),
            Ok(vec![
                String::from("rules"),
                String::from("power-consent"),
                String::from("revoke"),
            ])
        );

        state.update(AutomationMessage::PowerConsentChanged(true));
        state.update(AutomationMessage::PowerCountdownChanged(String::from("15")));
        assert!(
            state
                .build_power_consent_cli_args(PowerChoice::Standby)
                .is_ok()
        );

        state.start_countdown(PowerChoice::Standby, 5);
        assert!(!state.tick_countdown());
        state.update(AutomationMessage::CancelPowerCountdown);
        assert!(!state.tick_countdown());
        assert!(state.active_countdown.as_ref().is_some_and(|b| b.cancelled));
    }
}
