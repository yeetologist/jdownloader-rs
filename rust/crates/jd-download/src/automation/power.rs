use crate::automation::adapters::{AdapterError, PowerExecutor, WorkState};
use crate::automation::model::{MAX_COUNTDOWN_SECS, MIN_COUNTDOWN_SECS, PowerConsent, PowerMode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerBlockReason {
    ConsentDisabled,
    MissingConsentTimestamp,
    ModeNotConsented,
    ModeUnsupported,
    WorkStateUncertain,
    NoCompletedWork,
    UnverifiedOrFailedWork,
    PendingOrRunningJobs,
    ActiveExtraction,
    ActiveConversion,
    StaleOrMissedEvent,
    InvalidCountdown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PowerGateDecision {
    Allowed {
        mode: PowerMode,
        countdown_secs: u16,
    },
    Blocked(PowerBlockReason),
}

pub struct PowerGateInput<'a> {
    pub mode: PowerMode,
    pub countdown_secs: u16,
    pub consent: &'a PowerConsent,
    pub work_state: Result<WorkState, &'a AdapterError>,
    pub event_occurred_at: u64,
    pub now_unix_secs: u64,
    pub max_staleness_secs: u64,
    pub executor: &'a dyn PowerExecutor,
}

#[must_use]
pub fn evaluate_power_gate(input: &PowerGateInput<'_>) -> PowerGateDecision {
    if !input.consent.enabled {
        return PowerGateDecision::Blocked(PowerBlockReason::ConsentDisabled);
    }
    if input.consent.consented_at_unix_secs.is_none() {
        return PowerGateDecision::Blocked(PowerBlockReason::MissingConsentTimestamp);
    }
    if !input.consent.allowed_modes.contains(&input.mode) {
        return PowerGateDecision::Blocked(PowerBlockReason::ModeNotConsented);
    }
    if !(MIN_COUNTDOWN_SECS..=MAX_COUNTDOWN_SECS).contains(&input.countdown_secs) {
        return PowerGateDecision::Blocked(PowerBlockReason::InvalidCountdown);
    }
    if input.event_occurred_at > input.now_unix_secs.saturating_add(60)
        || input.now_unix_secs.saturating_sub(input.event_occurred_at) > input.max_staleness_secs
    {
        return PowerGateDecision::Blocked(PowerBlockReason::StaleOrMissedEvent);
    }
    if !input.executor.is_supported(input.mode) {
        return PowerGateDecision::Blocked(PowerBlockReason::ModeUnsupported);
    }
    let Ok(state) = input.work_state else {
        return PowerGateDecision::Blocked(PowerBlockReason::WorkStateUncertain);
    };
    if let Some(reason) = check_work_state(state) {
        return PowerGateDecision::Blocked(reason);
    }
    PowerGateDecision::Allowed {
        mode: input.mode,
        countdown_secs: input.countdown_secs,
    }
}

#[must_use]
pub const fn check_work_state(state: WorkState) -> Option<PowerBlockReason> {
    if state.pending_jobs > 0 || state.running_jobs > 0 {
        return Some(PowerBlockReason::PendingOrRunningJobs);
    }
    if state.active_extractions > 0 {
        return Some(PowerBlockReason::ActiveExtraction);
    }
    if state.active_conversions > 0 {
        return Some(PowerBlockReason::ActiveConversion);
    }
    if state.completed_jobs_in_run == 0 {
        return Some(PowerBlockReason::NoCompletedWork);
    }
    if state.failed_jobs_in_run > 0 || !state.all_verified_success {
        return Some(PowerBlockReason::UnverifiedOrFailedWork);
    }
    None
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum CountdownStatus {
    Counting { remaining_secs: u64 },
    Executed(PowerMode),
    Cancelled(String),
    AbortedFailClosed(PowerBlockReason),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PowerCountdown {
    pub rule_id: String,
    pub mode: PowerMode,
    pub total_secs: u16,
    pub started_at_unix_secs: u64,
    pub cancelled: bool,
    pub cancel_reason: Option<String>,
    pub executed: bool,
}

impl PowerCountdown {
    #[must_use]
    pub fn new(
        rule_id: impl Into<String>,
        mode: PowerMode,
        total_secs: u16,
        started_at_unix_secs: u64,
    ) -> Self {
        Self {
            rule_id: rule_id.into(),
            mode,
            total_secs,
            started_at_unix_secs,
            cancelled: false,
            cancel_reason: None,
            executed: false,
        }
    }

    #[must_use]
    pub const fn remaining_secs(&self, now_unix_secs: u64) -> u64 {
        let elapsed = now_unix_secs.saturating_sub(self.started_at_unix_secs);
        (self.total_secs as u64).saturating_sub(elapsed)
    }

    pub fn cancel(&mut self, reason: impl Into<String>) -> CountdownStatus {
        let reason = reason.into();
        self.cancelled = true;
        self.cancel_reason = Some(reason.clone());
        CountdownStatus::Cancelled(reason)
    }

    pub fn tick(
        &mut self,
        now_unix_secs: u64,
        work_state: Result<WorkState, &AdapterError>,
        executor: &mut dyn PowerExecutor,
    ) -> Result<CountdownStatus, AdapterError> {
        if self.cancelled {
            return Ok(CountdownStatus::Cancelled(
                self.cancel_reason
                    .clone()
                    .unwrap_or_else(|| String::from("cancelled")),
            ));
        }
        if self.executed {
            return Ok(CountdownStatus::Executed(self.mode));
        }
        let Ok(state) = work_state else {
            self.cancelled = true;
            self.cancel_reason = Some(String::from("work state uncertain"));
            return Ok(CountdownStatus::AbortedFailClosed(
                PowerBlockReason::WorkStateUncertain,
            ));
        };
        if let Some(reason) = check_work_state(state) {
            self.cancelled = true;
            self.cancel_reason = Some(format!("aborted: {reason:?}"));
            return Ok(CountdownStatus::AbortedFailClosed(reason));
        }
        let remaining = self.remaining_secs(now_unix_secs);
        if remaining > 0 {
            return Ok(CountdownStatus::Counting {
                remaining_secs: remaining,
            });
        }
        if !executor.is_supported(self.mode) {
            self.cancelled = true;
            return Ok(CountdownStatus::AbortedFailClosed(
                PowerBlockReason::ModeUnsupported,
            ));
        }
        executor.request_power(self.mode)?;
        self.executed = true;
        Ok(CountdownStatus::Executed(self.mode))
    }
}
