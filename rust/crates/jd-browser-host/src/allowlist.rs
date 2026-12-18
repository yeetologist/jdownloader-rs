use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, Read},
    path::Path,
};

pub const DEFAULT_FIREFOX_EXTENSION_ID: &str = "jdownloader-companion@jdownloader-rs.local";
const MAX_ALLOWLIST_BYTES: u64 = 16 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum AllowlistError {
    #[error("invalid Chromium extension origin: {0}")]
    InvalidChromiumOrigin(String),
    #[error("invalid Firefox extension id: {0}")]
    InvalidFirefoxId(String),
    #[error("allowlist file exceeds {MAX_ALLOWLIST_BYTES} bytes")]
    FileTooLarge,
    #[error("failed to read allowlist file: {0}")]
    Io(#[from] io::Error),
    #[error("failed to parse allowlist JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("caller extension id is missing or not allowlisted")]
    Unauthorized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowlistFile {
    #[serde(default)]
    chromium_origins: Vec<String>,
    #[serde(default)]
    firefox_extensions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowlist {
    chromium_origins: BTreeSet<String>,
    firefox_extensions: BTreeSet<String>,
}

impl Default for Allowlist {
    fn default() -> Self {
        let mut firefox_extensions = BTreeSet::new();
        firefox_extensions.insert(DEFAULT_FIREFOX_EXTENSION_ID.to_owned());
        Self {
            chromium_origins: BTreeSet::new(),
            firefox_extensions,
        }
    }
}

impl Allowlist {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_file(path: &Path) -> Result<Self, AllowlistError> {
        let meta = path.metadata()?;
        if !meta.is_file() || meta.len() > MAX_ALLOWLIST_BYTES {
            return Err(AllowlistError::FileTooLarge);
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_ALLOWLIST_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_ALLOWLIST_BYTES {
            return Err(AllowlistError::FileTooLarge);
        }
        let parsed: AllowlistFile = serde_json::from_slice(&bytes)?;
        let mut list = Self {
            chromium_origins: BTreeSet::new(),
            firefox_extensions: BTreeSet::new(),
        };
        for origin in parsed.chromium_origins {
            list.add_chromium_origin(&origin)?;
        }
        for id in parsed.firefox_extensions {
            list.add_firefox_extension(&id)?;
        }
        Ok(list)
    }

    pub fn add_chromium_origin(&mut self, origin: &str) -> Result<(), AllowlistError> {
        validate_chromium_origin(origin)?;
        self.chromium_origins.insert(origin.to_owned());
        Ok(())
    }

    pub fn add_firefox_extension(&mut self, id: &str) -> Result<(), AllowlistError> {
        validate_firefox_id(id)?;
        self.firefox_extensions.insert(id.to_owned());
        Ok(())
    }

    pub fn verify_caller(&self, caller: Option<&str>) -> Result<(), AllowlistError> {
        let Some(candidate) = caller else {
            return Err(AllowlistError::Unauthorized);
        };
        if self.chromium_origins.contains(candidate) || self.firefox_extensions.contains(candidate)
        {
            return Ok(());
        }
        Err(AllowlistError::Unauthorized)
    }

    #[must_use]
    pub fn chromium_origins(&self) -> Vec<String> {
        self.chromium_origins.iter().cloned().collect()
    }

    #[must_use]
    pub fn firefox_extensions(&self) -> Vec<String> {
        self.firefox_extensions.iter().cloned().collect()
    }
}

pub fn validate_chromium_origin(origin: &str) -> Result<(), AllowlistError> {
    let Some(rest) = origin.strip_prefix("chrome-extension://") else {
        return Err(AllowlistError::InvalidChromiumOrigin(origin.to_owned()));
    };
    let Some(id) = rest.strip_suffix('/') else {
        return Err(AllowlistError::InvalidChromiumOrigin(origin.to_owned()));
    };
    if id.len() != 32 || !id.bytes().all(|byte| (b'a'..=b'p').contains(&byte)) {
        return Err(AllowlistError::InvalidChromiumOrigin(origin.to_owned()));
    }
    Ok(())
}

pub fn validate_firefox_id(id: &str) -> Result<(), AllowlistError> {
    if id.is_empty() || id.len() > 128 || id.contains('*') || id.chars().any(char::is_control) {
        return Err(AllowlistError::InvalidFirefoxId(id.to_owned()));
    }
    if id.starts_with('{') && id.ends_with('}') {
        let inner = &id[1..id.len() - 1];
        let valid_uuid =
            inner.len() == 36 && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        if valid_uuid {
            return Ok(());
        }
        return Err(AllowlistError::InvalidFirefoxId(id.to_owned()));
    }
    let Some((user, domain)) = id.split_once('@') else {
        return Err(AllowlistError::InvalidFirefoxId(id.to_owned()));
    };
    let valid_user = !user.is_empty()
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    let valid_domain = !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    if valid_user && valid_domain {
        Ok(())
    } else {
        Err(AllowlistError::InvalidFirefoxId(id.to_owned()))
    }
}

#[must_use]
pub fn extract_browser_caller(positional: &[String]) -> Option<String> {
    if let Some(first) = positional.first()
        && first.starts_with("chrome-extension://")
    {
        return Some(first.clone());
    }
    if positional.len() >= 2 {
        return Some(positional[1].clone());
    }
    positional.first().cloned()
}
