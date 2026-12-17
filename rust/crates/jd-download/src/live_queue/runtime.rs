use serde::{Deserialize, Serialize};
use std::fmt;

pub const DEFAULT_PAUSE_SPEED: u64 = 10_240;
pub const DEFAULT_MAX_DOWNLOADS: u16 = 3;
pub const DEFAULT_MAX_FORCED_DOWNLOADS: u16 = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub enum RuntimeStatus {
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

impl RuntimeStatus {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::WaitingSlot => "Waiting for slot",
            Self::WaitingHost => "Waiting for host",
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

    #[must_use]
    pub const fn is_waiting(self) -> bool {
        matches!(
            self,
            Self::WaitingSlot | Self::WaitingHost | Self::RetryWait
        )
    }

    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

impl fmt::Display for RuntimeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub enum GlobalMode {
    #[default]
    Stopped,
    Running,
    Paused,
    StoppingGraceful,
    StoppingSafe,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpeedPolicy {
    pub regular_limit: u64,
    pub regular_enabled: bool,
    pub pause_speed: u64,
}

impl Default for SpeedPolicy {
    fn default() -> Self {
        Self {
            regular_limit: 0,
            regular_enabled: false,
            pause_speed: DEFAULT_PAUSE_SPEED,
        }
    }
}

impl SpeedPolicy {
    #[must_use]
    pub const fn effective_limit(self, mode: GlobalMode) -> u64 {
        match mode {
            GlobalMode::Paused => self.pause_speed,
            GlobalMode::Stopped
            | GlobalMode::Running
            | GlobalMode::StoppingGraceful
            | GlobalMode::StoppingSafe => {
                if self.regular_enabled {
                    self.regular_limit
                } else {
                    0
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct GlobalControl {
    pub mode: GlobalMode,
    pub forced_only: bool,
    pub speed: SpeedPolicy,
}

impl GlobalControl {
    pub fn start(&mut self, forced_only: bool) {
        self.mode = GlobalMode::Running;
        self.forced_only = forced_only;
    }

    pub fn pause(&mut self) -> bool {
        if self.mode == GlobalMode::Running {
            self.mode = GlobalMode::Paused;
            true
        } else {
            false
        }
    }

    pub fn resume(&mut self) -> bool {
        if self.mode == GlobalMode::Paused {
            self.mode = GlobalMode::Running;
            true
        } else {
            false
        }
    }

    pub fn request_graceful_stop(&mut self) {
        if matches!(self.mode, GlobalMode::Running | GlobalMode::Paused) {
            self.mode = GlobalMode::StoppingGraceful;
        }
    }

    pub fn request_safe_stop(&mut self) {
        if matches!(
            self.mode,
            GlobalMode::Running | GlobalMode::Paused | GlobalMode::StoppingGraceful
        ) {
            self.mode = GlobalMode::StoppingSafe;
        }
    }

    pub fn finish_stop(&mut self) {
        self.mode = GlobalMode::Stopped;
        self.forced_only = false;
    }

    #[must_use]
    pub const fn effective_speed_limit(self) -> u64 {
        self.speed.effective_limit(self.mode)
    }

    #[must_use]
    pub const fn allows_normal_dispatch(self, stop_mark_reached: bool) -> bool {
        matches!(self.mode, GlobalMode::Running | GlobalMode::Paused)
            && !self.forced_only
            && !stop_mark_reached
    }

    #[must_use]
    pub const fn allows_forced_dispatch(
        self,
        active_total: usize,
        active_forced: usize,
        max_normal: usize,
        max_forced: usize,
    ) -> bool {
        if !matches!(self.mode, GlobalMode::Running | GlobalMode::Paused) {
            return false;
        }
        let max_total = max_normal.saturating_add(max_forced);
        active_total < max_total && active_forced < max_forced
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ForceBlockReason {
    Disabled,
    ProviderRestricted,
    DiskInsufficient,
    IntegrityViolation,
    SafetyFlagged,
    CooldownActive,
    AlreadyActive,
    AlreadyCompleted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gate {
    Allowed,
    Blocked,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ForceConstraints {
    pub enabled: bool,
    pub provider: Gate,
    pub disk: Gate,
    pub integrity: Gate,
    pub safety: Gate,
    pub cooldown: Gate,
    pub status: RuntimeStatus,
}

impl ForceConstraints {
    pub const fn check(self) -> Result<(), ForceBlockReason> {
        if !self.enabled || matches!(self.status, RuntimeStatus::Disabled) {
            return Err(ForceBlockReason::Disabled);
        }
        if matches!(self.safety, Gate::Blocked) {
            return Err(ForceBlockReason::SafetyFlagged);
        }
        if matches!(self.provider, Gate::Blocked) {
            return Err(ForceBlockReason::ProviderRestricted);
        }
        if matches!(self.disk, Gate::Blocked) {
            return Err(ForceBlockReason::DiskInsufficient);
        }
        if matches!(self.integrity, Gate::Blocked) {
            return Err(ForceBlockReason::IntegrityViolation);
        }
        if matches!(self.cooldown, Gate::Blocked) {
            return Err(ForceBlockReason::CooldownActive);
        }
        if self.status.is_active() {
            return Err(ForceBlockReason::AlreadyActive);
        }
        if matches!(self.status, RuntimeStatus::Completed) {
            return Err(ForceBlockReason::AlreadyCompleted);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MeasuredSlotKind {
    Normal,
    Forced,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct MeasuredCounts {
    pub active_jobs: usize,
    pub active_connections: usize,
    pub waiting_slot: usize,
    pub waiting_host: usize,
    pub paused_jobs: usize,
    pub retry_wait: usize,
    pub completed: usize,
    pub failed: usize,
    pub cancelled: usize,
    pub disabled: usize,
    pub current_bytes_per_sec: u64,
}
