use crate::archive::{self, Cleanup, Options as ArchiveOptions, Outcome as ArchiveOutcome};
use crate::automation::model::{
    ArchiveExisting, MediaPreset, NotificationUrgency, PowerMode, validate_safe_subpath,
};
use crate::destination::Root;
use crate::publish::Collision;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("adapter unavailable: {0}")]
    Unavailable(String),
    #[error("destination error: {0}")]
    Destination(String),
    #[error("archive extraction error: {0}")]
    Archive(#[from] archive::Error),
    #[error("io error: {0}")]
    Io(#[from] io::Error),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkState {
    pub pending_jobs: u64,
    pub running_jobs: u64,
    pub completed_jobs_in_run: u64,
    pub failed_jobs_in_run: u64,
    pub active_extractions: u64,
    pub active_conversions: u64,
    pub all_verified_success: bool,
}

impl WorkState {
    #[must_use]
    pub const fn verified_idle_success(completed_jobs_in_run: u64) -> Self {
        Self {
            pending_jobs: 0,
            running_jobs: 0,
            completed_jobs_in_run,
            failed_jobs_in_run: 0,
            active_extractions: 0,
            active_conversions: 0,
            all_verified_success: completed_jobs_in_run > 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedNotification {
    pub title: String,
    pub body: String,
    pub urgency: NotificationUrgency,
}

pub trait Notifier {
    fn notify(
        &mut self,
        title: &str,
        body: &str,
        urgency: NotificationUrgency,
    ) -> Result<(), AdapterError>;
}

#[derive(Clone, Debug, Default)]
pub struct RecordingNotifier {
    pub sent: Vec<RecordedNotification>,
}

impl Notifier for RecordingNotifier {
    fn notify(
        &mut self,
        title: &str,
        body: &str,
        urgency: NotificationUrgency,
    ) -> Result<(), AdapterError> {
        self.sent.push(RecordedNotification {
            title: title.to_owned(),
            body: body.to_owned(),
            urgency,
        });
        Ok(())
    }
}

pub trait QueueController {
    fn pause_queue(&mut self, reason: &str) -> Result<(), AdapterError>;
    fn work_state(&self) -> Result<WorkState, AdapterError>;
}

#[derive(Clone, Debug, Default)]
pub struct FakeQueueController {
    pub paused_reasons: Vec<String>,
    pub state: Option<WorkState>,
}

impl FakeQueueController {
    #[must_use]
    pub fn with_state(state: WorkState) -> Self {
        Self {
            paused_reasons: Vec::new(),
            state: Some(state),
        }
    }

    #[must_use]
    pub const fn uncertain() -> Self {
        Self {
            paused_reasons: Vec::new(),
            state: None,
        }
    }
}

impl QueueController for FakeQueueController {
    fn pause_queue(&mut self, reason: &str) -> Result<(), AdapterError> {
        self.paused_reasons.push(reason.to_owned());
        Ok(())
    }

    fn work_state(&self) -> Result<WorkState, AdapterError> {
        self.state
            .ok_or_else(|| AdapterError::Unavailable(String::from("queue work state is uncertain")))
    }
}

pub trait DestinationMover {
    fn move_to_approved(
        &mut self,
        source: &Path,
        approved_root: &Path,
        subpath: Option<&str>,
    ) -> Result<PathBuf, AdapterError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ApprovedDestinationMover;

impl DestinationMover for ApprovedDestinationMover {
    fn move_to_approved(
        &mut self,
        source: &Path,
        approved_root: &Path,
        subpath: Option<&str>,
    ) -> Result<PathBuf, AdapterError> {
        if !source.is_file() {
            return Err(AdapterError::Destination(format!(
                "source file does not exist: {}",
                source.display()
            )));
        }
        let filename = source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| AdapterError::Destination(String::from("source has non-UTF-8 name")))?;
        let target_dir = if let Some(sub) = subpath {
            validate_safe_subpath(sub).map_err(|err| AdapterError::Destination(err.to_string()))?;
            let joined = approved_root.join(sub);
            fs::create_dir_all(&joined)?;
            joined
        } else {
            fs::create_dir_all(approved_root)?;
            approved_root.to_path_buf()
        };
        let canonical_root = approved_root.canonicalize()?;
        let canonical_dir = target_dir.canonicalize()?;
        if !canonical_dir.starts_with(&canonical_root) {
            return Err(AdapterError::Destination(String::from(
                "destination escaped approved root",
            )));
        }
        let root = Root::approve_trusted(canonical_dir)
            .map_err(|err| AdapterError::Destination(err.to_string()))?;
        let reservation = root
            .reserve(filename, Collision::Fail)
            .map_err(|err| AdapterError::Destination(err.to_string()))?;
        let size = source.metadata()?.len();
        let mut stage = reservation
            .stage(size)
            .map_err(|err| AdapterError::Destination(err.to_string()))?;
        let mut reader = fs::File::open(source)?;
        io::copy(&mut reader, &mut stage)?;
        let published = stage
            .publish()
            .map_err(|err| AdapterError::Destination(err.to_string()))?;
        fs::remove_file(source)?;
        Ok(published)
    }
}

pub trait ArchiveExtractor {
    fn extract(
        &mut self,
        source: &Path,
        existing: ArchiveExisting,
        delete_archive: bool,
    ) -> Result<PathBuf, AdapterError>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalArchiveExtractor;

impl ArchiveExtractor for LocalArchiveExtractor {
    fn extract(
        &mut self,
        source: &Path,
        existing: ArchiveExisting,
        delete_archive: bool,
    ) -> Result<PathBuf, AdapterError> {
        if archive::is_multipart(source) && !archive::is_first_volume(source) {
            return Err(AdapterError::Destination(String::from(
                "multipart archive is not the first volume",
            )));
        }
        if !archive::is_supported(source) {
            return Err(AdapterError::Destination(format!(
                "unsupported archive format: {}",
                source.display()
            )));
        }
        let dest = archive::auto_destination(source)?;
        let options = ArchiveOptions {
            passwords: Vec::new(),
            existing: existing.into(),
            cleanup: if delete_archive {
                Cleanup::DeleteArchive
            } else {
                Cleanup::Keep
            },
        };
        match archive::extract_with(source, &dest, &options)? {
            ArchiveOutcome::Extracted { dest, .. } | ArchiveOutcome::Skipped(dest) => Ok(dest),
        }
    }
}

pub trait MediaConverter {
    fn convert_preset(
        &mut self,
        source: &Path,
        preset: MediaPreset,
    ) -> Result<PathBuf, AdapterError>;
}

#[derive(Clone, Debug, Default)]
pub struct InertMediaConverter {
    pub requests: Vec<(PathBuf, MediaPreset)>,
}

impl MediaConverter for InertMediaConverter {
    fn convert_preset(
        &mut self,
        source: &Path,
        preset: MediaPreset,
    ) -> Result<PathBuf, AdapterError> {
        if !source.is_file() {
            return Err(AdapterError::Destination(format!(
                "media source does not exist: {}",
                source.display()
            )));
        }
        self.requests.push((source.to_path_buf(), preset));
        let suffix = match preset {
            MediaPreset::AudioExtractMp3 => "mp3",
            MediaPreset::AudioExtractOpus => "opus",
            MediaPreset::RemuxMp4 => "mp4",
            MediaPreset::RemuxMkv => "mkv",
            MediaPreset::NormalizeAac => "m4a",
        };
        Ok(source.with_extension(suffix))
    }
}

pub trait PowerExecutor {
    fn is_supported(&self, mode: PowerMode) -> bool;
    fn request_power(&mut self, mode: PowerMode) -> Result<(), AdapterError>;
}

#[derive(Clone, Debug)]
pub struct InertPowerExecutor {
    pub supported: HashSet<PowerMode>,
    pub requested: Vec<PowerMode>,
}

impl Default for InertPowerExecutor {
    fn default() -> Self {
        let mut supported = HashSet::new();
        supported.insert(PowerMode::Shutdown);
        supported.insert(PowerMode::Standby);
        supported.insert(PowerMode::Hibernate);
        supported.insert(PowerMode::Logoff);
        supported.insert(PowerMode::CloseApp);
        Self {
            supported,
            requested: Vec::new(),
        }
    }
}

impl PowerExecutor for InertPowerExecutor {
    fn is_supported(&self, mode: PowerMode) -> bool {
        self.supported.contains(&mode)
    }

    fn request_power(&mut self, mode: PowerMode) -> Result<(), AdapterError> {
        if !self.is_supported(mode) {
            return Err(AdapterError::Unavailable(format!(
                "power mode {mode:?} is not supported"
            )));
        }
        self.requested.push(mode);
        Ok(())
    }
}

pub struct AdapterBundle<'a> {
    pub notifier: &'a mut dyn Notifier,
    pub queue: &'a mut dyn QueueController,
    pub mover: &'a mut dyn DestinationMover,
    pub extractor: &'a mut dyn ArchiveExtractor,
    pub converter: &'a mut dyn MediaConverter,
    pub power: &'a mut dyn PowerExecutor,
}
