use crate::automation::AutomationError;
use crate::automation::adapters::AdapterBundle;
use crate::automation::engine::{ActionStatus, AutomationEngine};
use crate::automation::model::{
    ActionSpec, AutomationEvent, ConditionSet, EventPayload, PowerMode, Rule, RuleSet, TriggerKind,
};
use crate::automation::power::{
    PowerBlockReason, PowerCountdown, PowerGateDecision, PowerGateInput, evaluate_power_gate,
};
use crate::automation::store::{AutomationStore, ExecutionLedger, PersistedPowerState};
use serde::{Deserialize, Serialize};

const SCHEDULER_RULE_ID: &str = "__scheduler__";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ScheduledActionRequest {
    pub request_id: String,
    pub action: ActionSpec,
    pub scheduled_for_unix_secs: u64,
    pub max_staleness_secs: u64,
    #[serde(default)]
    pub context: EventPayload,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ScheduledActionOutcome {
    Executed(ActionStatus),
    CountdownStarted(PowerCountdown),
    SkippedMissedSchedule { delay_secs: u64 },
    SkippedClockSkew,
    SkippedDuplicate,
    BlockedPower(PowerBlockReason),
}

pub fn run_scheduled_action(
    store: &AutomationStore,
    request: &ScheduledActionRequest,
    adapters: &mut AdapterBundle<'_>,
    now_unix_secs: u64,
) -> Result<ScheduledActionOutcome, AutomationError> {
    if request.request_id.trim().is_empty() {
        return Err(AutomationError::Validation(String::from(
            "scheduled request_id must not be empty",
        )));
    }
    let ruleset = store.load_rules()?;
    request.action.validate(&ruleset.approved_roots)?;

    let mut ledger = store.load_ledger()?;
    if ledger.is_duplicate(
        SCHEDULER_RULE_ID,
        &request.request_id,
        now_unix_secs,
        ruleset.limits.dedup_window_secs,
    ) {
        return Ok(ScheduledActionOutcome::SkippedDuplicate);
    }

    if request.scheduled_for_unix_secs > now_unix_secs.saturating_add(60) {
        ledger.record_audit(
            now_unix_secs,
            SCHEDULER_RULE_ID,
            &request.request_id,
            "skipped_clock_skew",
            "scheduled time is in the future (fail closed)",
        );
        store.save_ledger(&ledger)?;
        return Ok(ScheduledActionOutcome::SkippedClockSkew);
    }

    let delay = now_unix_secs.saturating_sub(request.scheduled_for_unix_secs);
    if delay > request.max_staleness_secs {
        ledger.record_audit(
            now_unix_secs,
            SCHEDULER_RULE_ID,
            &request.request_id,
            "skipped_missed_schedule",
            format!(
                "missed schedule by {delay}s (max {}s)",
                request.max_staleness_secs
            ),
        );
        store.save_ledger(&ledger)?;
        return Ok(ScheduledActionOutcome::SkippedMissedSchedule { delay_secs: delay });
    }

    if let ActionSpec::PowerAction {
        mode,
        countdown_secs,
    } = request.action
    {
        return run_scheduled_power(
            store,
            &ruleset,
            &mut ledger,
            request,
            mode,
            countdown_secs,
            adapters,
            now_unix_secs,
        );
    }

    run_scheduled_standard(
        store,
        ruleset,
        &mut ledger,
        request,
        adapters,
        now_unix_secs,
    )
}

#[allow(clippy::too_many_arguments)]
fn run_scheduled_power(
    store: &AutomationStore,
    ruleset: &RuleSet,
    ledger: &mut ExecutionLedger,
    request: &ScheduledActionRequest,
    mode: PowerMode,
    countdown_secs: u16,
    adapters: &mut AdapterBundle<'_>,
    now_unix_secs: u64,
) -> Result<ScheduledActionOutcome, AutomationError> {
    let work = adapters.queue.work_state();
    let decision = evaluate_power_gate(&PowerGateInput {
        mode,
        countdown_secs,
        consent: &ruleset.power_consent,
        work_state: work.as_ref().copied(),
        event_occurred_at: request.scheduled_for_unix_secs,
        now_unix_secs,
        max_staleness_secs: request.max_staleness_secs,
        executor: adapters.power,
    });
    match decision {
        PowerGateDecision::Allowed {
            mode,
            countdown_secs,
        } => {
            let cd = PowerCountdown::new(SCHEDULER_RULE_ID, mode, countdown_secs, now_unix_secs);
            ledger.pending_power = Some(PersistedPowerState {
                rule_id: String::from(SCHEDULER_RULE_ID),
                mode,
                started_at_unix_secs: now_unix_secs,
                countdown_secs,
            });
            ledger.record_dedup(SCHEDULER_RULE_ID, &request.request_id, now_unix_secs);
            ledger.record_audit(
                now_unix_secs,
                SCHEDULER_RULE_ID,
                &request.request_id,
                "scheduled_power_countdown_started",
                format!("{mode:?} ({countdown_secs}s)"),
            );
            store.save_ledger(ledger)?;
            Ok(ScheduledActionOutcome::CountdownStarted(cd))
        }
        PowerGateDecision::Blocked(reason) => {
            ledger.record_audit(
                now_unix_secs,
                SCHEDULER_RULE_ID,
                &request.request_id,
                "scheduled_power_blocked",
                format!("{reason:?}"),
            );
            store.save_ledger(ledger)?;
            Ok(ScheduledActionOutcome::BlockedPower(reason))
        }
    }
}

fn run_scheduled_standard(
    store: &AutomationStore,
    mut ruleset: RuleSet,
    ledger: &mut ExecutionLedger,
    request: &ScheduledActionRequest,
    adapters: &mut AdapterBundle<'_>,
    now_unix_secs: u64,
) -> Result<ScheduledActionOutcome, AutomationError> {
    ruleset.rules = vec![Rule {
        id: String::from(SCHEDULER_RULE_ID),
        name: String::from("Scheduled Action"),
        enabled: true,
        trigger: TriggerKind::AllWorkDone,
        conditions: ConditionSet::default(),
        actions: vec![request.action.clone()],
    }];
    let temp_dir = tempfile::tempdir()?;
    let temp_store = AutomationStore::open(temp_dir.path())?;
    temp_store.save_rules(&ruleset)?;
    let event = AutomationEvent {
        trigger: TriggerKind::AllWorkDone,
        dedup_key: request.request_id.clone(),
        occurred_at_unix_secs: request.scheduled_for_unix_secs,
        recursion_depth: 0,
        payload: request.context.clone(),
    };
    let report = AutomationEngine.dispatch(&temp_store, &event, adapters, now_unix_secs)?;
    let status = report
        .rules
        .into_iter()
        .next()
        .and_then(|r| r.actions.into_iter().next())
        .map_or_else(
            || ActionStatus::Failed {
                error: String::from("scheduled action produced no execution outcome"),
            },
            |exec| exec.status,
        );
    ledger.record_dedup(SCHEDULER_RULE_ID, &request.request_id, now_unix_secs);
    ledger.record_audit(
        now_unix_secs,
        SCHEDULER_RULE_ID,
        &request.request_id,
        "scheduled_executed",
        format!("{status:?}"),
    );
    store.save_ledger(ledger)?;
    Ok(ScheduledActionOutcome::Executed(status))
}
