use crate::automation::AutomationError;
use crate::automation::model::{PowerMode, Rule, RuleSet, SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const RULES_FILE: &str = "rules.json";
const LEDGER_FILE: &str = "ledger.json";
const LOCK_FILE: &str = "automation.lock";
const MAX_AUDIT_RECORDS: usize = 512;
const MAX_DEDUP_RECORDS: usize = 2048;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DedupRecord {
    pub rule_id: String,
    pub dedup_key: String,
    pub recorded_at_unix_secs: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InFlightRecord {
    pub rule_id: String,
    pub dedup_key: String,
    pub started_at_unix_secs: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PersistedPowerState {
    pub rule_id: String,
    pub mode: PowerMode,
    pub started_at_unix_secs: u64,
    pub countdown_secs: u16,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub timestamp_unix_secs: u64,
    pub rule_id: String,
    pub dedup_key: String,
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ExecutionLedger {
    pub schema_version: u32,
    #[serde(default)]
    pub dedup_entries: Vec<DedupRecord>,
    #[serde(default)]
    pub rate_windows: BTreeMap<String, Vec<u64>>,
    #[serde(default)]
    pub in_flight: Vec<InFlightRecord>,
    #[serde(default)]
    pub pending_power: Option<PersistedPowerState>,
    #[serde(default)]
    pub audit_log: Vec<AuditRecord>,
}

impl Default for ExecutionLedger {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            dedup_entries: Vec::new(),
            rate_windows: BTreeMap::new(),
            in_flight: Vec::new(),
            pending_power: None,
            audit_log: Vec::new(),
        }
    }
}

impl ExecutionLedger {
    #[must_use]
    pub fn is_duplicate(
        &self,
        rule_id: &str,
        dedup_key: &str,
        now_unix_secs: u64,
        window_secs: u64,
    ) -> bool {
        self.dedup_entries.iter().any(|entry| {
            entry.rule_id == rule_id
                && entry.dedup_key == dedup_key
                && now_unix_secs.saturating_sub(entry.recorded_at_unix_secs) <= window_secs
        })
    }

    pub fn record_dedup(&mut self, rule_id: &str, dedup_key: &str, now_unix_secs: u64) {
        self.dedup_entries.push(DedupRecord {
            rule_id: rule_id.to_owned(),
            dedup_key: dedup_key.to_owned(),
            recorded_at_unix_secs: now_unix_secs,
        });
        if self.dedup_entries.len() > MAX_DEDUP_RECORDS {
            let drain = self.dedup_entries.len() - MAX_DEDUP_RECORDS;
            self.dedup_entries.drain(0..drain);
        }
    }

    #[must_use]
    pub fn is_rate_limited(
        &self,
        rule_id: &str,
        now_unix_secs: u64,
        window_secs: u64,
        max_fires: usize,
    ) -> bool {
        let Some(timestamps) = self.rate_windows.get(rule_id) else {
            return false;
        };
        let recent = timestamps
            .iter()
            .filter(|&&ts| now_unix_secs.saturating_sub(ts) < window_secs)
            .count();
        recent >= max_fires
    }

    pub fn record_fire(&mut self, rule_id: &str, now_unix_secs: u64, window_secs: u64) {
        let entry = self.rate_windows.entry(rule_id.to_owned()).or_default();
        entry.retain(|&ts| now_unix_secs.saturating_sub(ts) < window_secs);
        entry.push(now_unix_secs);
    }

    pub fn record_audit(
        &mut self,
        timestamp_unix_secs: u64,
        rule_id: impl Into<String>,
        dedup_key: impl Into<String>,
        status: impl Into<String>,
        detail: impl Into<String>,
    ) {
        self.audit_log.push(AuditRecord {
            timestamp_unix_secs,
            rule_id: rule_id.into(),
            dedup_key: dedup_key.into(),
            status: status.into(),
            detail: detail.into(),
        });
        if self.audit_log.len() > MAX_AUDIT_RECORDS {
            let drain = self.audit_log.len() - MAX_AUDIT_RECORDS;
            self.audit_log.drain(0..drain);
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RecoveryReport {
    pub recovered_in_flight: usize,
    pub aborted_pending_power: bool,
}

#[derive(Clone, Debug)]
pub struct AutomationStore {
    dir: PathBuf,
}

impl AutomationStore {
    pub fn open(state_root: &Path) -> Result<Self, AutomationError> {
        let dir = state_root.join("automation");
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn lock(&self) -> Result<File, AutomationError> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join(LOCK_FILE))?;
        file.lock()?;
        Ok(file)
    }

    pub fn load_rules(&self) -> Result<RuleSet, AutomationError> {
        let _guard = self.lock()?;
        self.load_rules_unlocked()
    }

    fn load_rules_unlocked(&self) -> Result<RuleSet, AutomationError> {
        let path = self.dir.join(RULES_FILE);
        if !path.exists() {
            return Ok(RuleSet::default());
        }
        let raw = fs::read_to_string(&path)?;
        let ruleset: RuleSet = serde_json::from_str(&raw)?;
        ruleset.validate()?;
        Ok(ruleset)
    }

    pub fn save_rules(&self, ruleset: &RuleSet) -> Result<(), AutomationError> {
        ruleset.validate()?;
        let _guard = self.lock()?;
        self.write_json_atomic(RULES_FILE, ruleset)
    }

    pub fn load_ledger(&self) -> Result<ExecutionLedger, AutomationError> {
        let _guard = self.lock()?;
        self.load_ledger_unlocked()
    }

    fn load_ledger_unlocked(&self) -> Result<ExecutionLedger, AutomationError> {
        let path = self.dir.join(LEDGER_FILE);
        if !path.exists() {
            return Ok(ExecutionLedger::default());
        }
        let raw = fs::read_to_string(&path)?;
        let ledger: ExecutionLedger = serde_json::from_str(&raw)?;
        if ledger.schema_version != SCHEMA_VERSION {
            return Err(AutomationError::UnsupportedSchema(ledger.schema_version));
        }
        Ok(ledger)
    }

    pub fn save_ledger(&self, ledger: &ExecutionLedger) -> Result<(), AutomationError> {
        if ledger.schema_version != SCHEMA_VERSION {
            return Err(AutomationError::UnsupportedSchema(ledger.schema_version));
        }
        let _guard = self.lock()?;
        self.write_json_atomic(LEDGER_FILE, ledger)
    }

    pub fn upsert_rule(&self, rule: Rule) -> Result<RuleSet, AutomationError> {
        let _guard = self.lock()?;
        let mut ruleset = self.load_rules_unlocked()?;
        if let Some(existing) = ruleset.rules.iter_mut().find(|r| r.id == rule.id) {
            *existing = rule;
        } else {
            ruleset.rules.push(rule);
        }
        ruleset.validate()?;
        self.write_json_atomic(RULES_FILE, &ruleset)?;
        Ok(ruleset)
    }

    pub fn remove_rule(&self, rule_id: &str) -> Result<RuleSet, AutomationError> {
        let _guard = self.lock()?;
        let mut ruleset = self.load_rules_unlocked()?;
        let before = ruleset.rules.len();
        ruleset.rules.retain(|r| r.id != rule_id);
        if ruleset.rules.len() == before {
            return Err(AutomationError::RuleNotFound(rule_id.to_owned()));
        }
        self.write_json_atomic(RULES_FILE, &ruleset)?;
        Ok(ruleset)
    }

    pub fn set_rule_enabled(
        &self,
        rule_id: &str,
        enabled: bool,
    ) -> Result<RuleSet, AutomationError> {
        let _guard = self.lock()?;
        let mut ruleset = self.load_rules_unlocked()?;
        let rule = ruleset
            .rules
            .iter_mut()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| AutomationError::RuleNotFound(rule_id.to_owned()))?;
        rule.enabled = enabled;
        ruleset.validate()?;
        self.write_json_atomic(RULES_FILE, &ruleset)?;
        Ok(ruleset)
    }

    pub fn recover_on_restart(
        &self,
        now_unix_secs: u64,
    ) -> Result<RecoveryReport, AutomationError> {
        let _guard = self.lock()?;
        let mut ledger = self.load_ledger_unlocked()?;
        let mut report = RecoveryReport::default();
        if !ledger.in_flight.is_empty() {
            let pending = std::mem::take(&mut ledger.in_flight);
            report.recovered_in_flight = pending.len();
            for item in pending {
                ledger.record_dedup(&item.rule_id, &item.dedup_key, now_unix_secs);
                ledger.record_audit(
                    now_unix_secs,
                    item.rule_id,
                    item.dedup_key,
                    "recovered_interrupted",
                    "marked interrupted execution for idempotent recovery",
                );
            }
        }
        if let Some(power) = ledger.pending_power.take() {
            report.aborted_pending_power = true;
            ledger.record_audit(
                now_unix_secs,
                power.rule_id,
                format!("power:{:?}:{}", power.mode, power.started_at_unix_secs),
                "power_aborted_on_restart",
                "aborted pending power countdown after restart (fail closed)",
            );
        }
        if report.recovered_in_flight > 0 || report.aborted_pending_power {
            self.write_json_atomic(LEDGER_FILE, &ledger)?;
        }
        Ok(report)
    }

    fn write_json_atomic<T: Serialize>(
        &self,
        name: &str,
        value: &T,
    ) -> Result<(), AutomationError> {
        let mut temp = NamedTempFile::new_in(&self.dir)?;
        let json = serde_json::to_string_pretty(value)?;
        temp.write_all(json.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(self.dir.join(name))
            .map_err(|err| AutomationError::Io(err.error))?;
        Ok(())
    }
}
