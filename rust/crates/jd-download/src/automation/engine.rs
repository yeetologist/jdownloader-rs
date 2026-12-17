use crate::automation::AutomationError;
use crate::automation::adapters::AdapterBundle;
use crate::automation::model::{ActionSpec, AutomationEvent, Rule, RuleSet, TriggerKind};
use crate::automation::power::{
    CountdownStatus, PowerBlockReason, PowerCountdown, PowerGateDecision, PowerGateInput,
    evaluate_power_gate,
};
use crate::automation::store::{
    AutomationStore, ExecutionLedger, InFlightRecord, PersistedPowerState,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    Disabled,
    TriggerMismatch,
    ConditionMismatch,
    Duplicate,
    RateLimited,
    RecursionLimitExceeded,
    ActionBudgetExhausted,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionStatus {
    Succeeded { detail: String },
    CountdownStarted(PowerCountdown),
    PowerBlocked(PowerBlockReason),
    Failed { error: String },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ActionExecution {
    pub action: ActionSpec,
    pub status: ActionStatus,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuleExecution {
    pub rule_id: String,
    pub rule_name: String,
    pub skipped: Option<SkipReason>,
    pub actions: Vec<ActionExecution>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DispatchReport {
    pub recursion_blocked: bool,
    pub rules: Vec<RuleExecution>,
    pub follow_up_events: Vec<AutomationEvent>,
}

impl DispatchReport {
    #[must_use]
    pub fn started_countdowns(&self) -> Vec<PowerCountdown> {
        let mut out = Vec::new();
        for rule in &self.rules {
            for act in &rule.actions {
                if let ActionStatus::CountdownStarted(cd) = &act.status {
                    out.push(cd.clone());
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuleDryRun {
    pub rule_id: String,
    pub rule_name: String,
    pub matched: bool,
    pub skip_reason: Option<SkipReason>,
    pub planned_actions: Vec<ActionSpec>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DryRunReport {
    pub recursion_blocked: bool,
    pub rules: Vec<RuleDryRun>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AutomationEngine;

impl AutomationEngine {
    #[must_use]
    pub fn dry_run(
        &self,
        ruleset: &RuleSet,
        ledger: &ExecutionLedger,
        event: &AutomationEvent,
        now_unix_secs: u64,
    ) -> DryRunReport {
        if event.recursion_depth > ruleset.limits.max_recursion_depth {
            return DryRunReport {
                recursion_blocked: true,
                rules: Vec::new(),
            };
        }
        let mut planned_total = 0usize;
        let mut results = Vec::with_capacity(ruleset.rules.len());
        for rule in &ruleset.rules {
            if let Some(reason) =
                evaluate_skip(rule, ruleset, ledger, event, now_unix_secs, planned_total)
            {
                results.push(RuleDryRun {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    matched: false,
                    skip_reason: Some(reason),
                    planned_actions: Vec::new(),
                });
            } else {
                let remaining = ruleset
                    .limits
                    .max_actions_per_event
                    .saturating_sub(planned_total);
                let actions: Vec<ActionSpec> =
                    rule.actions.iter().take(remaining).cloned().collect();
                planned_total += actions.len();
                results.push(RuleDryRun {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    matched: true,
                    skip_reason: None,
                    planned_actions: actions,
                });
            }
        }
        DryRunReport {
            recursion_blocked: false,
            rules: results,
        }
    }

    pub fn dispatch(
        &self,
        store: &AutomationStore,
        event: &AutomationEvent,
        adapters: &mut AdapterBundle<'_>,
        now_unix_secs: u64,
    ) -> Result<DispatchReport, AutomationError> {
        let ruleset = store.load_rules()?;
        let mut ledger = store.load_ledger()?;
        if event.recursion_depth > ruleset.limits.max_recursion_depth {
            ledger.record_audit(
                now_unix_secs,
                "*",
                &event.dedup_key,
                "blocked_recursion",
                format!(
                    "recursion depth {} exceeded max {}",
                    event.recursion_depth, ruleset.limits.max_recursion_depth
                ),
            );
            store.save_ledger(&ledger)?;
            return Ok(DispatchReport {
                recursion_blocked: true,
                rules: Vec::new(),
                follow_up_events: Vec::new(),
            });
        }

        let mut report = DispatchReport::default();
        let mut actions_run = 0usize;
        for rule in &ruleset.rules {
            if let Some(reason) =
                evaluate_skip(rule, &ruleset, &ledger, event, now_unix_secs, actions_run)
            {
                report.rules.push(RuleExecution {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    skipped: Some(reason),
                    actions: Vec::new(),
                });
                continue;
            }
            let outcome = execute_rule(
                store,
                &ruleset,
                &mut ledger,
                rule,
                event,
                adapters,
                now_unix_secs,
                &mut actions_run,
                &mut report.follow_up_events,
            )?;
            report.rules.push(outcome);
        }
        Ok(report)
    }

    pub fn tick_power_countdown(
        &self,
        store: &AutomationStore,
        countdown: &mut PowerCountdown,
        adapters: &mut AdapterBundle<'_>,
        now_unix_secs: u64,
    ) -> Result<CountdownStatus, AutomationError> {
        let work_state = adapters.queue.work_state();
        let status = countdown.tick(now_unix_secs, work_state.as_ref().copied(), adapters.power)?;
        match &status {
            CountdownStatus::Counting { .. } => {}
            CountdownStatus::Executed(mode) => {
                let mut ruleset = store.load_rules()?;
                if ruleset.power_consent.disarm_after_trigger {
                    ruleset.power_consent.enabled = false;
                    store.save_rules(&ruleset)?;
                }
                let mut ledger = store.load_ledger()?;
                ledger.pending_power = None;
                ledger.record_audit(
                    now_unix_secs,
                    &countdown.rule_id,
                    format!("power:{mode:?}"),
                    "power_executed",
                    format!("executed power mode {mode:?}"),
                );
                store.save_ledger(&ledger)?;
            }
            CountdownStatus::Cancelled(reason) => {
                let mut ledger = store.load_ledger()?;
                ledger.pending_power = None;
                ledger.record_audit(
                    now_unix_secs,
                    &countdown.rule_id,
                    format!("power:{:?}", countdown.mode),
                    "power_cancelled",
                    reason,
                );
                store.save_ledger(&ledger)?;
            }
            CountdownStatus::AbortedFailClosed(reason) => {
                let mut ledger = store.load_ledger()?;
                ledger.pending_power = None;
                ledger.record_audit(
                    now_unix_secs,
                    &countdown.rule_id,
                    format!("power:{:?}", countdown.mode),
                    "power_aborted_fail_closed",
                    format!("{reason:?}"),
                );
                store.save_ledger(&ledger)?;
            }
        }
        Ok(status)
    }
}

fn evaluate_skip(
    rule: &Rule,
    ruleset: &RuleSet,
    ledger: &ExecutionLedger,
    event: &AutomationEvent,
    now_unix_secs: u64,
    actions_run: usize,
) -> Option<SkipReason> {
    if !rule.enabled {
        return Some(SkipReason::Disabled);
    }
    if rule.trigger == TriggerKind::None || rule.trigger != event.trigger {
        return Some(SkipReason::TriggerMismatch);
    }
    if !rule.conditions.matches(&event.payload) {
        return Some(SkipReason::ConditionMismatch);
    }
    if ledger.is_duplicate(
        &rule.id,
        &event.dedup_key,
        now_unix_secs,
        ruleset.limits.dedup_window_secs,
    ) {
        return Some(SkipReason::Duplicate);
    }
    if ledger.is_rate_limited(
        &rule.id,
        now_unix_secs,
        ruleset.limits.rate_limit_window_secs,
        ruleset.limits.rate_limit_max_fires,
    ) {
        return Some(SkipReason::RateLimited);
    }
    if actions_run >= ruleset.limits.max_actions_per_event {
        return Some(SkipReason::ActionBudgetExhausted);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn execute_rule(
    store: &AutomationStore,
    ruleset: &RuleSet,
    ledger: &mut ExecutionLedger,
    rule: &Rule,
    event: &AutomationEvent,
    adapters: &mut AdapterBundle<'_>,
    now_unix_secs: u64,
    actions_run: &mut usize,
    follow_ups: &mut Vec<AutomationEvent>,
) -> Result<RuleExecution, AutomationError> {
    ledger.in_flight.push(InFlightRecord {
        rule_id: rule.id.clone(),
        dedup_key: event.dedup_key.clone(),
        started_at_unix_secs: now_unix_secs,
    });
    store.save_ledger(ledger)?;

    let mut executions = Vec::new();
    for action in &rule.actions {
        if *actions_run >= ruleset.limits.max_actions_per_event {
            break;
        }
        *actions_run += 1;
        let status = run_action(
            ruleset,
            ledger,
            rule,
            action,
            event,
            adapters,
            now_unix_secs,
            follow_ups,
        );
        let audit_label = match &status {
            ActionStatus::Succeeded { .. } => "succeeded",
            ActionStatus::CountdownStarted(_) => "power_countdown_started",
            ActionStatus::PowerBlocked(_) => "power_blocked",
            ActionStatus::Failed { .. } => "failed",
        };
        ledger.record_audit(
            now_unix_secs,
            &rule.id,
            &event.dedup_key,
            audit_label,
            format!("{status:?}"),
        );
        executions.push(ActionExecution {
            action: action.clone(),
            status,
        });
    }

    ledger
        .in_flight
        .retain(|rec| !(rec.rule_id == rule.id && rec.dedup_key == event.dedup_key));
    ledger.record_dedup(&rule.id, &event.dedup_key, now_unix_secs);
    ledger.record_fire(
        &rule.id,
        now_unix_secs,
        ruleset.limits.rate_limit_window_secs,
    );
    store.save_ledger(ledger)?;

    Ok(RuleExecution {
        rule_id: rule.id.clone(),
        rule_name: rule.name.clone(),
        skipped: None,
        actions: executions,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_action(
    ruleset: &RuleSet,
    ledger: &mut ExecutionLedger,
    rule: &Rule,
    action: &ActionSpec,
    event: &AutomationEvent,
    adapters: &mut AdapterBundle<'_>,
    now_unix_secs: u64,
    follow_ups: &mut Vec<AutomationEvent>,
) -> ActionStatus {
    match action {
        ActionSpec::Notify {
            title,
            body,
            urgency,
        } => match adapters.notifier.notify(title, body, *urgency) {
            Ok(()) => ActionStatus::Succeeded {
                detail: format!("notified: {title}"),
            },
            Err(err) => ActionStatus::Failed {
                error: err.to_string(),
            },
        },
        ActionSpec::MoveToApprovedDestination {
            root_alias,
            subpath,
        } => run_move_action(ruleset, root_alias, subpath.as_deref(), event, adapters),
        ActionSpec::PauseQueue { reason } => match adapters.queue.pause_queue(reason) {
            Ok(()) => ActionStatus::Succeeded {
                detail: format!("paused queue: {reason}"),
            },
            Err(err) => ActionStatus::Failed {
                error: err.to_string(),
            },
        },
        ActionSpec::ExtractArchive {
            existing,
            delete_archive,
        } => run_extract_action(
            *existing,
            *delete_archive,
            event,
            adapters,
            now_unix_secs,
            follow_ups,
        ),
        ActionSpec::ConvertMediaPreset { preset } => {
            let Some(source) = event.payload.file_path.as_deref() else {
                return ActionStatus::Failed {
                    error: String::from("event payload missing file_path for media conversion"),
                };
            };
            match adapters.converter.convert_preset(source, *preset) {
                Ok(dest) => ActionStatus::Succeeded {
                    detail: format!("converted ({preset:?}) -> {}", dest.display()),
                },
                Err(err) => ActionStatus::Failed {
                    error: err.to_string(),
                },
            }
        }
        ActionSpec::PowerAction {
            mode,
            countdown_secs,
        } => {
            let work = adapters.queue.work_state();
            match evaluate_power_gate(&PowerGateInput {
                mode: *mode,
                countdown_secs: *countdown_secs,
                consent: &ruleset.power_consent,
                work_state: work.as_ref().copied(),
                event_occurred_at: event.occurred_at_unix_secs,
                now_unix_secs,
                max_staleness_secs: ruleset.limits.max_event_staleness_secs,
                executor: adapters.power,
            }) {
                PowerGateDecision::Allowed {
                    mode,
                    countdown_secs,
                } => {
                    let cd = PowerCountdown::new(&rule.id, mode, countdown_secs, now_unix_secs);
                    ledger.pending_power = Some(PersistedPowerState {
                        rule_id: rule.id.clone(),
                        mode,
                        started_at_unix_secs: now_unix_secs,
                        countdown_secs,
                    });
                    ActionStatus::CountdownStarted(cd)
                }
                PowerGateDecision::Blocked(reason) => ActionStatus::PowerBlocked(reason),
            }
        }
    }
}

fn run_move_action(
    ruleset: &RuleSet,
    root_alias: &str,
    subpath: Option<&str>,
    event: &AutomationEvent,
    adapters: &mut AdapterBundle<'_>,
) -> ActionStatus {
    let Some(root_path) = ruleset.find_approved_root(root_alias) else {
        return ActionStatus::Failed {
            error: format!("unknown approved root alias '{root_alias}'"),
        };
    };
    let Some(source) = event.payload.file_path.as_deref() else {
        return ActionStatus::Failed {
            error: String::from("event payload missing file_path for move"),
        };
    };
    match adapters.mover.move_to_approved(source, root_path, subpath) {
        Ok(dest) => ActionStatus::Succeeded {
            detail: format!("moved to {}", dest.display()),
        },
        Err(err) => ActionStatus::Failed {
            error: err.to_string(),
        },
    }
}

fn run_extract_action(
    existing: crate::automation::model::ArchiveExisting,
    delete_archive: bool,
    event: &AutomationEvent,
    adapters: &mut AdapterBundle<'_>,
    now_unix_secs: u64,
    follow_ups: &mut Vec<AutomationEvent>,
) -> ActionStatus {
    let Some(source) = event.payload.file_path.as_deref() else {
        return ActionStatus::Failed {
            error: String::from("event payload missing file_path for extraction"),
        };
    };
    match adapters.extractor.extract(source, existing, delete_archive) {
        Ok(dest) => {
            follow_ups.push(build_extracted_follow_up(
                event,
                dest.clone(),
                now_unix_secs,
            ));
            ActionStatus::Succeeded {
                detail: format!("extracted to {}", dest.display()),
            }
        }
        Err(err) => ActionStatus::Failed {
            error: err.to_string(),
        },
    }
}

fn build_extracted_follow_up(
    parent: &AutomationEvent,
    dest: PathBuf,
    now_unix_secs: u64,
) -> AutomationEvent {
    let mut payload = parent.payload.clone();
    payload.filename = dest.file_name().and_then(|n| n.to_str()).map(str::to_owned);
    payload.file_path = Some(dest);
    AutomationEvent {
        trigger: TriggerKind::FileCompleted,
        dedup_key: format!("extracted:{}:{}", parent.dedup_key, parent.recursion_depth),
        occurred_at_unix_secs: now_unix_secs,
        recursion_depth: parent.recursion_depth.saturating_add(1),
        payload,
    }
}
