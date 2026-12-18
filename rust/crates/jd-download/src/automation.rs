pub mod adapters;
pub mod engine;
pub mod model;
pub mod power;
pub mod queue_bridge;
pub mod scheduler_bridge;
pub mod store;

pub use adapters::{
    AdapterBundle, AdapterError, ApprovedDestinationMover, ArchiveExtractor, DestinationMover,
    FakeQueueController, InertMediaConverter, InertPowerExecutor, LocalArchiveExtractor,
    MediaConverter, Notifier, PowerExecutor, QueueController, RecordingNotifier, WorkState,
};
pub use engine::{
    ActionExecution, ActionStatus, AutomationEngine, DispatchReport, DryRunReport, RuleDryRun,
    RuleExecution, SkipReason,
};
pub use model::{
    ActionSpec, ApprovedRoot, ArchiveExisting, AutomationEvent, ConditionSet, EventPayload,
    ExecutionLimits, FailureFilter, MediaKind, MediaPreset, NotificationUrgency, PowerConsent,
    PowerMode, Rule, RuleSet, SCHEMA_VERSION, SizeBound, TextOp, TextPredicate, TriggerKind,
};
pub use power::{
    CountdownStatus, PowerBlockReason, PowerCountdown, PowerGateDecision, PowerGateInput,
    evaluate_power_gate,
};
pub use queue_bridge::{
    QueueAutomationTracker, event_from_bus_event, low_disk_event, work_state_from_catalog,
};
pub use scheduler_bridge::{ScheduledActionOutcome, ScheduledActionRequest, run_scheduled_action};
pub use store::{
    AuditRecord, AutomationStore, DedupRecord, ExecutionLedger, InFlightRecord,
    PersistedPowerState, RecoveryReport,
};

use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AutomationError {
    #[error("unsupported automation schema version {0}")]
    UnsupportedSchema(u32),
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("rule not found: {0}")]
    RuleNotFound(String),
    #[error("duplicate rule id: {0}")]
    DuplicateRuleId(String),
    #[error("adapter error: {0}")]
    Adapter(#[from] AdapterError),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("storage error: {0}")]
    Io(#[from] io::Error),
}
