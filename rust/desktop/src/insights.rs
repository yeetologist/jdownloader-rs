pub mod diagnostics;
pub mod history;
pub mod profiles;

use crate::{App, Message, cli::Cli};
use iced::Task;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Insights {
    pub history: history::State,
    pub diagnostics: diagnostics::State,
    pub profiles: profiles::State,
}

#[derive(Clone)]
pub enum Msg {
    History(history::Msg),
    Diagnostics(diagnostics::Msg),
    Profiles(profiles::Msg),
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct HistoryRecordDto {
    pub id: u64,
    pub job_id: u64,
    pub state: String,
    pub completed_at_ms: u64,
    pub provider: String,
    pub package: Option<String>,
    pub filename: String,
    pub destination: PathBuf,
    pub sanitized_source: String,
    pub size_bytes: Option<u64>,
    pub integrity: String,
    pub digest: Option<String>,
    pub provider_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct DuplicateMatchDto {
    pub reference: String,
    pub tier: String,
    pub key: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct WeakHintDto {
    pub reference: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct HistoryItemDto {
    pub record: HistoryRecordDto,
    pub presence: String,
    #[serde(default)]
    pub duplicates: Vec<DuplicateMatchDto>,
    #[serde(default)]
    pub weak_hints: Vec<WeakHintDto>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
pub struct HistoryQueryDto {
    pub total_records: usize,
    pub matched_count: usize,
    pub items: Vec<HistoryItemDto>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct RetentionPolicyDto {
    pub version: u8,
    pub mode: String,
    pub max_entries: Option<usize>,
    pub max_age_days: Option<u32>,
    #[serde(default)]
    pub completed_only: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct HostPolicyDto {
    pub host_pattern: String,
    pub enabled: bool,
    pub speed_bps: Option<u64>,
    pub max_simultaneous: Option<usize>,
    pub max_connections: Option<usize>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct SpeedProfileDto {
    pub name: String,
    pub global_speed_bps: Option<u64>,
    pub max_jobs: Option<usize>,
    pub max_per_host: Option<usize>,
    pub max_connections: Option<usize>,
    #[serde(default)]
    pub host_policies: Vec<HostPolicyDto>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
pub struct ProfileStoreDto {
    pub version: u8,
    pub active: Option<String>,
    #[serde(default)]
    pub profiles: Vec<SpeedProfileDto>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct VolumeOverviewDto {
    pub volume_id: String,
    pub sample_path: PathBuf,
    pub available_bytes: u64,
    pub forced_free_bytes: u64,
    pub known_download_remaining_bytes: u64,
    pub already_staged_bytes: u64,
    pub unknown_size_jobs: usize,
    pub extraction_estimate_bytes: u64,
    pub active_reservation_bytes: u64,
    pub total_required_bytes: u64,
    pub projected_free_bytes: u64,
    pub shortage_bytes: u64,
    pub job_count: usize,
    pub extraction_count: usize,
    pub status: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
pub struct DiskOverviewDto {
    pub forced_free_bytes: u64,
    #[serde(default)]
    pub volumes: Vec<VolumeOverviewDto>,
    pub total_unknown_size_jobs: usize,
    pub total_known_required_bytes: u64,
    pub total_extraction_estimate_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct HostCooldownDto {
    pub host: String,
    pub cause: String,
    pub meaningful_cause: String,
    pub remaining_secs: u64,
    pub until_ms: u64,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize)]
pub struct TroubleshootItemDto {
    pub job_id: u64,
    pub filename: String,
    pub provider: String,
    pub host: String,
    pub sanitized_source: String,
    pub engine_status: String,
    pub category: String,
    pub detail: String,
    pub meaningful_cause: String,
    pub wait_scope: Option<String>,
    pub cooldown_remaining_secs: Option<u64>,
    pub cooldown_until_ms: Option<u64>,
    pub retries: u32,
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub routing: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
pub struct TroubleshootSummaryDto {
    pub generated_at_ms: u64,
    #[serde(default)]
    pub items: Vec<TroubleshootItemDto>,
    #[serde(default)]
    pub host_cooldowns: Vec<HostCooldownDto>,
}

impl App {
    pub fn insights_update(&mut self, msg: Msg) -> Task<Message> {
        match msg {
            Msg::History(m) => self.insights_history_update(m),
            Msg::Diagnostics(m) => self.insights_diagnostics_update(m),
            Msg::Profiles(m) => self.insights_profiles_update(m),
        }
    }

    pub fn load_insights_for_tab(&mut self, tab: crate::model::Tab) -> Task<Message> {
        match tab {
            crate::model::Tab::Activity => self.insights_history_load(),
            crate::model::Tab::Logs => self.insights_diagnostics_load(),
            crate::model::Tab::Settings => self.insights_profiles_load(),
            _ => Task::none(),
        }
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    if bytes >= GIB {
        let whole = bytes / GIB;
        let frac = (bytes % GIB) * 100 / GIB;
        format!("{whole}.{frac:02} GiB")
    } else if bytes >= MIB {
        let whole = bytes / MIB;
        let frac = (bytes % MIB) * 10 / MIB;
        format!("{whole}.{frac} MiB")
    } else if bytes >= KIB {
        let whole = bytes / KIB;
        let frac = (bytes % KIB) * 10 / KIB;
        format!("{whole}.{frac} KiB")
    } else {
        format!("{bytes} B")
    }
}

pub fn format_countdown(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m {s:02}s")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

pub fn safe_reveal_target(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        Some(path.to_path_buf())
    } else {
        path.parent().filter(|p| p.exists()).map(Path::to_path_buf)
    }
}

pub async fn run_cli(cli: Cli, args: Vec<String>) -> Result<String, crate::cli::Error> {
    cli.insights(&args).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_history_disk_profiles_and_troubleshoot_json() {
        let h: HistoryQueryDto = serde_json::from_str(
            r#"{"total_records":1,"matched_count":1,"items":[{"record":{"id":1,"job_id":7,"state":"completed","completed_at_ms":1000,"provider":"direct","package":"Pkg","filename":"a.bin","destination":"/tmp/a.bin","sanitized_source":"https://example.test/a.bin","size_bytes":512,"integrity":"verified-sha256","digest":null,"provider_id":null},"presence":"present","duplicates":[],"weak_hints":[]}]}"#,
        )
        .unwrap_or_default();
        assert_eq!(h.matched_count, 1);
        assert_eq!(h.items[0].record.job_id, 7);

        let d: DiskOverviewDto = serde_json::from_str(
            r#"{"forced_free_bytes":134217728,"volumes":[],"total_unknown_size_jobs":2,"total_known_required_bytes":134217728,"total_extraction_estimate_bytes":0}"#,
        )
        .unwrap_or_default();
        assert_eq!(d.total_unknown_size_jobs, 2);

        assert_eq!(format_countdown(3661), "1h 01m 01s");
        assert_eq!(format_countdown(75), "1m 15s");
        assert_eq!(format_countdown(9), "9s");
    }

    #[tokio::test]
    #[ignore = "requires JD_DESKTOP_TEST_CLI"]
    async fn desktop_cli_roundtrips_history_profiles_disk_and_troubleshoot() {
        let Ok(bin) = std::env::var("JD_DESKTOP_TEST_CLI") else {
            return;
        };
        let Ok(dir) = tempfile::tempdir() else {
            return;
        };
        let cli = Cli::with_program(PathBuf::from(bin), dir.path().to_path_buf());

        let save = cli
            .insights(&[
                String::from("profile"),
                String::from("save"),
                String::from("Night"),
                String::from("--speed"),
                String::from("200KB/s"),
                String::from("--jobs"),
                String::from("10"),
            ])
            .await;
        assert!(save.is_ok());

        let list = cli
            .insights(&[
                String::from("profile"),
                String::from("list"),
                String::from("--json"),
            ])
            .await;
        assert!(list.is_ok());
        let parsed: ProfileStoreDto =
            serde_json::from_str(&list.unwrap_or_default()).unwrap_or_default();
        assert_eq!(parsed.profiles.len(), 1);
        assert_eq!(parsed.profiles[0].name, "Night");

        let disk = cli
            .insights(&[String::from("disk"), String::from("--json")])
            .await;
        assert!(disk.is_ok());
        let disk_dto: DiskOverviewDto =
            serde_json::from_str(&disk.unwrap_or_default()).unwrap_or_default();
        assert_eq!(disk_dto.volumes.len(), 1);

        let tr = cli
            .insights(&[String::from("troubleshoot"), String::from("--json")])
            .await;
        assert!(tr.is_ok());

        let hist = cli
            .insights(&[String::from("history"), String::from("--json")])
            .await;
        assert!(hist.is_ok());
    }
}
