use crate::process::{RunSpec, run_command};
use jd_form::cancel::CancelToken;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    env,
    ffi::OsString,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
use thiserror::Error;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    YtDlp,
    Ffmpeg,
    Ffprobe,
}

impl ToolKind {
    #[must_use]
    pub const fn binary_name(self) -> &'static str {
        match self {
            Self::YtDlp => {
                if cfg!(windows) {
                    "yt-dlp.exe"
                } else {
                    "yt-dlp"
                }
            }
            Self::Ffmpeg => {
                if cfg!(windows) {
                    "ffmpeg.exe"
                } else {
                    "ffmpeg"
                }
            }
            Self::Ffprobe => {
                if cfg!(windows) {
                    "ffprobe.exe"
                } else {
                    "ffprobe"
                }
            }
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    Explicit,
    Managed,
    SystemPath,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolOverrides {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub managed_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolInfo {
    pub kind: ToolKind,
    pub available: bool,
    pub path: Option<PathBuf>,
    pub source: Option<ToolSource>,
    pub version: Option<String>,
    pub diagnostic: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuBackend {
    Nvenc,
    Videotoolbox,
    Vaapi,
    Qsv,
    Amf,
}

impl GpuBackend {
    #[must_use]
    pub const fn h264_encoder(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Videotoolbox => "h264_videotoolbox",
            Self::Vaapi => "h264_vaapi",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct GpuCapabilities {
    pub backends: Vec<GpuBackend>,
}

impl GpuCapabilities {
    #[must_use]
    pub fn preferred_h264_encoder(&self) -> Option<&'static str> {
        self.backends.first().map(|b| b.h264_encoder())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolSuite {
    pub ytdlp: ToolInfo,
    pub ffmpeg: ToolInfo,
    pub ffprobe: ToolInfo,
    pub gpu: GpuCapabilities,
}

impl ToolSuite {
    #[must_use]
    pub fn can_inspect_and_download(&self) -> bool {
        self.ytdlp.available
    }

    #[must_use]
    pub fn can_mux_and_transcode(&self) -> bool {
        self.ffmpeg.available
    }

    #[must_use]
    pub fn can_verify_media(&self) -> bool {
        self.ffprobe.available
    }

    #[must_use]
    pub fn diagnostics(&self) -> Vec<String> {
        let mut out = Vec::new();
        for info in [&self.ytdlp, &self.ffmpeg, &self.ffprobe] {
            if let Some(msg) = &info.diagnostic {
                out.push(format!("{}: {msg}", info.kind.display_name()));
            }
        }
        out
    }
}

#[derive(Debug, Error)]
pub enum ManagedError {
    #[error("cannot modify managed tools while {0} media job(s) are active")]
    ActiveJobs(usize),
    #[error("expected SHA-256 digest mismatch for managed binary")]
    ChecksumMismatch,
    #[error("managed tool directory is invalid or points to a system location")]
    InvalidManagedDir,
    #[error("managed binary backup not available for rollback")]
    NoRollbackBackup,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[must_use]
pub fn default_managed_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("managed-tools")
}

#[must_use]
pub fn find_binary(
    kind: ToolKind,
    explicit: Option<&Path>,
    managed_dir: Option<&Path>,
) -> Option<(PathBuf, ToolSource)> {
    if let Some(path) = explicit
        && is_executable_file(path)
    {
        return Some((path.to_path_buf(), ToolSource::Explicit));
    }
    if let Some(dir) = managed_dir {
        let candidate = dir.join(kind.binary_name());
        if is_executable_file(&candidate) {
            return Some((candidate, ToolSource::Managed));
        }
    }
    find_in_path(kind.binary_name()).map(|p| (p, ToolSource::SystemPath))
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    for dir in env::split_paths(&paths) {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub async fn probe_tool(
    kind: ToolKind,
    explicit: Option<&Path>,
    managed_dir: Option<&Path>,
    token: &CancelToken,
) -> ToolInfo {
    if let Some(path) = explicit
        && !is_executable_file(path)
    {
        return ToolInfo {
            kind,
            available: false,
            path: Some(path.to_path_buf()),
            source: Some(ToolSource::Explicit),
            version: None,
            diagnostic: Some(format!(
                "configured path is missing or not executable: {}",
                path.display()
            )),
        };
    }
    let Some((path, source)) = find_binary(kind, explicit, managed_dir) else {
        return ToolInfo {
            kind,
            available: false,
            path: None,
            source: None,
            version: None,
            diagnostic: Some(format!(
                "{} not found in explicit override, managed directory, or PATH",
                kind.display_name()
            )),
        };
    };
    let flag = match kind {
        ToolKind::YtDlp => "--version",
        ToolKind::Ffmpeg | ToolKind::Ffprobe => "-version",
    };
    let spec = RunSpec::new(path.clone(), vec![OsString::from(flag)], PROBE_TIMEOUT);
    match run_command(&spec, token).await {
        Ok(out) => {
            let version = parse_version_line(kind, &out.stdout);
            if version.is_none() {
                return ToolInfo {
                    kind,
                    available: false,
                    path: Some(path),
                    source: Some(source),
                    version: None,
                    diagnostic: Some(
                        "tool ran but returned an unrecognized version string".to_owned(),
                    ),
                };
            }
            ToolInfo {
                kind,
                available: true,
                path: Some(path),
                source: Some(source),
                version,
                diagnostic: None,
            }
        }
        Err(err) => ToolInfo {
            kind,
            available: false,
            path: Some(path),
            source: Some(source),
            version: None,
            diagnostic: Some(format!("tool probe failed: {err}")),
        },
    }
}

#[must_use]
pub fn parse_version_line(kind: ToolKind, stdout: &str) -> Option<String> {
    let first = stdout.lines().find(|line| !line.trim().is_empty())?.trim();
    match kind {
        ToolKind::YtDlp => {
            if first.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                Some(first.to_owned())
            } else {
                None
            }
        }
        ToolKind::Ffmpeg => first
            .strip_prefix("ffmpeg version ")
            .and_then(|rest| rest.split_whitespace().next())
            .map(str::to_owned),
        ToolKind::Ffprobe => first
            .strip_prefix("ffprobe version ")
            .and_then(|rest| rest.split_whitespace().next())
            .map(str::to_owned),
    }
}

pub async fn detect_gpu_capabilities(ffmpeg_path: &Path, token: &CancelToken) -> GpuCapabilities {
    let spec = RunSpec::new(
        ffmpeg_path.to_path_buf(),
        vec![OsString::from("-hide_banner"), OsString::from("-encoders")],
        PROBE_TIMEOUT,
    );
    let Ok(out) = run_command(&spec, token).await else {
        return GpuCapabilities::default();
    };
    let mut backends = Vec::new();
    for backend in [
        GpuBackend::Nvenc,
        GpuBackend::Videotoolbox,
        GpuBackend::Vaapi,
        GpuBackend::Qsv,
        GpuBackend::Amf,
    ] {
        if out.stdout.contains(backend.h264_encoder()) {
            backends.push(backend);
        }
    }
    GpuCapabilities { backends }
}

pub async fn discover_suite(overrides: &ToolOverrides, token: &CancelToken) -> ToolSuite {
    let managed = overrides.managed_dir.as_deref();
    let ytdlp = probe_tool(ToolKind::YtDlp, overrides.ytdlp.as_deref(), managed, token).await;
    let ffmpeg = probe_tool(
        ToolKind::Ffmpeg,
        overrides.ffmpeg.as_deref(),
        managed,
        token,
    )
    .await;
    let ffprobe = probe_tool(
        ToolKind::Ffprobe,
        overrides.ffprobe.as_deref(),
        managed,
        token,
    )
    .await;
    let gpu = match &ffmpeg.path {
        Some(path) if ffmpeg.available => detect_gpu_capabilities(path, token).await,
        _ => GpuCapabilities::default(),
    };
    ToolSuite {
        ytdlp,
        ffmpeg,
        ffprobe,
        gpu,
    }
}

pub fn install_managed_binary(
    managed_dir: &Path,
    kind: ToolKind,
    staged_source: &Path,
    expected_sha256_hex: &str,
    active_jobs: usize,
) -> Result<PathBuf, ManagedError> {
    if active_jobs > 0 {
        return Err(ManagedError::ActiveJobs(active_jobs));
    }
    if !managed_dir.is_absolute() {
        return Err(ManagedError::InvalidManagedDir);
    }
    let actual = sha256_file_hex(staged_source)?;
    if !actual.eq_ignore_ascii_case(expected_sha256_hex.trim()) {
        return Err(ManagedError::ChecksumMismatch);
    }
    fs::create_dir_all(managed_dir)?;
    let target = managed_dir.join(kind.binary_name());
    let backup = managed_dir.join(format!("{}.bak", kind.binary_name()));
    if target.exists() {
        fs::copy(&target, &backup)?;
    }
    let tmp = managed_dir.join(format!("{}.new", kind.binary_name()));
    fs::copy(staged_source, &tmp)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(&tmp, &target)?;
    Ok(target)
}

pub fn rollback_managed_binary(
    managed_dir: &Path,
    kind: ToolKind,
    active_jobs: usize,
) -> Result<PathBuf, ManagedError> {
    if active_jobs > 0 {
        return Err(ManagedError::ActiveJobs(active_jobs));
    }
    let target = managed_dir.join(kind.binary_name());
    let backup = managed_dir.join(format!("{}.bak", kind.binary_name()));
    if !backup.exists() {
        return Err(ManagedError::NoRollbackBackup);
    }
    fs::rename(&backup, &target)?;
    Ok(target)
}

pub fn remove_managed_binary(
    managed_dir: &Path,
    kind: ToolKind,
    active_jobs: usize,
) -> Result<bool, ManagedError> {
    if active_jobs > 0 {
        return Err(ManagedError::ActiveJobs(active_jobs));
    }
    let target = managed_dir.join(kind.binary_name());
    if !target.exists() {
        return Ok(false);
    }
    fs::remove_file(&target)?;
    Ok(true)
}

pub fn sha256_file_hex(path: &Path) -> Result<String, std::io::Error> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}
