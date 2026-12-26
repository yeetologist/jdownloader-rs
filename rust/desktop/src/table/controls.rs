use crate::model::Job;
use iced::{
    Element,
    widget::{button, column, container, row, text},
};
use reqwest::Url;
use std::path::{Component, Path, PathBuf};

pub const DEFAULT_PAUSE_SPEED: u64 = 10_240;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
#[repr(i32)]
pub enum PriorityLevel {
    Lowest = -3,
    Lower = -2,
    Low = -1,
    #[default]
    Default = 0,
    High = 1,
    Higher = 2,
    Highest = 3,
}

impl PriorityLevel {
    pub const ALL: [Self; 7] = [
        Self::Highest,
        Self::Higher,
        Self::High,
        Self::Default,
        Self::Low,
        Self::Lower,
        Self::Lowest,
    ];

    #[must_use]
    pub const fn from_signed(value: i32) -> Self {
        match value {
            ..=-3 => Self::Lowest,
            -2 => Self::Lower,
            -1 => Self::Low,
            0 => Self::Default,
            1 => Self::High,
            2 => Self::Higher,
            3.. => Self::Highest,
        }
    }

    #[must_use]
    pub const fn as_signed(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Highest => "Highest (+3)",
            Self::Higher => "Higher (+2)",
            Self::High => "High (+1)",
            Self::Default => "Default (0)",
            Self::Low => "Low (-1)",
            Self::Lower => "Lower (-2)",
            Self::Lowest => "Lowest (-3)",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeBadge {
    WaitingSlot,
    WaitingHost,
    Checking,
    Running,
    RetryWait,
    Paused,
    Processing,
    Verifying,
    Completed,
    Failed,
    Cancelled,
    Disabled,
    Skipped,
}

impl RuntimeBadge {
    #[must_use]
    pub fn from_state(state: &str) -> Self {
        match state {
            "WaitingHost" => Self::WaitingHost,
            "Checking" => Self::Checking,
            "Running" => Self::Running,
            "RetryWait" => Self::RetryWait,
            "Paused" => Self::Paused,
            "Processing" => Self::Processing,
            "Verifying" => Self::Verifying,
            "Completed" => Self::Completed,
            "Failed" => Self::Failed,
            "Cancelled" => Self::Cancelled,
            "Disabled" => Self::Disabled,
            "Skipped" => Self::Skipped,
            _ => Self::WaitingSlot,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::WaitingSlot => "Waiting (slot)",
            Self::WaitingHost => "Waiting (host)",
            Self::Checking => "Checking",
            Self::Running => "Running",
            Self::RetryWait => "Retry wait",
            Self::Paused => "Paused",
            Self::Processing => "Processing",
            Self::Verifying => "Verifying",
            Self::Completed => "Completed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
            Self::Disabled => "Disabled",
            Self::Skipped => "Skipped",
        }
    }

    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Running | Self::Processing | Self::Verifying
        )
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum StopMarkBadge {
    #[default]
    None,
    Hidden,
    Job(u64),
    Package(String),
}

impl StopMarkBadge {
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::None => "Off".to_owned(),
            Self::Hidden => "Hidden".to_owned(),
            Self::Job(id) => format!("Job #{id}"),
            Self::Package(name) => format!("Pkg:{name}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionKind {
    Single,
    Multiple,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContextMenuTarget {
    pub status: RuntimeBadge,
    pub selection: SelectionKind,
    pub has_file: bool,
    pub has_url: bool,
    pub is_stop_mark: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContextAction {
    OpenFile,
    OpenFolder,
    CopySafeUrl,
    CopyPath,
    MoveUp,
    MoveDown,
    MoveTop,
    MoveBottom,
    MoveToPackage,
    MergePackages,
    SplitPackage,
    SetPriority(PriorityLevel),
    ForceStart,
    Pause,
    Resume,
    RetryFailed,
    Reset,
    Cancel,
    Forget,
    Delete,
    ToggleStopMark,
    Properties,
    Rename,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContextMenuItem {
    pub label: &'static str,
    pub action: ContextAction,
    pub enabled: bool,
}

#[must_use]
pub fn safe_url_for_copy(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let port = parsed.port().map_or_else(String::new, |p| format!(":{p}"));
    let path: String = parsed.path().chars().filter(|c| !c.is_control()).collect();
    Some(format!("{}://{host}{port}{path}", parsed.scheme()))
}

fn menu_item(label: &'static str, action: ContextAction, enabled: bool) -> ContextMenuItem {
    ContextMenuItem {
        label,
        action,
        enabled,
    }
}

#[must_use]
pub fn context_menu_entries(target: ContextMenuTarget) -> Vec<ContextMenuItem> {
    let active = target.status.is_active();
    let multi = target.selection == SelectionKind::Multiple;
    let can_retry = matches!(
        target.status,
        RuntimeBadge::Failed | RuntimeBadge::RetryWait
    );
    let can_force = !active
        && !matches!(
            target.status,
            RuntimeBadge::Completed | RuntimeBadge::Disabled
        );
    let can_pause = active
        || matches!(
            target.status,
            RuntimeBadge::WaitingSlot | RuntimeBadge::WaitingHost
        );
    let stop_label = if target.is_stop_mark {
        "Clear stop mark"
    } else {
        "Set stop mark"
    };
    let mut items = vec![
        menu_item(
            "Open file",
            ContextAction::OpenFile,
            target.has_file && !multi,
        ),
        menu_item("Open folder", ContextAction::OpenFolder, !multi),
        menu_item("Copy safe URL", ContextAction::CopySafeUrl, target.has_url),
        menu_item("Copy path", ContextAction::CopyPath, true),
        menu_item("Force start", ContextAction::ForceStart, can_force),
        menu_item("Pause", ContextAction::Pause, can_pause),
        menu_item(
            "Resume",
            ContextAction::Resume,
            target.status == RuntimeBadge::Paused,
        ),
        menu_item("Retry now", ContextAction::RetryFailed, can_retry),
        menu_item("Reset (confirm)", ContextAction::Reset, !active),
        menu_item(
            "Cancel",
            ContextAction::Cancel,
            !matches!(
                target.status,
                RuntimeBadge::Completed | RuntimeBadge::Cancelled
            ),
        ),
        menu_item("Forget (keep files)", ContextAction::Forget, !active),
        menu_item("Delete (confirm)", ContextAction::Delete, !active),
        menu_item("Move up", ContextAction::MoveUp, true),
        menu_item("Move down", ContextAction::MoveDown, true),
        menu_item("Move to top", ContextAction::MoveTop, true),
        menu_item("Move to bottom", ContextAction::MoveBottom, true),
        menu_item("Move to package", ContextAction::MoveToPackage, true),
        menu_item("Merge packages", ContextAction::MergePackages, multi),
        menu_item("Split package", ContextAction::SplitPackage, true),
        menu_item(stop_label, ContextAction::ToggleStopMark, !multi),
        menu_item("Rename (F2)", ContextAction::Rename, !active && !multi),
        menu_item("Properties", ContextAction::Properties, !multi),
    ];
    for level in PriorityLevel::ALL {
        items.push(menu_item(
            level.label(),
            ContextAction::SetPriority(level),
            true,
        ));
    }
    items
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PropertiesError {
    ActiveJobLocked,
    InvalidFileName,
    InvalidDestination,
    ConfirmationRequired,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PropertiesDraft {
    pub job_id: u64,
    pub package: String,
    pub file_name: String,
    pub destination_dir: PathBuf,
    pub priority: PriorityLevel,
    pub enabled: bool,
    pub status: RuntimeBadge,
    pub pending_reset_confirm: bool,
    pub pending_delete_confirm: bool,
}

impl PropertiesDraft {
    pub fn validate_save(&self) -> Result<(String, PathBuf), PropertiesError> {
        if self.status.is_active() {
            return Err(PropertiesError::ActiveJobLocked);
        }
        let name = self.file_name.trim();
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains(['/', '\\', '\0'])
            || name.len() > 255
        {
            return Err(PropertiesError::InvalidFileName);
        }
        if !self.destination_dir.is_absolute()
            || self
                .destination_dir
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err(PropertiesError::InvalidDestination);
        }
        Ok((name.to_owned(), self.destination_dir.clone()))
    }

    pub fn confirm_reset(&self) -> Result<(), PropertiesError> {
        if self.status.is_active() {
            return Err(PropertiesError::ActiveJobLocked);
        }
        if !self.pending_reset_confirm {
            return Err(PropertiesError::ConfirmationRequired);
        }
        Ok(())
    }

    pub fn confirm_delete(&self) -> Result<(), PropertiesError> {
        if self.status.is_active() {
            return Err(PropertiesError::ActiveJobLocked);
        }
        if !self.pending_delete_confirm {
            return Err(PropertiesError::ConfirmationRequired);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ToolbarMetrics {
    pub active_jobs: usize,
    pub active_connections: usize,
    pub waiting_slot: usize,
    pub waiting_host: usize,
    pub paused_jobs: usize,
    pub retry_wait: usize,
    pub failed: usize,
    pub completed: usize,
    pub current_bytes_per_sec: u64,
}

fn parse_bps(detail: &str) -> u64 {
    let Some(before) = detail.split(" B/s").next() else {
        return 0;
    };
    before
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()
        .and_then(|digits| digits.parse::<u64>().ok())
        .unwrap_or(0)
}

impl ToolbarMetrics {
    #[must_use]
    pub fn from_jobs<'a>(jobs: impl Iterator<Item = &'a Job>) -> Self {
        let mut metrics = Self::default();
        for job in jobs {
            let badge = RuntimeBadge::from_state(&job.state);
            match badge {
                RuntimeBadge::Running
                | RuntimeBadge::Checking
                | RuntimeBadge::Processing
                | RuntimeBadge::Verifying => {
                    metrics.active_jobs += 1;
                    metrics.active_connections += 1;
                    metrics.current_bytes_per_sec = metrics
                        .current_bytes_per_sec
                        .saturating_add(parse_bps(&job.detail));
                }
                RuntimeBadge::WaitingSlot => metrics.waiting_slot += 1,
                RuntimeBadge::WaitingHost => metrics.waiting_host += 1,
                RuntimeBadge::Paused => metrics.paused_jobs += 1,
                RuntimeBadge::RetryWait => metrics.retry_wait += 1,
                RuntimeBadge::Failed => metrics.failed += 1,
                RuntimeBadge::Completed => metrics.completed += 1,
                RuntimeBadge::Cancelled | RuntimeBadge::Disabled | RuntimeBadge::Skipped => (),
            }
        }
        metrics
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GlobalQueueMode {
    #[default]
    Stopped,
    Running,
    Paused,
    StoppingGraceful,
    StoppingSafe,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolbarState {
    pub mode: GlobalQueueMode,
    pub regular_limit: u64,
    pub regular_limit_enabled: bool,
    pub pause_speed: u64,
    pub stop_mark: StopMarkBadge,
}

impl Default for ToolbarState {
    fn default() -> Self {
        Self {
            mode: GlobalQueueMode::Stopped,
            regular_limit: 0,
            regular_limit_enabled: false,
            pause_speed: DEFAULT_PAUSE_SPEED,
            stop_mark: StopMarkBadge::None,
        }
    }
}

impl ToolbarState {
    pub fn apply(&mut self, event: &ToolbarEvent) {
        match event {
            ToolbarEvent::Start => self.mode = GlobalQueueMode::Running,
            ToolbarEvent::PauseToggle => {
                if self.mode == GlobalQueueMode::Paused {
                    self.mode = GlobalQueueMode::Running;
                } else if self.mode == GlobalQueueMode::Running {
                    self.mode = GlobalQueueMode::Paused;
                }
            }
            ToolbarEvent::GracefulStop => self.mode = GlobalQueueMode::StoppingGraceful,
            ToolbarEvent::SafeStop => self.mode = GlobalQueueMode::StoppingSafe,
            ToolbarEvent::ToggleStopMark => {
                self.stop_mark = match self.stop_mark {
                    StopMarkBadge::None => StopMarkBadge::Hidden,
                    StopMarkBadge::Hidden | StopMarkBadge::Job(_) | StopMarkBadge::Package(_) => {
                        StopMarkBadge::None
                    }
                };
            }
            ToolbarEvent::ToggleSpeedLimit => {
                self.regular_limit_enabled = !self.regular_limit_enabled;
            }
            ToolbarEvent::RetryFailed => (),
        }
    }

    #[must_use]
    pub const fn effective_limit(&self) -> u64 {
        match self.mode {
            GlobalQueueMode::Paused => self.pause_speed,
            GlobalQueueMode::Stopped
            | GlobalQueueMode::Running
            | GlobalQueueMode::StoppingGraceful
            | GlobalQueueMode::StoppingSafe => {
                if self.regular_limit_enabled {
                    self.regular_limit
                } else {
                    0
                }
            }
        }
    }

    #[must_use]
    pub fn measured_summary(&self, metrics: &ToolbarMetrics) -> String {
        let limit = match self.effective_limit() {
            0 => "Unlimited".to_owned(),
            bps => format!("{bps} B/s"),
        };
        let mode_label = match self.mode {
            GlobalQueueMode::Stopped => "Stopped",
            GlobalQueueMode::Running => "Running",
            GlobalQueueMode::Paused => "Paused (low-speed)",
            GlobalQueueMode::StoppingGraceful => "Stopping (graceful)",
            GlobalQueueMode::StoppingSafe => "Stopping (safe)",
        };
        format!(
            "{mode_label} | Active: {} jobs / {} conns | Waiting: {} slot, {} host | Stop: {} | Rate: {} B/s (cap: {limit})",
            metrics.active_jobs,
            metrics.active_connections,
            metrics.waiting_slot,
            metrics.waiting_host,
            self.stop_mark.label(),
            metrics.current_bytes_per_sec
        )
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolbarEvent {
    Start,
    PauseToggle,
    GracefulStop,
    SafeStop,
    RetryFailed,
    ToggleStopMark,
    ToggleSpeedLimit,
}

pub fn toolbar_view<'a, M: Clone + 'a>(
    state: &ToolbarState,
    metrics: &ToolbarMetrics,
    map: impl Fn(ToolbarEvent) -> M + 'a,
) -> Element<'a, M> {
    let pause_label = if state.mode == GlobalQueueMode::Paused {
        "Resume"
    } else {
        "Pause"
    };
    let bar = row![
        button(text("Start")).on_press(map(ToolbarEvent::Start)),
        button(text(pause_label)).on_press(map(ToolbarEvent::PauseToggle)),
        button(text("Graceful Stop")).on_press(map(ToolbarEvent::GracefulStop)),
        button(text("Safe Stop")).on_press(map(ToolbarEvent::SafeStop)),
        button(text("Retry Failed")).on_press(map(ToolbarEvent::RetryFailed)),
        button(text("Stop Mark")).on_press(map(ToolbarEvent::ToggleStopMark)),
        button(text(if state.regular_limit_enabled {
            "Limit: On"
        } else {
            "Limit: Off"
        }))
        .on_press(map(ToolbarEvent::ToggleSpeedLimit)),
        text(state.measured_summary(metrics)),
    ]
    .spacing(8);
    container(bar).padding(6).into()
}

pub fn context_menu_view<'a, M: Clone + 'a>(
    items: &[ContextMenuItem],
    map: impl Fn(ContextAction) -> M + 'a,
) -> Element<'a, M> {
    let mut col = column![].spacing(4);
    for item in items {
        let mut btn = button(text(item.label));
        if item.enabled {
            btn = btn.on_press(map(item.action));
        }
        col = col.push(btn);
    }
    container(col).padding(6).into()
}

pub fn properties_summary_view<'a, M: 'a>(draft: &PropertiesDraft) -> Element<'a, M> {
    let dest = Path::new(&draft.destination_dir).display().to_string();
    let info = column![
        text(format!("Job #{} ({})", draft.job_id, draft.status.label())),
        text(format!("Package: {}", draft.package)),
        text(format!("File: {}", draft.file_name)),
        text(format!("Destination: {dest}")),
        text(format!("Priority: {}", draft.priority.label())),
        text(format!(
            "Enabled: {}",
            if draft.enabled { "Yes" } else { "No" }
        )),
    ]
    .spacing(4);
    container(info).padding(8).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_url_strips_credentials_query_and_fragment() {
        assert_eq!(
            safe_url_for_copy("https://user:secret@example.test:8443/a/b.bin?token=xyz#frag"),
            Some("https://example.test:8443/a/b.bin".to_owned())
        );
        assert_eq!(safe_url_for_copy("file:///etc/passwd"), None);
        assert_eq!(safe_url_for_copy("javascript:alert(1)"), None);
    }

    #[test]
    fn context_menu_disables_unsafe_actions_while_active() {
        let running = context_menu_entries(ContextMenuTarget {
            status: RuntimeBadge::Running,
            selection: SelectionKind::Single,
            has_file: false,
            has_url: true,
            is_stop_mark: false,
        });
        assert!(
            running
                .iter()
                .any(|i| i.action == ContextAction::Rename && !i.enabled)
        );
        assert!(
            running
                .iter()
                .any(|i| i.action == ContextAction::Reset && !i.enabled)
        );
        assert!(
            running
                .iter()
                .any(|i| i.action == ContextAction::Delete && !i.enabled)
        );
        assert!(
            running
                .iter()
                .any(|i| i.action == ContextAction::Forget && !i.enabled)
        );
        assert!(
            running
                .iter()
                .any(|i| i.action == ContextAction::CopySafeUrl && i.enabled)
        );

        let waiting = context_menu_entries(ContextMenuTarget {
            status: RuntimeBadge::WaitingSlot,
            selection: SelectionKind::Single,
            has_file: false,
            has_url: true,
            is_stop_mark: true,
        });
        assert!(
            waiting
                .iter()
                .any(|i| i.action == ContextAction::Rename && i.enabled)
        );
        assert!(
            waiting
                .iter()
                .any(|i| i.action == ContextAction::ToggleStopMark && i.label == "Clear stop mark")
        );
        assert_eq!(
            waiting
                .iter()
                .filter(|i| matches!(i.action, ContextAction::SetPriority(_)))
                .count(),
            7
        );
    }

    #[test]
    fn properties_draft_blocks_active_edits_traversal_and_unconfirmed_reset_delete() {
        let mut draft = PropertiesDraft {
            job_id: 7,
            package: "pkg".to_owned(),
            file_name: "movie.mkv".to_owned(),
            destination_dir: PathBuf::from("/tmp/downloads"),
            priority: PriorityLevel::High,
            enabled: true,
            status: RuntimeBadge::Running,
            pending_reset_confirm: false,
            pending_delete_confirm: false,
        };
        assert_eq!(draft.validate_save(), Err(PropertiesError::ActiveJobLocked));

        draft.status = RuntimeBadge::WaitingSlot;
        assert_eq!(
            draft.confirm_reset(),
            Err(PropertiesError::ConfirmationRequired)
        );
        assert_eq!(
            draft.confirm_delete(),
            Err(PropertiesError::ConfirmationRequired)
        );

        draft.file_name = "../escape.bin".to_owned();
        assert_eq!(draft.validate_save(), Err(PropertiesError::InvalidFileName));

        draft.file_name = "safe.bin".to_owned();
        draft.destination_dir = PathBuf::from("relative/path");
        assert_eq!(
            draft.validate_save(),
            Err(PropertiesError::InvalidDestination)
        );

        draft.destination_dir = PathBuf::from("/tmp/downloads");
        assert!(draft.validate_save().is_ok());
        draft.pending_reset_confirm = true;
        draft.pending_delete_confirm = true;
        assert!(draft.confirm_reset().is_ok());
        assert!(draft.confirm_delete().is_ok());
    }

    #[test]
    fn toolbar_reports_measured_counts_and_low_speed_pause_preserves_regular_limit() {
        let mut state = ToolbarState {
            mode: GlobalQueueMode::Running,
            regular_limit: 500_000,
            regular_limit_enabled: true,
            pause_speed: DEFAULT_PAUSE_SPEED,
            stop_mark: StopMarkBadge::None,
        };
        assert_eq!(state.effective_limit(), 500_000);
        state.apply(&ToolbarEvent::PauseToggle);
        assert_eq!(state.effective_limit(), DEFAULT_PAUSE_SPEED);
        assert_eq!(state.regular_limit, 500_000);
        assert!(state.regular_limit_enabled);

        let metrics = ToolbarMetrics {
            active_jobs: 2,
            active_connections: 4,
            waiting_slot: 5,
            waiting_host: 1,
            paused_jobs: 0,
            retry_wait: 0,
            failed: 0,
            completed: 3,
            current_bytes_per_sec: 10_200,
        };
        let summary = state.measured_summary(&metrics);
        assert!(summary.contains("Active: 2 jobs / 4 conns"));
        assert!(summary.contains("Waiting: 5 slot, 1 host"));
        assert!(summary.contains("cap: 10240 B/s"));
        assert_eq!(PriorityLevel::from_signed(-9), PriorityLevel::Lowest);
        assert_eq!(PriorityLevel::from_signed(9), PriorityLevel::Highest);
        assert_eq!(PriorityLevel::High.as_signed(), 1);
    }
}
