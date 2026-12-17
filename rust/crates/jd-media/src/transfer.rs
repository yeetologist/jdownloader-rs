use crate::{
    metadata::{
        Error as MetadataError, TemplateConfig, TemplateContext, contain_path, render_relative_path,
    },
    probe::{Error as ProbeError, ProbeReport, VerificationExpectation, verify_media},
    process::{
        Error as ProcessError, RunSpec, run_streaming, validate_public_url, ytdlp_base_args,
    },
    select::{Error as SelectError, MediaPreferences},
    tools::ToolSuite,
};
use jd_download::space;
use jd_form::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use thiserror::Error;
use tokio::time;

const TRANSFER_TIMEOUT: Duration = Duration::from_hours(6);
const MAX_RENAME_ATTEMPTS: u32 = 1000;

#[derive(Debug, Error)]
pub enum Error {
    #[error("yt-dlp is required for media transfers but is unavailable")]
    MissingYtDlp,
    #[error("ffprobe is required to verify media before publication but is unavailable")]
    MissingFfprobe,
    #[error("destination already exists and collision policy is {0:?}")]
    Collision(CollisionPolicy),
    #[error("destination requires user decision before overwriting: {0}")]
    CollisionAsk(PathBuf),
    #[error("insufficient disk space: {0}")]
    DiskSpace(String),
    #[error("yt-dlp produced no output media file in staging directory")]
    NoOutputProduced,
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    #[error(transparent)]
    Select(#[from] SelectError),
    #[error(transparent)]
    Probe(#[from] ProbeError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionPolicy {
    #[default]
    Fail,
    Ask,
    Skip,
    Rename,
    Verify,
}

impl CollisionPolicy {
    #[must_use]
    pub fn parse_label(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fail" => Some(Self::Fail),
            "ask" => Some(Self::Ask),
            "skip" => Some(Self::Skip),
            "rename" => Some(Self::Rename),
            "verify" => Some(Self::Verify),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStage {
    Preflight,
    Fetching,
    Downloading,
    Merging,
    PostProcessing,
    Verifying,
    Publishing,
    Completed,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct StageProgress {
    pub stage: Option<TransferStage>,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed_bps: Option<u64>,
    pub eta_secs: Option<u64>,
    pub fragment_index: Option<u32>,
    pub fragment_count: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct TransferRequest {
    pub job_tag: String,
    pub public_url: String,
    pub destination_root: PathBuf,
    pub staging_root: PathBuf,
    pub preferences: MediaPreferences,
    pub template_config: TemplateConfig,
    pub template_context: TemplateContext,
    pub custom_template: Option<String>,
    pub collision: CollisionPolicy,
    pub estimated_stream_bytes: Option<u64>,
    pub shared_reserved_bytes: u64,
    pub limit_rate_bps: Option<u64>,
    pub max_retries: u32,
    pub retry_cooldown: Duration,
    pub concurrent_fragments: u32,
    pub require_verification: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TransferOutcome {
    pub published_path: PathBuf,
    pub skipped_existing: bool,
    pub verified: bool,
    pub probe: Option<ProbeReport>,
    pub bytes: u64,
}

#[must_use]
pub fn estimate_peak_disk_bytes(
    estimated_stream_bytes: Option<u64>,
    needs_merge_or_transcode: bool,
    shared_reserved_bytes: u64,
) -> u64 {
    let base = estimated_stream_bytes.unwrap_or(0);
    let peak = if needs_merge_or_transcode {
        base.saturating_mul(2).saturating_add(base / 4)
    } else {
        base.saturating_add(base / 10)
    };
    peak.saturating_add(shared_reserved_bytes)
}

#[must_use]
pub fn parse_progress_line(line: &str) -> Option<StageProgress> {
    if let Some(rest) = line.strip_prefix("JD_PROGRESS|") {
        let mut parts = rest.split('|');
        let downloaded = parse_opt_u64(parts.next());
        let total_exact = parse_opt_u64(parts.next());
        let total_est = parse_opt_u64(parts.next());
        let total = total_exact.or(total_est);
        let speed = parse_opt_f64_u64(parts.next());
        let eta = parse_opt_f64_u64(parts.next());
        let frag_idx = parse_opt_u32(parts.next());
        let frag_cnt = parse_opt_u32(parts.next());
        return Some(StageProgress {
            stage: Some(TransferStage::Downloading),
            downloaded_bytes: downloaded,
            total_bytes: total,
            speed_bps: speed,
            eta_secs: eta,
            fragment_index: frag_idx,
            fragment_count: frag_cnt,
        });
    }
    if line.starts_with("[Merger]") || line.contains("Merging formats into") {
        return Some(StageProgress {
            stage: Some(TransferStage::Merging),
            ..StageProgress::default()
        });
    }
    if line.starts_with("[ExtractAudio]")
        || line.starts_with("[Metadata]")
        || line.starts_with("[EmbedSubtitle]")
        || line.starts_with("[EmbedThumbnail]")
    {
        return Some(StageProgress {
            stage: Some(TransferStage::PostProcessing),
            ..StageProgress::default()
        });
    }
    None
}

fn parse_opt_u64(raw: Option<&str>) -> Option<u64> {
    let s = raw?.trim();
    if s.is_empty() || s == "NA" || s == "None" {
        return None;
    }
    s.parse::<u64>().ok()
}

fn parse_opt_f64_u64(raw: Option<&str>) -> Option<u64> {
    let s = raw?.trim();
    if s.is_empty() || s == "NA" || s == "None" {
        return None;
    }
    let f = s.parse::<f64>().ok()?;
    if f.is_finite() && f >= 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        Some(f.round() as u64)
    } else {
        None
    }
}

fn parse_opt_u32(raw: Option<&str>) -> Option<u32> {
    parse_opt_u64(raw).and_then(|v| u32::try_from(v).ok())
}

pub async fn run_transfer<F>(
    suite: &ToolSuite,
    req: &TransferRequest,
    token: &CancelToken,
    mut on_progress: F,
) -> Result<TransferOutcome, Error>
where
    F: FnMut(StageProgress) + Send,
{
    let ytdlp_path = suite
        .ytdlp
        .path
        .as_deref()
        .filter(|_| suite.ytdlp.available)
        .ok_or(Error::MissingYtDlp)?;
    if req.require_verification && !suite.ffprobe.available {
        return Err(Error::MissingFfprobe);
    }
    let url = validate_public_url(&req.public_url)?;
    on_progress(StageProgress {
        stage: Some(TransferStage::Preflight),
        ..StageProgress::default()
    });
    fs::create_dir_all(&req.destination_root)?;
    let job_staging = req.staging_root.join(format!("media-{}", req.job_tag));
    fs::create_dir_all(&job_staging)?;
    let peak = estimate_peak_disk_bytes(
        req.estimated_stream_bytes,
        suite.ffmpeg.available,
        req.shared_reserved_bytes,
    );
    if peak > 0 {
        space::ensure(&job_staging, peak).map_err(|e| Error::DiskSpace(e.to_string()))?;
        space::ensure(&req.destination_root, peak).map_err(|e| Error::DiskSpace(e.to_string()))?;
    }
    let expected_rel = render_relative_path(
        &req.template_config,
        &req.template_context,
        req.custom_template.as_deref(),
    )?;
    let initial_dest = contain_path(&req.destination_root, &expected_rel)?;
    if let Some(early) = check_existing_before_download(&initial_dest, req, suite, token).await? {
        return Ok(early);
    }
    on_progress(StageProgress {
        stage: Some(TransferStage::Fetching),
        ..StageProgress::default()
    });
    let args = build_transfer_args(suite, req, &url, &job_staging)?;
    run_with_retries(
        ytdlp_path,
        &args,
        &job_staging,
        req,
        token,
        &mut on_progress,
    )
    .await?;
    let staged_file = find_produced_media(&job_staging)?;
    let final_ext = staged_file
        .extension()
        .and_then(|e| e.to_str())
        .map_or_else(|| req.template_context.ext.clone(), str::to_owned);
    let mut final_ctx = req.template_context.clone();
    final_ctx.ext = final_ext;
    let final_rel = render_relative_path(
        &req.template_config,
        &final_ctx,
        req.custom_template.as_deref(),
    )?;
    let candidate_dest = contain_path(&req.destination_root, &final_rel)?;
    let probe = verify_staged(suite, &staged_file, req, token, &mut on_progress).await?;
    on_progress(StageProgress {
        stage: Some(TransferStage::Publishing),
        ..StageProgress::default()
    });
    let final_dest = resolve_collision(&candidate_dest, req.collision)?;
    let bytes = publish_no_clobber(&staged_file, &final_dest)?;
    cleanup_staging_dir(&job_staging);
    on_progress(StageProgress {
        stage: Some(TransferStage::Completed),
        downloaded_bytes: Some(bytes),
        total_bytes: Some(bytes),
        ..StageProgress::default()
    });
    Ok(TransferOutcome {
        published_path: final_dest,
        skipped_existing: false,
        verified: probe.is_some(),
        probe,
        bytes,
    })
}

async fn check_existing_before_download(
    dest: &Path,
    req: &TransferRequest,
    suite: &ToolSuite,
    token: &CancelToken,
) -> Result<Option<TransferOutcome>, Error> {
    if !dest.exists() {
        return Ok(None);
    }
    match req.collision {
        CollisionPolicy::Fail => Err(Error::Collision(CollisionPolicy::Fail)),
        CollisionPolicy::Ask => Err(Error::CollisionAsk(dest.to_path_buf())),
        CollisionPolicy::Skip => {
            let bytes = fs::metadata(dest).map_or(0, |m| m.len());
            Ok(Some(TransferOutcome {
                published_path: dest.to_path_buf(),
                skipped_existing: true,
                verified: false,
                probe: None,
                bytes,
            }))
        }
        CollisionPolicy::Verify => {
            let ffprobe = suite
                .ffprobe
                .path
                .as_deref()
                .filter(|_| suite.ffprobe.available)
                .ok_or(Error::MissingFfprobe)?;
            let expectation = expectation_for(req);
            let probe = verify_media(ffprobe, dest, &expectation, token).await?;
            let bytes = fs::metadata(dest).map_or(0, |m| m.len());
            Ok(Some(TransferOutcome {
                published_path: dest.to_path_buf(),
                skipped_existing: true,
                verified: true,
                probe: Some(probe),
                bytes,
            }))
        }
        CollisionPolicy::Rename => Ok(None),
    }
}

fn build_transfer_args(
    suite: &ToolSuite,
    req: &TransferRequest,
    url: &url::Url,
    job_staging: &Path,
) -> Result<Vec<OsString>, Error> {
    let mut args = ytdlp_base_args();
    args.push(OsString::from("--no-playlist"));
    args.push(OsString::from("--newline"));
    args.push(OsString::from("--progress"));
    args.push(OsString::from("--progress-template"));
    args.push(OsString::from(
        "download:JD_PROGRESS|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress.fragment_index)s|%(progress.fragment_count)s",
    ));
    args.push(OsString::from("--concurrent-fragments"));
    args.push(OsString::from(req.concurrent_fragments.max(1).to_string()));
    if let Some(rate) = req.limit_rate_bps
        && rate > 0
    {
        args.push(OsString::from("--limit-rate"));
        args.push(OsString::from(rate.to_string()));
    }
    if let Some(ffmpeg_path) = &suite.ffmpeg.path
        && suite.ffmpeg.available
    {
        args.push(OsString::from("--ffmpeg-location"));
        args.push(ffmpeg_path.as_os_str().to_os_string());
    }
    args.extend(req.preferences.build_ytdlp_args(suite.ffmpeg.available)?);
    args.push(OsString::from("-P"));
    args.push(job_staging.as_os_str().to_os_string());
    args.push(OsString::from("-o"));
    args.push(OsString::from("output.%(ext)s"));
    args.push(OsString::from("--"));
    args.push(OsString::from(url.as_str()));
    Ok(args)
}

async fn run_with_retries<F>(
    ytdlp_path: &Path,
    args: &[OsString],
    workdir: &Path,
    req: &TransferRequest,
    token: &CancelToken,
    on_progress: &mut F,
) -> Result<(), Error>
where
    F: FnMut(StageProgress) + Send,
{
    let mut attempt = 0u32;
    loop {
        let spec = RunSpec::new(ytdlp_path.to_path_buf(), args.to_vec(), TRANSFER_TIMEOUT)
            .with_workdir(workdir.to_path_buf());
        match run_streaming(&spec, token, |line| {
            if let Some(update) = parse_progress_line(line) {
                on_progress(update);
            }
        })
        .await
        {
            Ok(_) => return Ok(()),
            Err(ProcessError::Cancelled) => return Err(Error::Process(ProcessError::Cancelled)),
            Err(err) => {
                if attempt >= req.max_retries {
                    return Err(Error::Process(err));
                }
                attempt += 1;
                let wait = req.retry_cooldown.saturating_mul(attempt);
                if sleep_cancellable(wait, token).await {
                    return Err(Error::Process(ProcessError::Cancelled));
                }
            }
        }
    }
}

async fn sleep_cancellable(duration: Duration, token: &CancelToken) -> bool {
    let deadline = time::Instant::now() + duration;
    loop {
        if token.is_cancelled() {
            return true;
        }
        let rem = deadline.saturating_duration_since(time::Instant::now());
        if rem.is_zero() {
            return false;
        }
        time::sleep(rem.min(Duration::from_millis(100))).await;
    }
}

async fn verify_staged<F>(
    suite: &ToolSuite,
    staged_file: &Path,
    req: &TransferRequest,
    token: &CancelToken,
    on_progress: &mut F,
) -> Result<Option<ProbeReport>, Error>
where
    F: FnMut(StageProgress) + Send,
{
    if !req.require_verification {
        return Ok(None);
    }
    on_progress(StageProgress {
        stage: Some(TransferStage::Verifying),
        ..StageProgress::default()
    });
    let ffprobe = suite
        .ffprobe
        .path
        .as_deref()
        .filter(|_| suite.ffprobe.available)
        .ok_or(Error::MissingFfprobe)?;
    let report = verify_media(ffprobe, staged_file, &expectation_for(req), token).await?;
    Ok(Some(report))
}

fn expectation_for(req: &TransferRequest) -> VerificationExpectation {
    VerificationExpectation {
        require_video: !req.preferences.is_audio_only(),
        require_audio: req.preferences.is_audio_only(),
        min_duration_millis: None,
        min_height: None,
    }
}

fn find_produced_media(staging_dir: &Path) -> Result<PathBuf, Error> {
    let mut best: Option<(PathBuf, u64)> = None;
    for entry in fs::read_dir(staging_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.ends_with(".part")
            || name_str.ends_with(".ytdl")
            || name_str.ends_with(".temp")
            || name_str.ends_with(".info.json")
            || name_str.ends_with(".vtt")
            || name_str.ends_with(".srt")
            || name_str.ends_with(".ass")
            || name_str.ends_with(".jpg")
            || name_str.ends_with(".webp")
            || name_str.ends_with(".png")
        {
            continue;
        }
        if name_str.starts_with("output.") {
            let size = entry.metadata()?.len();
            if best.as_ref().is_none_or(|(_, s)| size > *s) {
                best = Some((path, size));
            }
        }
    }
    best.map(|(p, _)| p).ok_or(Error::NoOutputProduced)
}

fn resolve_collision(dest: &Path, policy: CollisionPolicy) -> Result<PathBuf, Error> {
    if !dest.exists() {
        return Ok(dest.to_path_buf());
    }
    match policy {
        CollisionPolicy::Fail => Err(Error::Collision(CollisionPolicy::Fail)),
        CollisionPolicy::Ask => Err(Error::CollisionAsk(dest.to_path_buf())),
        CollisionPolicy::Skip | CollisionPolicy::Verify => Err(Error::Collision(policy)),
        CollisionPolicy::Rename => next_available_path(dest),
    }
}

fn next_available_path(dest: &Path) -> Result<PathBuf, Error> {
    let parent = dest
        .parent()
        .ok_or(Error::Collision(CollisionPolicy::Rename))?;
    let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("media");
    let ext = dest.extension().and_then(|e| e.to_str());
    for n in 1..=MAX_RENAME_ATTEMPTS {
        let candidate_name = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = parent.join(candidate_name);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(Error::Collision(CollisionPolicy::Rename))
}

fn publish_no_clobber(staged: &Path, dest: &Path) -> Result<u64, Error> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if dest.exists() {
        return Err(Error::Collision(CollisionPolicy::Fail));
    }
    if fs::hard_link(staged, dest).is_ok() {
        let size = fs::metadata(dest)?.len();
        let _ = fs::remove_file(staged);
        return Ok(size);
    }
    let mut tmp_name = dest
        .file_name()
        .map_or_else(|| OsString::from("media"), ToOwned::to_owned);
    tmp_name.push(".jd-publish-tmp");
    let tmp_path = dest.with_file_name(tmp_name);
    fs::copy(staged, &tmp_path)?;
    if dest.exists() {
        let _ = fs::remove_file(&tmp_path);
        return Err(Error::Collision(CollisionPolicy::Fail));
    }
    fs::rename(&tmp_path, dest)?;
    let size = fs::metadata(dest)?.len();
    let _ = fs::remove_file(staged);
    Ok(size)
}

fn cleanup_staging_dir(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
        }
    }
    let _ = fs::remove_dir(dir);
}
