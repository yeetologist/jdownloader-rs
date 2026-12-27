use crate::{
    insights::{Provider, write_atomic},
    providers,
};
use serde::{Deserialize, Serialize};
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};
use url::Url;

pub const FILE: &str = "speed-profiles.json";
pub const VERSION: u8 = 1;
pub const HARD_MAX_DOWNLOADS: usize = 40;
pub const HARD_MAX_CHUNKS_DIRECT: usize = providers::DIRECT_MAX_CHUNKS;
pub const HARD_MAX_CHUNKS_GOFILE: usize = providers::GOFILE.max_chunks;
pub const HARD_MAX_CHUNKS_BUNKR: usize = providers::BUNKR.max_chunks;
pub const HARD_MAX_CHUNKS_PIXELDRAIN: usize = providers::PIXELDRAIN.max_chunks;
pub const HARD_MAX_SIMULTAN_PIXELDRAIN: usize = match providers::PIXELDRAIN.max_simultaneous {
    Some(limit) => limit,
    None => HARD_MAX_DOWNLOADS,
};
pub const HARD_MAX_CHUNKS_FILESTER: usize = providers::FILESTER.max_chunks;
pub const HARD_MAX_CHUNKS_CYBERFILE: usize = providers::CYBERFILE.max_chunks;
pub const HARD_MAX_CHUNKS_GOOGLEDRIVE: usize = providers::GOOGLE_DRIVE.max_chunks;
pub const HARD_MAX_CHUNKS_MEDIAFIRE: usize = providers::MEDIAFIRE.max_chunks;
pub const HARD_MAX_CHUNKS_RAPIDGATOR: usize = providers::RAPIDGATOR.max_chunks;
pub const HARD_MAX_SIMULTAN_RAPIDGATOR: usize = match providers::RAPIDGATOR.max_simultaneous {
    Some(limit) => limit,
    None => HARD_MAX_DOWNLOADS,
};
const MAX_PROFILES: usize = 64;
const MAX_HOST_RULES: usize = 128;
const MAX_FILE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Error {
    InvalidName,
    InvalidPattern,
    InvalidVersion(u8),
    InvalidLimit(&'static str),
    NotFound(String),
    TooManyProfiles,
    TooManyRules,
    Corrupt,
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName => f.write_str("invalid speed profile name"),
            Self::InvalidPattern => f.write_str("invalid host policy pattern"),
            Self::InvalidVersion(v) => write!(f, "unsupported speed-profiles.json version {v}"),
            Self::InvalidLimit(msg) => write!(f, "invalid profile limit: {msg}"),
            Self::NotFound(name) => write!(f, "speed profile not found: {name}"),
            Self::TooManyProfiles => f.write_str("speed profile limit exceeded"),
            Self::TooManyRules => f.write_str("host policy limit exceeded"),
            Self::Corrupt => f.write_str("corrupt speed-profiles.json"),
            Self::Io(msg) => write!(f, "speed profile storage error: {msg}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProviderCaps {
    pub provider: Provider,
    pub max_connections: usize,
    pub max_simultaneous: usize,
}

impl ProviderCaps {
    const fn from_spec(provider: Provider, spec: &providers::Spec) -> Self {
        Self {
            provider,
            max_connections: spec.max_chunks,
            max_simultaneous: match spec.max_simultaneous {
                Some(limit) => limit,
                None => HARD_MAX_DOWNLOADS,
            },
        }
    }

    #[must_use]
    pub const fn for_provider(provider: Provider) -> Self {
        match provider {
            Provider::Bunkr => Self {
                provider,
                max_connections: HARD_MAX_CHUNKS_BUNKR,
                max_simultaneous: HARD_MAX_DOWNLOADS,
            },
            Provider::GoFile => Self {
                provider,
                max_connections: HARD_MAX_CHUNKS_GOFILE,
                max_simultaneous: HARD_MAX_DOWNLOADS,
            },
            Provider::Pixeldrain => Self {
                provider,
                max_connections: HARD_MAX_CHUNKS_PIXELDRAIN,
                max_simultaneous: HARD_MAX_SIMULTAN_PIXELDRAIN,
            },
            Provider::Filester => Self {
                provider,
                max_connections: HARD_MAX_CHUNKS_FILESTER,
                max_simultaneous: HARD_MAX_DOWNLOADS,
            },
            Provider::Cyberfile => Self {
                provider,
                max_connections: HARD_MAX_CHUNKS_CYBERFILE,
                max_simultaneous: HARD_MAX_DOWNLOADS,
            },
            Provider::Uploadrar => Self::from_spec(provider, &providers::UPLOADRAR),
            Provider::Katfile => Self::from_spec(provider, &providers::KATFILE),
            Provider::Lulustream => Self::from_spec(provider, &providers::LULUSTREAM),
            Provider::KvsDemo => Self::from_spec(provider, &providers::KVS_DEMO),
            Provider::Streamcash => Self::from_spec(provider, &providers::STREAMCASH),
            Provider::My3cloud => Self::from_spec(provider, &providers::MY3CLOUD),
            Provider::GoogleDrive => Self::from_spec(provider, &providers::GOOGLE_DRIVE),
            Provider::Mediafire => Self::from_spec(provider, &providers::MEDIAFIRE),
            Provider::Keep2Share => Self::from_spec(provider, &providers::KEEP2SHARE),
            Provider::Turbobit => Self::from_spec(provider, &providers::TURBOBIT),
            Provider::Rapidgator => Self::from_spec(provider, &providers::RAPIDGATOR),
            Provider::Xfs => Self::from_spec(provider, &providers::XFS),
            Provider::Kvs => Self::from_spec(provider, &providers::KVS),
            Provider::YetiShare => Self::from_spec(provider, &providers::YETISHARE),
            Provider::Templates => Self::from_spec(provider, &providers::TEMPLATES),
            Provider::Hosts => Self::from_spec(provider, &providers::HOSTS),
            Provider::Decrypters => Self::from_spec(provider, &providers::DECRYPTERS),
            Provider::Direct | Provider::Media => Self {
                provider,
                max_connections: HARD_MAX_CHUNKS_DIRECT,
                max_simultaneous: HARD_MAX_DOWNLOADS,
            },
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HostPolicy {
    pub host_pattern: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub speed_bps: Option<u64>,
    pub max_simultaneous: Option<usize>,
    pub max_connections: Option<usize>,
}

const fn default_true() -> bool {
    true
}

impl HostPolicy {
    pub fn validate(&self) -> Result<(), Error> {
        let pattern = self.host_pattern.trim();
        if pattern.is_empty()
            || pattern.len() > 128
            || pattern.chars().any(char::is_whitespace)
            || pattern.chars().any(char::is_control)
        {
            return Err(Error::InvalidPattern);
        }
        if let Some(0) = self.max_simultaneous {
            return Err(Error::InvalidLimit("max_simultaneous must be >= 1"));
        }
        if let Some(0) = self.max_connections {
            return Err(Error::InvalidLimit("max_connections must be >= 1"));
        }
        Ok(())
    }

    #[must_use]
    pub fn matches(&self, host: &str, provider: Provider) -> bool {
        if !self.enabled {
            return false;
        }
        let pat = self.host_pattern.trim().to_ascii_lowercase();
        let host_lc = host.to_ascii_lowercase();
        if pat == provider.as_str() {
            return true;
        }
        if let Some(suffix) = pat.strip_prefix("*.") {
            return host_lc == suffix || host_lc.ends_with(&format!(".{suffix}"));
        }
        host_lc == pat
            || providers::host_provider(&pat).is_some_and(|kind| {
                providers::spec(kind).is_some_and(|spec| {
                    spec.domains.contains(&pat.as_str())
                        && spec
                            .domains
                            .iter()
                            .any(|domain| providers::on_domain(&host_lc, domain))
                })
            })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SpeedProfile {
    pub name: String,
    #[serde(default, alias = "global_limit_bps")]
    pub global_speed_bps: Option<u64>,
    #[serde(default)]
    pub max_jobs: Option<usize>,
    #[serde(default, alias = "per_host")]
    pub max_per_host: Option<usize>,
    #[serde(default, alias = "connections")]
    pub max_connections: Option<usize>,
    #[serde(default)]
    pub host_policies: Vec<HostPolicy>,
}

impl SpeedProfile {
    pub fn validate(&self) -> Result<(), Error> {
        validate_name(&self.name)?;
        if let Some(0) = self.max_jobs {
            return Err(Error::InvalidLimit("max_jobs must be >= 1"));
        }
        if let Some(0) = self.max_per_host {
            return Err(Error::InvalidLimit("max_per_host must be >= 1"));
        }
        if let Some(0) = self.max_connections {
            return Err(Error::InvalidLimit("max_connections must be >= 1"));
        }
        if self.host_policies.len() > MAX_HOST_RULES {
            return Err(Error::TooManyRules);
        }
        for rule in &self.host_policies {
            rule.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EffectivePolicy {
    pub profile_name: Option<String>,
    pub provider: Provider,
    pub host: String,
    pub matched_host_pattern: Option<String>,
    pub global_speed_bps: Option<u64>,
    pub effective_speed_bps: Option<u64>,
    pub requested_jobs: usize,
    pub effective_jobs: usize,
    pub requested_per_host: usize,
    pub effective_per_host: usize,
    pub requested_connections: usize,
    pub effective_connections: usize,
    pub provider_caps: ProviderCaps,
    pub clamped_by_provider: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProfileStore {
    pub version: u8,
    pub active: Option<String>,
    pub profiles: Vec<SpeedProfile>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            version: VERSION,
            active: None,
            profiles: Vec::new(),
        }
    }
}

impl ProfileStore {
    pub fn load(root: &Path) -> Result<Self, Error> {
        let path = root.join(FILE);
        let _lock = lock_file(&lock_path(root))?;
        read_unlocked(&path)
    }

    pub fn save(&self, root: &Path) -> Result<(), Error> {
        self.validate()?;
        let path = root.join(FILE);
        let _lock = lock_file(&lock_path(root))?;
        let data = serde_json::to_vec_pretty(self).map_err(|_| Error::Corrupt)?;
        write_atomic(&path, &data)?;
        Ok(())
    }

    pub fn validate(&self) -> Result<(), Error> {
        if self.version != VERSION {
            return Err(Error::InvalidVersion(self.version));
        }
        if self.profiles.len() > MAX_PROFILES {
            return Err(Error::TooManyProfiles);
        }
        for profile in &self.profiles {
            profile.validate()?;
        }
        if let Some(active) = &self.active
            && !self.profiles.iter().any(|p| p.name == *active)
        {
            return Err(Error::NotFound(active.clone()));
        }
        Ok(())
    }

    #[must_use]
    pub fn active_profile(&self) -> Option<&SpeedProfile> {
        let name = self.active.as_deref()?;
        self.profiles.iter().find(|p| p.name == name)
    }

    #[must_use]
    pub fn find(&self, name: &str) -> Option<&SpeedProfile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    pub fn upsert(&mut self, profile: SpeedProfile) -> Result<(), Error> {
        profile.validate()?;
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.name == profile.name) {
            *existing = profile;
            return Ok(());
        }
        if self.profiles.len() >= MAX_PROFILES {
            return Err(Error::TooManyProfiles);
        }
        self.profiles.push(profile);
        Ok(())
    }

    pub fn upsert_host_policy(
        &mut self,
        profile_name: &str,
        policy: HostPolicy,
    ) -> Result<(), Error> {
        policy.validate()?;
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| p.name == profile_name)
            .ok_or_else(|| Error::NotFound(profile_name.to_owned()))?;
        let key = policy.host_pattern.trim().to_ascii_lowercase();
        if let Some(existing) = profile
            .host_policies
            .iter_mut()
            .find(|r| r.host_pattern.trim().to_ascii_lowercase() == key)
        {
            *existing = policy;
            return Ok(());
        }
        if profile.host_policies.len() >= MAX_HOST_RULES {
            return Err(Error::TooManyRules);
        }
        profile.host_policies.push(policy);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), Error> {
        let before = self.profiles.len();
        self.profiles.retain(|p| p.name != name);
        if self.profiles.len() == before {
            return Err(Error::NotFound(name.to_owned()));
        }
        if self.active.as_deref() == Some(name) {
            self.active = None;
        }
        Ok(())
    }

    pub fn activate(&mut self, name: &str) -> Result<&SpeedProfile, Error> {
        if !self.profiles.iter().any(|p| p.name == name) {
            return Err(Error::NotFound(name.to_owned()));
        }
        self.active = Some(name.to_owned());
        self.profiles
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| Error::NotFound(name.to_owned()))
    }

    pub fn deactivate(&mut self) {
        self.active = None;
    }

    #[must_use]
    pub fn resolve_for_url(
        &self,
        raw_url: &str,
        base_jobs: usize,
        base_per_host: usize,
        base_connections: usize,
    ) -> EffectivePolicy {
        let provider = Provider::classify(raw_url);
        let host = Url::parse(raw_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .unwrap_or_default();
        let caps = ProviderCaps::for_provider(provider);

        let profile = self.active_profile();
        let matched =
            profile.and_then(|p| p.host_policies.iter().find(|r| r.matches(&host, provider)));

        let req_jobs = profile.and_then(|p| p.max_jobs).unwrap_or(base_jobs).max(1);
        let req_per_host = matched
            .and_then(|r| r.max_simultaneous)
            .or_else(|| profile.and_then(|p| p.max_per_host))
            .unwrap_or(base_per_host)
            .max(1);
        let req_connections = matched
            .and_then(|r| r.max_connections)
            .or_else(|| profile.and_then(|p| p.max_connections))
            .unwrap_or(base_connections)
            .max(1);

        let eff_jobs = req_jobs.min(HARD_MAX_DOWNLOADS);
        let eff_per_host = req_per_host.min(caps.max_simultaneous).min(eff_jobs);
        let eff_connections = req_connections.min(caps.max_connections);
        let clamped =
            eff_jobs < req_jobs || eff_per_host < req_per_host || eff_connections < req_connections;

        let global_speed_bps = profile.and_then(|p| p.global_speed_bps).filter(|&v| v > 0);
        let host_speed = matched.and_then(|r| r.speed_bps).filter(|&v| v > 0);
        let effective_speed_bps = match (global_speed_bps, host_speed) {
            (Some(g), Some(h)) => Some(g.min(h)),
            (Some(g), None) => Some(g),
            (None, Some(h)) => Some(h),
            (None, None) => None,
        };

        EffectivePolicy {
            profile_name: profile.map(|p| p.name.clone()),
            provider,
            host,
            matched_host_pattern: matched.map(|r| r.host_pattern.clone()),
            global_speed_bps,
            effective_speed_bps,
            requested_jobs: req_jobs,
            effective_jobs: eff_jobs,
            requested_per_host: req_per_host,
            effective_per_host: eff_per_host,
            requested_connections: req_connections,
            effective_connections: eff_connections,
            provider_caps: caps,
            clamped_by_provider: clamped,
        }
    }
}

pub fn validate_name(name: &str) -> Result<(), Error> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || trimmed != name
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b' '))
    {
        return Err(Error::InvalidName);
    }
    Ok(())
}

fn lock_path(root: &Path) -> PathBuf {
    root.join("speed-profiles.lock")
}

fn read_unlocked(path: &Path) -> Result<ProfileStore, Error> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ProfileStore::default()),
        Err(e) => return Err(e.into()),
        Ok(m) => m,
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Err(Error::Corrupt);
    }
    let bytes = fs::read(path)?;
    let store: ProfileStore = serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt)?;
    store.validate()?;
    Ok(store)
}

fn lock_file(path: &Path) -> Result<fs::File, Error> {
    let file = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    file.lock()?;
    Ok(file)
}
