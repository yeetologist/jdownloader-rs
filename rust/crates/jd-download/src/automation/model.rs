use crate::automation::AutomationError;
use crate::events::Failure;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_PATTERN_BYTES: usize = 4096;
pub const MAX_RULES: usize = 256;
pub const MAX_ACTIONS_PER_RULE: usize = 8;
pub const HARD_MAX_RECURSION_DEPTH: u8 = 3;
pub const MIN_COUNTDOWN_SECS: u16 = 5;
pub const MAX_COUNTDOWN_SECS: u16 = 600;
pub const DEFAULT_COUNTDOWN_SECS: u16 = 60;
pub const DEFAULT_EVENT_STALENESS_SECS: u64 = 300;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    #[default]
    None,
    FileCompleted,
    PackageCompleted,
    TransferFailed,
    LowDiskSpace,
    AllWorkDone,
    MediaReady,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextOp {
    Exact,
    #[default]
    Contains,
    StartsWith,
    EndsWith,
    Wildcard,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TextPredicate {
    pub op: TextOp,
    pub pattern: String,
    #[serde(default)]
    pub negate: bool,
    #[serde(default)]
    pub case_sensitive: bool,
}

impl TextPredicate {
    #[must_use]
    pub fn new(op: TextOp, pattern: impl Into<String>) -> Self {
        Self {
            op,
            pattern: pattern.into(),
            negate: false,
            case_sensitive: false,
        }
    }

    pub fn validate(&self) -> Result<(), AutomationError> {
        if self.pattern.is_empty() {
            return Err(AutomationError::Validation(String::from(
                "text predicate pattern must not be empty",
            )));
        }
        if self.pattern.len() > MAX_PATTERN_BYTES {
            return Err(AutomationError::Validation(String::from(
                "text predicate pattern exceeds maximum length",
            )));
        }
        Ok(())
    }

    #[must_use]
    pub fn matches(&self, input: &str) -> bool {
        let raw = if self.case_sensitive {
            match_text(self.op, &self.pattern, input)
        } else {
            let pat = self.pattern.to_lowercase();
            let hay = input.to_lowercase();
            match_text(self.op, &pat, &hay)
        };
        if self.negate { !raw } else { raw }
    }
}

fn match_text(op: TextOp, pattern: &str, input: &str) -> bool {
    match op {
        TextOp::Exact => input == pattern,
        TextOp::Contains => input.contains(pattern),
        TextOp::StartsWith => input.starts_with(pattern),
        TextOp::EndsWith => input.ends_with(pattern),
        TextOp::Wildcard => wildcard_match(pattern, input),
    }
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(star) = star_idx {
            pi = star + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SizeBound {
    #[serde(default)]
    pub min_bytes: Option<u64>,
    #[serde(default)]
    pub max_bytes: Option<u64>,
}

impl SizeBound {
    pub fn validate(self) -> Result<(), AutomationError> {
        if let (Some(min), Some(max)) = (self.min_bytes, self.max_bytes)
            && min > max
        {
            return Err(AutomationError::Validation(String::from(
                "size bound min_bytes must not exceed max_bytes",
            )));
        }
        Ok(())
    }

    #[must_use]
    pub fn matches(self, size: u64) -> bool {
        if self.min_bytes.is_some_and(|min| size < min) {
            return false;
        }
        if self.max_bytes.is_some_and(|max| size > max) {
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureFilter {
    Any,
    Transfer,
    Output,
    Integrity,
    Checkpoint,
}

impl FailureFilter {
    #[must_use]
    pub const fn matches(self, kind: FailureKind) -> bool {
        match self {
            Self::Any => true,
            Self::Transfer => matches!(kind, FailureKind::Transfer),
            Self::Output => matches!(kind, FailureKind::Output),
            Self::Integrity => matches!(kind, FailureKind::Integrity),
            Self::Checkpoint => matches!(kind, FailureKind::Checkpoint),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Transfer,
    Output,
    Integrity,
    Checkpoint,
}

impl From<Failure> for FailureKind {
    fn from(value: Failure) -> Self {
        match value {
            Failure::Transfer => Self::Transfer,
            Failure::Output => Self::Output,
            Failure::Integrity => Self::Integrity,
            Failure::Checkpoint => Self::Checkpoint,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Video,
    Audio,
    Container,
    Subtitle,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConditionSet {
    #[serde(default)]
    pub filename: Option<TextPredicate>,
    #[serde(default)]
    pub package_name: Option<TextPredicate>,
    #[serde(default)]
    pub host: Option<TextPredicate>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub size_bytes: Option<SizeBound>,
    #[serde(default)]
    pub failure_kind: Option<FailureFilter>,
    #[serde(default)]
    pub free_bytes_below: Option<u64>,
    #[serde(default)]
    pub media_kind: Option<MediaKind>,
    #[serde(default)]
    pub require_all_verified_success: bool,
}

impl ConditionSet {
    pub fn validate(&self) -> Result<(), AutomationError> {
        if let Some(p) = &self.filename {
            p.validate()?;
        }
        if let Some(p) = &self.package_name {
            p.validate()?;
        }
        if let Some(p) = &self.host {
            p.validate()?;
        }
        if let Some(bound) = self.size_bytes {
            bound.validate()?;
        }
        for ext in &self.extensions {
            let trimmed = ext.trim().trim_start_matches('.');
            if trimmed.is_empty() || trimmed.len() > 32 || trimmed.contains(['/', '\\', '\0']) {
                return Err(AutomationError::Validation(format!(
                    "invalid extension filter: {ext}"
                )));
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn matches(&self, payload: &EventPayload) -> bool {
        if let Some(pred) = &self.filename
            && !payload.filename.as_deref().is_some_and(|v| pred.matches(v))
        {
            return false;
        }
        if let Some(pred) = &self.package_name
            && !payload
                .package_name
                .as_deref()
                .is_some_and(|v| pred.matches(v))
        {
            return false;
        }
        if let Some(pred) = &self.host
            && !payload.host.as_deref().is_some_and(|v| pred.matches(v))
        {
            return false;
        }
        if !self.extensions.is_empty() {
            let Some(ext) = payload.extension() else {
                return false;
            };
            let matched = self.extensions.iter().any(|allowed| {
                allowed
                    .trim()
                    .trim_start_matches('.')
                    .eq_ignore_ascii_case(ext)
            });
            if !matched {
                return false;
            }
        }
        if let Some(bound) = self.size_bytes
            && !payload.size_bytes.is_some_and(|size| bound.matches(size))
        {
            return false;
        }
        if let Some(filter) = self.failure_kind
            && !payload
                .failure_kind
                .is_some_and(|kind| filter.matches(kind))
        {
            return false;
        }
        if let Some(threshold) = self.free_bytes_below
            && payload
                .available_bytes
                .is_none_or(|avail| avail >= threshold)
        {
            return false;
        }
        if let Some(kind) = self.media_kind
            && payload.media_kind != Some(kind)
        {
            return false;
        }
        if self.require_all_verified_success && !payload.all_verified_success {
            return false;
        }
        true
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationUrgency {
    Low,
    #[default]
    Normal,
    Critical,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveExisting {
    #[default]
    Fail,
    Skip,
    Rename,
}

impl From<ArchiveExisting> for crate::archive::Existing {
    fn from(value: ArchiveExisting) -> Self {
        match value {
            ArchiveExisting::Fail => Self::Fail,
            ArchiveExisting::Skip => Self::Skip,
            ArchiveExisting::Rename => Self::Rename,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaPreset {
    AudioExtractMp3,
    AudioExtractOpus,
    RemuxMp4,
    RemuxMkv,
    NormalizeAac,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerMode {
    #[default]
    Shutdown,
    Logoff,
    Standby,
    Hibernate,
    CloseApp,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionSpec {
    Notify {
        title: String,
        body: String,
        #[serde(default)]
        urgency: NotificationUrgency,
    },
    MoveToApprovedDestination {
        root_alias: String,
        #[serde(default)]
        subpath: Option<String>,
    },
    PauseQueue {
        reason: String,
    },
    ExtractArchive {
        #[serde(default)]
        existing: ArchiveExisting,
        #[serde(default)]
        delete_archive: bool,
    },
    ConvertMediaPreset {
        preset: MediaPreset,
    },
    PowerAction {
        mode: PowerMode,
        #[serde(default = "default_countdown_secs")]
        countdown_secs: u16,
    },
}

const fn default_countdown_secs() -> u16 {
    DEFAULT_COUNTDOWN_SECS
}

impl ActionSpec {
    pub fn validate(&self, approved_roots: &[ApprovedRoot]) -> Result<(), AutomationError> {
        match self {
            Self::Notify { title, body, .. } => {
                if title.trim().is_empty() || body.trim().is_empty() {
                    return Err(AutomationError::Validation(String::from(
                        "notification title and body must not be empty",
                    )));
                }
                if title.len() > 256 || body.len() > 4096 {
                    return Err(AutomationError::Validation(String::from(
                        "notification text exceeds maximum length",
                    )));
                }
            }
            Self::MoveToApprovedDestination {
                root_alias,
                subpath,
            } => {
                if root_alias.trim().is_empty() {
                    return Err(AutomationError::Validation(String::from(
                        "approved destination root_alias must not be empty",
                    )));
                }
                if !approved_roots.iter().any(|r| r.alias == *root_alias) {
                    return Err(AutomationError::Validation(format!(
                        "destination root alias '{root_alias}' is not in approved_roots"
                    )));
                }
                if let Some(sub) = subpath {
                    validate_safe_subpath(sub)?;
                }
            }
            Self::PauseQueue { reason } => {
                if reason.trim().is_empty() || reason.len() > 256 {
                    return Err(AutomationError::Validation(String::from(
                        "pause queue reason must be 1..=256 bytes",
                    )));
                }
            }
            Self::ExtractArchive { .. } | Self::ConvertMediaPreset { .. } => {}
            Self::PowerAction { countdown_secs, .. } => {
                if !(MIN_COUNTDOWN_SECS..=MAX_COUNTDOWN_SECS).contains(countdown_secs) {
                    return Err(AutomationError::Validation(format!(
                        "power countdown must be between {MIN_COUNTDOWN_SECS} and {MAX_COUNTDOWN_SECS} seconds"
                    )));
                }
            }
        }
        Ok(())
    }
}

pub fn validate_safe_subpath(subpath: &str) -> Result<(), AutomationError> {
    if subpath.is_empty() || subpath.contains('\0') {
        return Err(AutomationError::Validation(String::from(
            "destination subpath must be non-empty without NUL bytes",
        )));
    }
    let path = Path::new(subpath);
    if path.is_absolute() {
        return Err(AutomationError::Validation(String::from(
            "destination subpath must be relative",
        )));
    }
    for component in path.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(AutomationError::Validation(String::from(
                "destination subpath must not contain parent or root traversal",
            )));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApprovedRoot {
    pub alias: String,
    pub path: PathBuf,
}

impl ApprovedRoot {
    pub fn validate(&self) -> Result<(), AutomationError> {
        if self.alias.trim().is_empty()
            || self.alias.len() > 64
            || self.alias.contains(['/', '\\', '\0'])
        {
            return Err(AutomationError::Validation(format!(
                "invalid approved root alias '{}'",
                self.alias
            )));
        }
        if !self.path.is_absolute() {
            return Err(AutomationError::Validation(format!(
                "approved root '{}' must be an absolute path",
                self.alias
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PowerConsent {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub consented_at_unix_secs: Option<u64>,
    #[serde(default)]
    pub consent_note: String,
    #[serde(default)]
    pub allowed_modes: Vec<PowerMode>,
    #[serde(default = "default_countdown_secs")]
    pub default_countdown_secs: u16,
    #[serde(default = "default_true")]
    pub disarm_after_trigger: bool,
}

const fn default_true() -> bool {
    true
}

impl Default for PowerConsent {
    fn default() -> Self {
        Self {
            enabled: false,
            consented_at_unix_secs: None,
            consent_note: String::new(),
            allowed_modes: Vec::new(),
            default_countdown_secs: DEFAULT_COUNTDOWN_SECS,
            disarm_after_trigger: true,
        }
    }
}

impl PowerConsent {
    pub fn validate(&self) -> Result<(), AutomationError> {
        if !(MIN_COUNTDOWN_SECS..=MAX_COUNTDOWN_SECS).contains(&self.default_countdown_secs) {
            return Err(AutomationError::Validation(format!(
                "power default_countdown_secs must be in {MIN_COUNTDOWN_SECS}..={MAX_COUNTDOWN_SECS}"
            )));
        }
        if self.enabled && self.consented_at_unix_secs.is_none() {
            return Err(AutomationError::Validation(String::from(
                "enabled power consent requires consented_at_unix_secs",
            )));
        }
        Ok(())
    }

    pub fn grant(
        &mut self,
        modes: Vec<PowerMode>,
        countdown_secs: u16,
        note: String,
        now_unix_secs: u64,
    ) -> Result<(), AutomationError> {
        if modes.is_empty() {
            return Err(AutomationError::Validation(String::from(
                "power consent requires at least one allowed mode",
            )));
        }
        if !(MIN_COUNTDOWN_SECS..=MAX_COUNTDOWN_SECS).contains(&countdown_secs) {
            return Err(AutomationError::Validation(format!(
                "power countdown must be in {MIN_COUNTDOWN_SECS}..={MAX_COUNTDOWN_SECS}"
            )));
        }
        self.enabled = true;
        self.consented_at_unix_secs = Some(now_unix_secs);
        self.consent_note = note;
        self.allowed_modes = modes;
        self.default_countdown_secs = countdown_secs;
        Ok(())
    }

    pub fn revoke(&mut self) {
        self.enabled = false;
        self.consented_at_unix_secs = None;
        self.allowed_modes.clear();
        self.consent_note.clear();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ExecutionLimits {
    pub max_recursion_depth: u8,
    pub max_actions_per_event: usize,
    pub rate_limit_max_fires: usize,
    pub rate_limit_window_secs: u64,
    pub dedup_window_secs: u64,
    pub max_event_staleness_secs: u64,
}

impl Default for ExecutionLimits {
    fn default() -> Self {
        Self {
            max_recursion_depth: 2,
            max_actions_per_event: 16,
            rate_limit_max_fires: 10,
            rate_limit_window_secs: 60,
            dedup_window_secs: 300,
            max_event_staleness_secs: DEFAULT_EVENT_STALENESS_SECS,
        }
    }
}

impl ExecutionLimits {
    pub fn validate(self) -> Result<(), AutomationError> {
        if self.max_recursion_depth > HARD_MAX_RECURSION_DEPTH {
            return Err(AutomationError::Validation(format!(
                "max_recursion_depth cannot exceed {HARD_MAX_RECURSION_DEPTH}"
            )));
        }
        if self.max_actions_per_event == 0 || self.max_actions_per_event > 64 {
            return Err(AutomationError::Validation(String::from(
                "max_actions_per_event must be in 1..=64",
            )));
        }
        if self.rate_limit_max_fires == 0 || self.rate_limit_window_secs == 0 {
            return Err(AutomationError::Validation(String::from(
                "rate limit max fires and window must be positive",
            )));
        }
        if self.dedup_window_secs == 0 {
            return Err(AutomationError::Validation(String::from(
                "dedup_window_secs must be positive",
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub trigger: TriggerKind,
    #[serde(default)]
    pub conditions: ConditionSet,
    pub actions: Vec<ActionSpec>,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: false,
            trigger: TriggerKind::None,
            conditions: ConditionSet::default(),
            actions: Vec::new(),
        }
    }
}

impl Rule {
    pub fn validate(&self, approved_roots: &[ApprovedRoot]) -> Result<(), AutomationError> {
        if self.id.trim().is_empty() || self.id.len() > 64 {
            return Err(AutomationError::Validation(String::from(
                "rule id must be 1..=64 bytes",
            )));
        }
        if self.name.trim().is_empty() || self.name.len() > 128 {
            return Err(AutomationError::Validation(String::from(
                "rule name must be 1..=128 bytes",
            )));
        }
        self.conditions.validate()?;
        if self.actions.is_empty() || self.actions.len() > MAX_ACTIONS_PER_RULE {
            return Err(AutomationError::Validation(format!(
                "rule '{}' must have 1..={MAX_ACTIONS_PER_RULE} actions",
                self.id
            )));
        }
        for action in &self.actions {
            action.validate(approved_roots)?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RuleSet {
    pub schema_version: u32,
    #[serde(default)]
    pub limits: ExecutionLimits,
    #[serde(default)]
    pub power_consent: PowerConsent,
    #[serde(default)]
    pub approved_roots: Vec<ApprovedRoot>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Default for RuleSet {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            limits: ExecutionLimits::default(),
            power_consent: PowerConsent::default(),
            approved_roots: Vec::new(),
            rules: Vec::new(),
        }
    }
}

impl RuleSet {
    pub fn validate(&self) -> Result<(), AutomationError> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(AutomationError::UnsupportedSchema(self.schema_version));
        }
        self.limits.validate()?;
        self.power_consent.validate()?;
        if self.rules.len() > MAX_RULES {
            return Err(AutomationError::Validation(format!(
                "rule count exceeds maximum {MAX_RULES}"
            )));
        }
        let mut root_aliases = HashSet::new();
        for root in &self.approved_roots {
            root.validate()?;
            if !root_aliases.insert(root.alias.as_str()) {
                return Err(AutomationError::Validation(format!(
                    "duplicate approved root alias '{}'",
                    root.alias
                )));
            }
        }
        let mut rule_ids = HashSet::new();
        for rule in &self.rules {
            if !rule_ids.insert(rule.id.as_str()) {
                return Err(AutomationError::DuplicateRuleId(rule.id.clone()));
            }
            rule.validate(&self.approved_roots)?;
        }
        Ok(())
    }

    #[must_use]
    pub fn find_approved_root(&self, alias: &str) -> Option<&Path> {
        self.approved_roots
            .iter()
            .find(|root| root.alias == alias)
            .map(|root| root.path.as_path())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct EventPayload {
    #[serde(default)]
    pub job_id: Option<u64>,
    #[serde(default)]
    pub file_path: Option<PathBuf>,
    #[serde(default)]
    pub filename: Option<String>,
    #[serde(default)]
    pub package_name: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub size_bytes: Option<u64>,
    #[serde(default)]
    pub failure_kind: Option<FailureKind>,
    #[serde(default)]
    pub available_bytes: Option<u64>,
    #[serde(default)]
    pub needed_bytes: Option<u64>,
    #[serde(default)]
    pub media_kind: Option<MediaKind>,
    #[serde(default)]
    pub all_verified_success: bool,
}

impl EventPayload {
    #[must_use]
    pub fn extension(&self) -> Option<&str> {
        self.filename
            .as_deref()
            .and_then(|name| Path::new(name).extension())
            .or_else(|| self.file_path.as_deref().and_then(Path::extension))
            .and_then(|ext| ext.to_str())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AutomationEvent {
    pub trigger: TriggerKind,
    pub dedup_key: String,
    pub occurred_at_unix_secs: u64,
    #[serde(default)]
    pub recursion_depth: u8,
    #[serde(default)]
    pub payload: EventPayload,
}
