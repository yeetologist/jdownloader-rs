use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub const SPEED_PROFILES_FILE: &str = "speed-profiles.json";
pub const SPEED_PROFILES_VERSION: u32 = 1;
const MAX_PROFILE_BYTES: u64 = 1024 * 1024;
const HARD_MAX_JOBS: u16 = 40;
const HARD_MAX_PER_HOST: u16 = 40;
const HARD_MAX_CONNECTIONS: u16 = 16;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpeedProfile {
    pub name: String,
    #[serde(default, alias = "global_speed_bps")]
    pub global_limit_bps: Option<u64>,
    #[serde(default)]
    pub max_jobs: Option<u16>,
    #[serde(default, alias = "max_per_host")]
    pub per_host: Option<u16>,
    #[serde(default, alias = "max_connections")]
    pub connections: Option<u16>,
}

impl SpeedProfile {
    #[must_use]
    pub fn clamped(&self) -> Self {
        Self {
            name: self.name.clone(),
            global_limit_bps: self.global_limit_bps,
            max_jobs: self.max_jobs.map(|v| v.clamp(1, HARD_MAX_JOBS)),
            per_host: self.per_host.map(|v| v.clamp(1, HARD_MAX_PER_HOST)),
            connections: self.connections.map(|v| v.clamp(1, HARD_MAX_CONNECTIONS)),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpeedProfileFile {
    pub version: u32,
    #[serde(default)]
    pub profiles: Vec<SpeedProfile>,
}

impl Default for SpeedProfileFile {
    fn default() -> Self {
        Self {
            version: SPEED_PROFILES_VERSION,
            profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum ProfileError {
    UnsupportedVersion(u32),
    InvalidFile(String),
    NotFound(String),
    Io(String),
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported speed-profiles.json version {v}"),
            Self::InvalidFile(msg) => write!(f, "invalid speed-profiles.json: {msg}"),
            Self::NotFound(name) => write!(f, "speed profile not found: {name}"),
            Self::Io(msg) => write!(f, "speed profile I/O error: {msg}"),
        }
    }
}

impl std::error::Error for ProfileError {}

pub fn load_profiles(state_root: &Path) -> Result<Vec<SpeedProfile>, ProfileError> {
    let path = state_root.join(SPEED_PROFILES_FILE);
    match path.symlink_metadata() {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(ProfileError::Io(err.to_string())),
        Ok(meta) if !meta.is_file() || meta.len() > MAX_PROFILE_BYTES => {
            return Err(ProfileError::InvalidFile(
                "must be a regular non-symlink file up to 1 MiB".to_owned(),
            ));
        }
        Ok(_) => {}
    }
    let raw = fs::read(&path).map_err(|err| ProfileError::Io(err.to_string()))?;
    let parsed: SpeedProfileFile =
        serde_json::from_slice(&raw).map_err(|err| ProfileError::InvalidFile(err.to_string()))?;
    if parsed.version != SPEED_PROFILES_VERSION {
        return Err(ProfileError::UnsupportedVersion(parsed.version));
    }
    Ok(parsed.profiles)
}

pub fn find_profile(state_root: &Path, name: &str) -> Result<SpeedProfile, ProfileError> {
    let target = name.trim();
    let profiles = load_profiles(state_root)?;
    profiles
        .into_iter()
        .find(|profile| profile.name.trim().eq_ignore_ascii_case(target))
        .map(|profile| profile.clamped())
        .ok_or_else(|| ProfileError::NotFound(target.to_owned()))
}
