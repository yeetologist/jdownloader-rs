mod archive;
mod parse;
mod safety;
mod store;

pub use archive::ZipBounds;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictPolicy {
    Skip,
    Rename,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExistingFileConfirmation {
    KeepExisting,
    Skip,
    Rename,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExcludedCategory {
    Credentials,
    ProtectedUrl,
    TemporarySignedUrl,
    UnsafePath,
    Script,
    PartialState,
    UnsupportedScheme,
    InvalidUrl,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HashAlgorithm {
    Sha256,
    Sha512,
    Sha1,
    Md5,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterMatchType {
    Contains,
    ContainsNot,
    Equals,
    EqualsNot,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailurePoint {
    AfterPackages,
    AfterJobs,
    AfterInbox,
    AfterSettings,
    BeforeCommit,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DestinationMapping {
    pub from_prefix: String,
    pub to_dir: PathBuf,
}

#[derive(Clone, Debug)]
pub struct ImportOptions {
    pub mappings: Vec<DestinationMapping>,
    pub fallback_root: Option<PathBuf>,
    pub conflict_policy: ConflictPolicy,
    pub apply_preferences: bool,
    pub require_confirmations: bool,
    pub confirmations: BTreeMap<PathBuf, ExistingFileConfirmation>,
    pub zip_bounds: ZipBounds,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            mappings: Vec::new(),
            fallback_root: None,
            conflict_policy: ConflictPolicy::Skip,
            apply_preferences: false,
            require_confirmations: true,
            confirmations: BTreeMap::new(),
            zip_bounds: ZipBounds::default(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyHashInfo {
    pub algorithm: HashAlgorithm,
    pub hex: String,
    pub trustworthy: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExistingFileStatus {
    Absent,
    VerifiedHashMatch {
        algorithm: HashAlgorithm,
        hex: String,
        existing_size: u64,
    },
    HashMismatchRequiresConfirmation {
        algorithm: HashAlgorithm,
        expected_hex: String,
        actual_hex: String,
        existing_size: u64,
    },
    UncertainMatchRequiresConfirmation {
        existing_size: u64,
        reason: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExcludedItem {
    pub category: ExcludedCategory,
    pub source: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnsupportedField {
    pub source: String,
    pub field: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConflictItem {
    pub kind: String,
    pub key: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedPackage {
    pub name: String,
    pub raw_folder: String,
    pub folder: PathBuf,
    pub priority: i32,
    pub comment: Option<String>,
    pub already_exists: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedDownloadJob {
    pub package_name: String,
    pub url: String,
    pub filename: String,
    pub output: PathBuf,
    pub priority: i32,
    pub size: Option<u64>,
    pub enabled: bool,
    pub sha256_hex: Option<String>,
    pub hash_info: Option<LegacyHashInfo>,
    pub existing_file: ExistingFileStatus,
    pub duplicate_in_store: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedInboxLink {
    pub package_name: String,
    pub url: String,
    pub filename: String,
    pub enabled: bool,
    pub size: Option<u64>,
    pub duplicate_in_store: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegexCondition {
    pub pattern: String,
    pub use_regex: bool,
    pub match_type: FilterMatchType,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportedPackagizerRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub stop_after: bool,
    pub filename_filter: Option<RegexCondition>,
    pub hoster_filter: Option<RegexCondition>,
    pub source_filter: Option<RegexCondition>,
    pub package_name: Option<String>,
    pub download_destination: Option<String>,
    pub priority: Option<i32>,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportedFilterRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub accept: bool,
    pub filename_filter: Option<RegexCondition>,
    pub hoster_filter: Option<RegexCondition>,
    pub source_filter: Option<RegexCondition>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportedPreferences {
    pub default_download_folder: Option<String>,
    pub mapped_download_folder: Option<PathBuf>,
    pub max_simultaneous_downloads: Option<u16>,
    pub max_downloads_per_host: Option<u16>,
    pub max_chunks_per_file: Option<u16>,
    pub download_speed_limit_bytes: Option<u64>,
    pub hash_check_enabled: Option<bool>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ImportCounts {
    pub packages: usize,
    pub download_jobs: usize,
    pub inbox_links: usize,
    pub packagizer_rules: usize,
    pub filter_rules: usize,
    pub excluded: usize,
    pub unsupported_fields: usize,
    pub duplicates_and_conflicts: usize,
    pub verified_existing_files: usize,
    pub confirmations_required: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportPreview {
    pub source_path: PathBuf,
    pub source_fingerprint: String,
    pub already_imported_fingerprint: bool,
    pub counts: ImportCounts,
    pub packages: Vec<PlannedPackage>,
    pub download_jobs: Vec<PlannedDownloadJob>,
    pub inbox_links: Vec<PlannedInboxLink>,
    pub packagizer_rules: Vec<ImportedPackagizerRule>,
    pub filter_rules: Vec<ImportedFilterRule>,
    pub preferences: Option<ImportedPreferences>,
    pub excluded_items: Vec<ExcludedItem>,
    pub unsupported_fields: Vec<UnsupportedField>,
    pub conflicts: Vec<ConflictItem>,
}

impl ImportPreview {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "source_path": self.source_path.display().to_string(),
            "source_fingerprint": self.source_fingerprint,
            "already_imported_fingerprint": self.already_imported_fingerprint,
            "counts": {
                "packages": self.counts.packages,
                "download_jobs": self.counts.download_jobs,
                "inbox_links": self.counts.inbox_links,
                "packagizer_rules": self.counts.packagizer_rules,
                "filter_rules": self.counts.filter_rules,
                "excluded": self.counts.excluded,
                "unsupported_fields": self.counts.unsupported_fields,
                "duplicates_and_conflicts": self.counts.duplicates_and_conflicts,
                "verified_existing_files": self.counts.verified_existing_files,
                "confirmations_required": self.counts.confirmations_required,
            },
            "packages": self.packages.iter().map(|p| json!({
                "name": p.name,
                "raw_folder": p.raw_folder,
                "folder": p.folder.display().to_string(),
                "priority": p.priority,
                "already_exists": p.already_exists,
            })).collect::<Vec<_>>(),
            "download_jobs": self.download_jobs.iter().map(|j| json!({
                "package_name": j.package_name,
                "url": j.url,
                "filename": j.filename,
                "output": j.output.display().to_string(),
                "priority": j.priority,
                "size": j.size,
                "enabled": j.enabled,
                "duplicate_in_store": j.duplicate_in_store,
                "existing_file": format!("{:?}", j.existing_file),
            })).collect::<Vec<_>>(),
            "inbox_links": self.inbox_links.iter().map(|l| json!({
                "package_name": l.package_name,
                "url": l.url,
                "filename": l.filename,
                "enabled": l.enabled,
                "duplicate_in_store": l.duplicate_in_store,
            })).collect::<Vec<_>>(),
            "excluded_items": self.excluded_items.iter().map(|e| json!({
                "category": format!("{:?}", e.category),
                "source": e.source,
                "reason": e.reason,
            })).collect::<Vec<_>>(),
            "unsupported_fields": self.unsupported_fields.iter().map(|u| json!({
                "source": u.source,
                "field": u.field,
                "reason": u.reason,
            })).collect::<Vec<_>>(),
            "conflicts": self.conflicts.iter().map(|c| json!({
                "kind": c.kind,
                "key": c.key,
                "reason": c.reason,
            })).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApplyReport {
    pub run_id: String,
    pub source_fingerprint: String,
    pub packages_imported: usize,
    pub jobs_imported: usize,
    pub inbox_links_imported: usize,
    pub rules_imported: usize,
    pub settings_applied: bool,
    pub skipped_duplicates: usize,
    pub excluded_count: usize,
}

impl ApplyReport {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "run_id": self.run_id,
            "source_fingerprint": self.source_fingerprint,
            "packages_imported": self.packages_imported,
            "jobs_imported": self.jobs_imported,
            "inbox_links_imported": self.inbox_links_imported,
            "rules_imported": self.rules_imported,
            "settings_applied": self.settings_applied,
            "skipped_duplicates": self.skipped_duplicates,
            "excluded_count": self.excluded_count,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RollbackReport {
    pub run_id: String,
    pub jobs_removed: usize,
    pub packages_removed: usize,
    pub inbox_links_removed: usize,
    pub rules_removed: usize,
    pub settings_restored: bool,
}

impl RollbackReport {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "run_id": self.run_id,
            "jobs_removed": self.jobs_removed,
            "packages_removed": self.packages_removed,
            "inbox_links_removed": self.inbox_links_removed,
            "rules_removed": self.rules_removed,
            "settings_restored": self.settings_restored,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportHistoryEntry {
    pub run_id: String,
    pub schema_version: i64,
    pub source_fingerprint: String,
    pub source_path: String,
    pub applied_at_ms: i64,
    pub status: String,
    pub summary_json: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredRule {
    pub id: String,
    pub run_id: String,
    pub rule_kind: String,
    pub name: String,
    pub enabled: bool,
    pub rule_json: String,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Error {
    SourceNotFound,
    UnsafeSourcePath,
    UnsupportedSourceFile(String),
    InvalidArchive,
    UnsafeArchiveEntry(String),
    ArchiveLimitExceeded(&'static str),
    InvalidJson,
    InvalidStateDir,
    InvalidSchema,
    Database,
    Io,
    StoreOperation(&'static str),
    ConfirmationRequired(Vec<String>),
    RunNotFound(String),
    AlreadyRolledBack(String),
    InjectedFailure(FailurePoint),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SourceNotFound => f.write_str("explicit legacy import source path not found"),
            Self::UnsafeSourcePath => {
                f.write_str("legacy import source path is unsafe or a symlink")
            }
            Self::UnsupportedSourceFile(name) => {
                write!(f, "unsupported legacy source file: {name}")
            }
            Self::InvalidArchive => f.write_str("invalid or empty legacy ZIP archive"),
            Self::UnsafeArchiveEntry(name) => write!(f, "unsafe archive entry path: {name}"),
            Self::ArchiveLimitExceeded(msg) => write!(f, "archive bound exceeded: {msg}"),
            Self::InvalidJson => f.write_str("invalid JSON in legacy source"),
            Self::InvalidStateDir => f.write_str("invalid state directory path"),
            Self::InvalidSchema => f.write_str("unsupported legacy import schema version"),
            Self::Database => f.write_str("legacy import database error"),
            Self::Io => f.write_str("filesystem I/O error during legacy import"),
            Self::StoreOperation(msg) => write!(f, "store operation failed: {msg}"),
            Self::ConfirmationRequired(paths) => write!(
                f,
                "manual confirmation required for {} existing file(s): {}",
                paths.len(),
                paths.join(", ")
            ),
            Self::RunNotFound(id) => write!(f, "import run not found: {id}"),
            Self::AlreadyRolledBack(id) => write!(f, "import run already rolled back: {id}"),
            Self::InjectedFailure(point) => write!(f, "injected failure at {point:?}"),
        }
    }
}

impl std::error::Error for Error {}

pub async fn preview(
    source_copy: &Path,
    state_dir: &Path,
    options: &ImportOptions,
) -> Result<ImportPreview, Error> {
    let discovered = archive::discover_explicit_copy(source_copy)?;
    let existing = store::inspect_existing_stores(state_dir).await?;
    let mut out = ImportPreview {
        source_path: source_copy.to_path_buf(),
        source_fingerprint: discovered.source_fingerprint.clone(),
        already_imported_fingerprint: existing
            .prior_fingerprints
            .contains(&discovered.source_fingerprint),
        counts: ImportCounts::default(),
        packages: Vec::new(),
        download_jobs: Vec::new(),
        inbox_links: Vec::new(),
        packagizer_rules: Vec::new(),
        filter_rules: Vec::new(),
        preferences: None,
        excluded_items: discovered.excluded_files,
        unsupported_fields: Vec::new(),
        conflicts: Vec::new(),
    };

    if let Some(dl_path) = discovered.download_list.as_deref() {
        let entries = archive::read_bounded_zip(dl_path, &options.zip_bounds)?;
        let parsed = parse::parse_download_list(&entries)?;
        plan_download_list(parsed, options, &existing, &mut out);
    }
    if let Some(lc_path) = discovered.link_collector.as_deref() {
        let entries = archive::read_bounded_zip(lc_path, &options.zip_bounds)?;
        let parsed = parse::parse_link_collector(&entries)?;
        plan_link_collector(parsed, &existing, &mut out);
    }
    if let Some(pr_path) = discovered.packagizer_rules.as_deref() {
        let bytes = archive::read_bounded_json_file(pr_path)?;
        let (rules, unsup) = parse::parse_packagizer_rules(&bytes)?;
        out.unsupported_fields.extend(unsup);
        for rule in rules {
            if existing.rule_ids.contains(&rule.id) {
                out.conflicts.push(ConflictItem {
                    kind: "packagizer_rule".to_owned(),
                    key: rule.id.clone(),
                    reason: "rule ID already imported".to_owned(),
                });
            }
            out.packagizer_rules.push(rule);
        }
    }
    if let Some(fr_path) = discovered.filter_rules.as_deref() {
        let bytes = archive::read_bounded_json_file(fr_path)?;
        let (rules, unsup) = parse::parse_filter_rules(&bytes)?;
        out.unsupported_fields.extend(unsup);
        for rule in rules {
            if existing.rule_ids.contains(&rule.id) {
                out.conflicts.push(ConflictItem {
                    kind: "filter_rule".to_owned(),
                    key: rule.id.clone(),
                    reason: "filter rule ID already imported".to_owned(),
                });
            }
            out.filter_rules.push(rule);
        }
    }
    if let Some(gs_path) = discovered.general_settings.as_deref() {
        let bytes = archive::read_bounded_json_file(gs_path)?;
        let (mut prefs, unsup) = parse::parse_general_settings(&bytes)?;
        out.unsupported_fields.extend(unsup);
        if let Some(raw_dir) = prefs.default_download_folder.as_deref() {
            match safety::map_and_validate_folder(
                raw_dir,
                None,
                &options.mappings,
                options.fallback_root.as_deref(),
            ) {
                Ok(mapped) => prefs.mapped_download_folder = Some(mapped),
                Err(reason) => out.excluded_items.push(ExcludedItem {
                    category: ExcludedCategory::UnsafePath,
                    source: "GeneralSettings.defaultdownloadfolder".to_owned(),
                    reason,
                }),
            }
        }
        out.preferences = Some(prefs);
    }
    tally_counts(&mut out);
    Ok(out)
}

fn plan_download_list(
    parsed: parse::ParsedDownloadList,
    options: &ImportOptions,
    existing: &store::ExistingStoreState,
    out: &mut ImportPreview,
) {
    out.unsupported_fields.extend(parsed.unsupported_fields);
    out.excluded_items.extend(parsed.excluded_items);
    let mut seen_urls = HashSet::new();
    for pkg in parsed.packages {
        let folder = match safety::map_and_validate_folder(
            &pkg.raw_folder,
            parsed.root_path.as_deref(),
            &options.mappings,
            options.fallback_root.as_deref(),
        ) {
            Ok(path) => path,
            Err(reason) => {
                out.excluded_items.push(ExcludedItem {
                    category: ExcludedCategory::UnsafePath,
                    source: format!("downloadList.package.{}", pkg.name),
                    reason,
                });
                continue;
            }
        };
        let already_exists = existing.package_names.contains(&pkg.name);
        if already_exists {
            out.conflicts.push(ConflictItem {
                kind: "package".to_owned(),
                key: pkg.name.clone(),
                reason: "package name already exists in packages.db".to_owned(),
            });
        }
        out.packages.push(PlannedPackage {
            name: pkg.name.clone(),
            raw_folder: pkg.raw_folder,
            folder: folder.clone(),
            priority: pkg.priority,
            comment: pkg.comment,
            already_exists,
        });
        for link in pkg.links {
            plan_download_link(&pkg.name, &folder, link, existing, &mut seen_urls, out);
        }
    }
}

fn plan_download_link(
    pkg_name: &str,
    folder: &Path,
    link: parse::ParsedDownloadLink,
    existing: &store::ExistingStoreState,
    seen_urls: &mut HashSet<String>,
    out: &mut ImportPreview,
) {
    if link.has_partial_state {
        out.excluded_items.push(ExcludedItem {
            category: ExcludedCategory::PartialState,
            source: format!("{pkg_name}/{}", link.filename),
            reason: "unsupported partial chunkProgress or resumed bytes excluded".to_owned(),
        });
        return;
    }
    let safe_url = match safety::check_url(&link.raw_url) {
        safety::UrlCheck::Safe(u) => u,
        safety::UrlCheck::Excluded(cat, reason) => {
            out.excluded_items.push(ExcludedItem {
                category: cat,
                source: format!("{pkg_name}/{}", link.filename),
                reason,
            });
            return;
        }
    };
    if !seen_urls.insert(safe_url.clone()) {
        out.conflicts.push(ConflictItem {
            kind: "download_job".to_owned(),
            key: safe_url,
            reason: "duplicate URL within legacy download list".to_owned(),
        });
        return;
    }
    let output = folder.join(&link.filename);
    let duplicate_in_store =
        existing.catalog_urls.contains(&safe_url) || existing.catalog_outputs.contains(&output);
    if duplicate_in_store {
        out.conflicts.push(ConflictItem {
            kind: "download_job".to_owned(),
            key: output.display().to_string(),
            reason: "URL or destination already exists in catalog.db".to_owned(),
        });
    }
    let existing_file = safety::verify_existing_file(&output, link.size, link.hash_info.as_ref());
    if matches!(
        existing_file,
        ExistingFileStatus::UncertainMatchRequiresConfirmation { .. }
            | ExistingFileStatus::HashMismatchRequiresConfirmation { .. }
    ) {
        out.conflicts.push(ConflictItem {
            kind: "existing_file".to_owned(),
            key: output.display().to_string(),
            reason: "existing file requires manual confirmation".to_owned(),
        });
    }
    let sha256_hex = link
        .hash_info
        .as_ref()
        .filter(|h| h.trustworthy && h.algorithm == HashAlgorithm::Sha256)
        .map(|h| h.hex.clone());
    out.download_jobs.push(PlannedDownloadJob {
        package_name: pkg_name.to_owned(),
        url: safe_url,
        filename: link.filename,
        output,
        priority: link.priority,
        size: link.size,
        enabled: link.enabled,
        sha256_hex,
        hash_info: link.hash_info,
        existing_file,
        duplicate_in_store,
    });
}

fn plan_link_collector(
    parsed: parse::ParsedLinkCollector,
    existing: &store::ExistingStoreState,
    out: &mut ImportPreview,
) {
    out.unsupported_fields.extend(parsed.unsupported_fields);
    out.excluded_items.extend(parsed.excluded_items);
    let mut seen_urls = HashSet::new();
    for pkg in parsed.packages {
        for link in pkg.links {
            let safe_url = match safety::check_url(&link.raw_url) {
                safety::UrlCheck::Safe(u) => u,
                safety::UrlCheck::Excluded(cat, reason) => {
                    out.excluded_items.push(ExcludedItem {
                        category: cat,
                        source: format!("{}/{}", pkg.name, link.filename),
                        reason,
                    });
                    continue;
                }
            };
            if !seen_urls.insert(safe_url.clone()) {
                out.conflicts.push(ConflictItem {
                    kind: "inbox_link".to_owned(),
                    key: safe_url,
                    reason: "duplicate URL within legacy LinkGrabber list".to_owned(),
                });
                continue;
            }
            let duplicate_in_store = existing.inbox_urls.contains(&safe_url);
            if duplicate_in_store {
                out.conflicts.push(ConflictItem {
                    kind: "inbox_link".to_owned(),
                    key: safe_url.clone(),
                    reason: "URL already exists in links.db".to_owned(),
                });
            }
            out.inbox_links.push(PlannedInboxLink {
                package_name: pkg.name.clone(),
                url: safe_url,
                filename: link.filename,
                enabled: link.enabled,
                size: link.size,
                duplicate_in_store,
            });
        }
    }
}

fn tally_counts(out: &mut ImportPreview) {
    out.counts = ImportCounts {
        packages: out.packages.len(),
        download_jobs: out.download_jobs.len(),
        inbox_links: out.inbox_links.len(),
        packagizer_rules: out.packagizer_rules.len(),
        filter_rules: out.filter_rules.len(),
        excluded: out.excluded_items.len(),
        unsupported_fields: out.unsupported_fields.len(),
        duplicates_and_conflicts: out.conflicts.len(),
        verified_existing_files: out
            .download_jobs
            .iter()
            .filter(|j| {
                matches!(
                    j.existing_file,
                    ExistingFileStatus::VerifiedHashMatch { .. }
                )
            })
            .count(),
        confirmations_required: out
            .download_jobs
            .iter()
            .filter(|j| {
                matches!(
                    j.existing_file,
                    ExistingFileStatus::UncertainMatchRequiresConfirmation { .. }
                        | ExistingFileStatus::HashMismatchRequiresConfirmation { .. }
                )
            })
            .count(),
    };
}

pub async fn apply(
    source_copy: &Path,
    state_dir: &Path,
    options: &ImportOptions,
) -> Result<ApplyReport, Error> {
    let planned = preview(source_copy, state_dir, options).await?;
    store::apply_preview(state_dir, &planned, options, None).await
}

pub async fn apply_with_failure_point(
    source_copy: &Path,
    state_dir: &Path,
    options: &ImportOptions,
    failure_point: FailurePoint,
) -> Result<ApplyReport, Error> {
    let planned = preview(source_copy, state_dir, options).await?;
    store::apply_preview(state_dir, &planned, options, Some(failure_point)).await
}

pub async fn rollback(state_dir: &Path, run_id: &str) -> Result<RollbackReport, Error> {
    store::rollback_run(state_dir, run_id).await
}

pub async fn history(state_dir: &Path) -> Result<Vec<ImportHistoryEntry>, Error> {
    let db = store::LegacyImportDb::open(state_dir).await?;
    db.history().await
}

pub async fn list_rules(state_dir: &Path) -> Result<Vec<StoredRule>, Error> {
    let db = store::LegacyImportDb::open(state_dir).await?;
    db.list_rules().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{Catalog, State},
        direct::Inbox,
        packages::Packages,
    };
    use std::{fs, io::Write};
    use tempfile::tempdir;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    fn java_fixture_cfg() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/legacy-import/cfg")
    }

    fn make_options(dest_root: &Path) -> ImportOptions {
        ImportOptions {
            mappings: vec![DestinationMapping {
                from_prefix: "/synthetic/jd-root/downloads".to_owned(),
                to_dir: dest_root.to_path_buf(),
            }],
            fallback_root: Some(dest_root.to_path_buf()),
            conflict_policy: ConflictPolicy::Skip,
            apply_preferences: true,
            require_confirmations: true,
            confirmations: BTreeMap::new(),
            zip_bounds: ZipBounds::default(),
        }
    }

    async fn assert_stores_empty(state_dir: &Path) {
        if state_dir.join("catalog.db").exists()
            && let Ok(cat) = Catalog::open(&state_dir.join("catalog.db")).await
        {
            assert_eq!(cat.list().await.unwrap_or_default().len(), 0);
        }
        if state_dir.join("packages.db").exists()
            && let Ok(pkgs) = Packages::open(&state_dir.join("packages.db")).await
        {
            assert_eq!(pkgs.list().await.unwrap_or_default().len(), 0);
        }
        if state_dir.join("links.db").exists()
            && let Ok(inb) = Inbox::open(&state_dir.join("links.db")).await
        {
            assert_eq!(inb.list().await.unwrap_or_default().len(), 0);
        }
        assert!(!state_dir.join("desktop-settings.json").exists());
        assert_eq!(list_rules(state_dir).await.unwrap_or_default().len(), 0);
    }

    #[tokio::test]
    async fn preview_and_apply_java_recorded_fixtures_non_destructively() {
        let tmp = tempdir().unwrap_or_else(|_| unreachable!());
        let state_dir = tmp.path().join("state");
        let dest_root = tmp.path().join("downloads");
        fs::create_dir_all(&dest_root).ok();

        let cfg_src = java_fixture_cfg();
        let before_dl = fs::read(cfg_src.join("downloadList1.zip")).ok();
        let opts = make_options(&dest_root);
        let plan = preview(&cfg_src, &state_dir, &opts).await;
        assert!(plan.is_ok(), "preview failed: {plan:?}");
        let Ok(plan) = plan else {
            return;
        };

        assert_eq!(plan.counts.packages, 1);
        assert_eq!(plan.counts.download_jobs, 2);
        assert_eq!(plan.counts.inbox_links, 2);
        assert_eq!(plan.counts.packagizer_rules, 2);
        assert_eq!(plan.counts.filter_rules, 2);
        for cat in [
            ExcludedCategory::Credentials,
            ExcludedCategory::Script,
            ExcludedCategory::ProtectedUrl,
            ExcludedCategory::TemporarySignedUrl,
            ExcludedCategory::PartialState,
            ExcludedCategory::UnsafePath,
        ] {
            assert!(plan.excluded_items.iter().any(|e| e.category == cat));
        }
        assert!(
            plan.unsupported_fields
                .iter()
                .any(|u| u.field == "autoStartEnabled")
        );
        assert!(
            plan.unsupported_fields
                .iter()
                .any(|u| u.field == "autostartdownloadoption")
        );

        let applied = apply(&cfg_src, &state_dir, &opts).await;
        assert!(applied.is_ok(), "apply failed: {applied:?}");
        let Ok(report) = applied else {
            return;
        };
        assert_eq!(report.packages_imported, 1);
        assert_eq!(report.jobs_imported, 2);
        assert_eq!(report.inbox_links_imported, 2);
        assert_eq!(report.rules_imported, 4);
        assert!(report.settings_applied);

        if let Ok(cat) = Catalog::open(&state_dir.join("catalog.db")).await {
            let jobs = cat.list().await.unwrap_or_default();
            assert_eq!(jobs.len(), 2);
            assert!(jobs.iter().all(|j| j.state == State::Paused));
        }
        if let Ok(pkgs) = Packages::open(&state_dir.join("packages.db")).await {
            let list = pkgs.list().await.unwrap_or_default();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].name, "Synthetic Release Bundle");
            assert_eq!(list[0].priority, 1);
        }
        assert_eq!(before_dl, fs::read(cfg_src.join("downloadList1.zip")).ok());
    }

    #[tokio::test]
    async fn repeat_preview_idempotency_and_post_commit_rollback() {
        let tmp = tempdir().unwrap_or_else(|_| unreachable!());
        let state_dir = tmp.path().join("state");
        let dest_root = tmp.path().join("downloads");
        fs::create_dir_all(&dest_root).ok();
        let cfg_src = java_fixture_cfg();
        let opts = make_options(&dest_root);

        let Ok(report) = apply(&cfg_src, &state_dir, &opts).await else {
            unreachable!();
        };
        let Ok(repeat) = preview(&cfg_src, &state_dir, &opts).await else {
            unreachable!();
        };
        assert!(repeat.already_imported_fingerprint);
        assert!(repeat.counts.duplicates_and_conflicts >= 7);

        let Ok(idempotent) = apply(&cfg_src, &state_dir, &opts).await else {
            unreachable!();
        };
        assert_eq!(idempotent.packages_imported, 0);
        assert_eq!(idempotent.jobs_imported, 0);
        assert_eq!(idempotent.inbox_links_imported, 0);
        assert_eq!(idempotent.rules_imported, 0);
        assert!(idempotent.skipped_duplicates >= 7);

        let rolled = rollback(&state_dir, &report.run_id).await;
        assert!(rolled.is_ok(), "rollback failed: {rolled:?}");
        if let Ok(rb) = rolled {
            assert_eq!(rb.jobs_removed, 2);
            assert_eq!(rb.packages_removed, 1);
            assert_eq!(rb.inbox_links_removed, 2);
            assert_eq!(rb.rules_removed, 4);
            assert!(rb.settings_restored);
        }
        assert_stores_empty(&state_dir).await;
    }

    #[tokio::test]
    async fn existing_file_verification_and_manual_confirmation() {
        let tmp = tempdir().unwrap_or_else(|_| unreachable!());
        let state_dir = tmp.path().join("state");
        let dest_root = tmp.path().join("downloads");
        let releases = dest_root.join("releases");
        fs::create_dir_all(&releases).ok();

        fs::write(releases.join("finished.bin"), b"abc").ok();
        fs::write(releases.join("release-1.0.tar.gz"), b"wrong-bytes").ok();

        let cfg_src = java_fixture_cfg();
        let mut opts = make_options(&dest_root);
        let Ok(plan) = preview(&cfg_src, &state_dir, &opts).await else {
            unreachable!();
        };
        assert_eq!(plan.counts.verified_existing_files, 1);
        assert_eq!(plan.counts.confirmations_required, 1);

        let blocked = apply(&cfg_src, &state_dir, &opts).await;
        assert!(matches!(blocked, Err(Error::ConfirmationRequired(_))));

        opts.confirmations.insert(
            releases.join("release-1.0.tar.gz"),
            ExistingFileConfirmation::Rename,
        );
        let applied = apply(&cfg_src, &state_dir, &opts).await;
        assert!(applied.is_ok(), "confirmed apply failed: {applied:?}");
        if let Ok(rep) = applied {
            assert_eq!(rep.jobs_imported, 1);
        }
    }

    #[tokio::test]
    async fn failure_injection_rolls_back_all_staged_writes() {
        let cfg_src = java_fixture_cfg();
        for point in [
            FailurePoint::AfterPackages,
            FailurePoint::AfterJobs,
            FailurePoint::AfterInbox,
            FailurePoint::AfterSettings,
            FailurePoint::BeforeCommit,
        ] {
            let tmp = tempdir().unwrap_or_else(|_| unreachable!());
            let state_dir = tmp.path().join("state");
            let dest_root = tmp.path().join("downloads");
            fs::create_dir_all(&dest_root).ok();
            let opts = make_options(&dest_root);

            let res = apply_with_failure_point(&cfg_src, &state_dir, &opts, point).await;
            assert_eq!(res, Err(Error::InjectedFailure(point)));
            assert_stores_empty(&state_dir).await;
            assert_eq!(history(&state_dir).await.unwrap_or_default().len(), 0);
        }
    }

    #[tokio::test]
    async fn bounded_zip_rejects_traversal_and_ratio_bombs() {
        let tmp = tempdir().unwrap_or_else(|_| unreachable!());
        let state_dir = tmp.path().join("state");
        let opts = ImportOptions::default();

        let bad_entry_zip = tmp.path().join("downloadList1.zip");
        if let Ok(file) = fs::File::create(&bad_entry_zip) {
            let mut writer = ZipWriter::new(file);
            let _ = writer.start_file("../evil", SimpleFileOptions::default());
            let _ = writer.write_all(b"{}");
            let _ = writer.finish();
        }
        let res = preview(&bad_entry_zip, &state_dir, &opts).await;
        assert!(matches!(res, Err(Error::UnsafeArchiveEntry(_))));

        let bomb_zip = tmp.path().join("downloadList2.zip");
        if let Ok(file) = fs::File::create(&bomb_zip) {
            let mut writer = ZipWriter::new(file);
            let zopts =
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
            let _ = writer.start_file("00", zopts);
            let zeros = vec![b' '; 256 * 1024];
            let _ = writer.write_all(&zeros);
            let _ = writer.finish();
        }
        let res = preview(&bomb_zip, &state_dir, &opts).await;
        assert!(matches!(res, Err(Error::ArchiveLimitExceeded(_))));
    }
}
