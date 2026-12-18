use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub const FILE: &str = "conflicts.json";
pub const POLICY_FILE: &str = "engine-policy.json";
pub const VERSION: u8 = 1;
pub const DEFAULT_FORCED: u16 = 5;
pub const MAX_FORCED: u16 = 40;
const RENAME_ATTEMPTS: u32 = 10;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 65_536;
const MAX_DETAIL: usize = 96;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}: {1}")]
    Io(&'static str, io::Error),
    #[error("{0} is corrupt; fix or remove it")]
    Corrupt(&'static str),
    #[error("{0} has unsupported version {1}")]
    Version(&'static str, u8),
    #[error("forced downloads must be between 1 and {MAX_FORCED}")]
    Forced,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IfExists {
    #[default]
    Ask,
    Skip,
    Rename,
    Reuse,
}

impl IfExists {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Skip => "skip",
            Self::Rename => "rename",
            Self::Reuse => "reuse",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        [Self::Ask, Self::Skip, Self::Rename, Self::Reuse]
            .into_iter()
            .find(|p| p.name() == raw)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Policy {
    version: u8,
    pub if_exists: IfExists,
    pub max_forced: u16,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            version: VERSION,
            if_exists: IfExists::Ask,
            max_forced: DEFAULT_FORCED,
        }
    }
}

trait Stored: Serialize + DeserializeOwned + Default {
    const NAME: &'static str;
    fn version(&self) -> u8;
    fn valid(&self) -> bool;
}

fn load<T: Stored>(root: &Path) -> Result<T, Error> {
    let io = |e| Error::Io(T::NAME, e);
    let file = match File::open(root.join(T::NAME)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => return Err(io(error)),
    };
    if !file.metadata().map_err(io)?.is_file() {
        return Err(Error::Corrupt(T::NAME));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Corrupt(T::NAME));
    }
    let value: T = serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt(T::NAME))?;
    if value.version() != VERSION {
        return Err(Error::Version(T::NAME, value.version()));
    }
    if !value.valid() {
        return Err(Error::Corrupt(T::NAME));
    }
    Ok(value)
}

fn update<T: Stored + PartialEq + Clone, R>(
    root: &Path,
    change: impl FnOnce(&mut T) -> R,
) -> Result<R, Error> {
    let io = |e| Error::Io(T::NAME, e);
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(format!("{}.lock", T::NAME)))
        .map_err(io)?;
    lock.lock().map_err(io)?;
    let mut value: T = load(root)?;
    let before = value.clone();
    let result = change(&mut value);
    if value != before {
        if !value.valid() {
            return Err(Error::Corrupt(T::NAME));
        }
        let bytes = serde_json::to_vec(&value).map_err(|_| Error::Corrupt(T::NAME))?;
        let mut temp = tempfile::NamedTempFile::new_in(root).map_err(io)?;
        temp.write_all(&bytes).map_err(io)?;
        temp.as_file().sync_all().map_err(io)?;
        temp.persist(root.join(T::NAME)).map_err(|e| io(e.error))?;
    }
    Ok(result)
}

impl Stored for Policy {
    const NAME: &'static str = POLICY_FILE;
    fn version(&self) -> u8 {
        self.version
    }
    fn valid(&self) -> bool {
        (1..=MAX_FORCED).contains(&self.max_forced)
    }
}

impl Policy {
    pub fn load(root: &Path) -> Result<Self, Error> {
        load(root)
    }

    pub fn set_if_exists(root: &Path, value: IfExists) -> Result<Self, Error> {
        update(root, |p: &mut Self| {
            p.if_exists = value;
            *p
        })
    }

    pub fn set_forced(root: &Path, value: u16) -> Result<Self, Error> {
        if !(1..=MAX_FORCED).contains(&value) {
            return Err(Error::Forced);
        }
        update(root, |p: &mut Self| {
            p.max_forced = value;
            *p
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    pub len: u64,
    pub modified_ns: u64,
    pub dev: u64,
    pub ino: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Existing {
    Absent,
    File(Identity),
    Unsafe,
}

impl Existing {
    pub fn of(path: &Path) -> io::Result<Self> {
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::Absent),
            Err(error) => return Err(error),
        };
        if !meta.is_file() {
            return Ok(Self::Unsafe);
        }
        let modified_ns = meta
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
        #[cfg(unix)]
        let (dev, ino) = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino())
        };
        #[cfg(not(unix))]
        let (dev, ino) = (0, 0);
        Ok(Self::File(Identity {
            len: meta.len(),
            modified_ns,
            dev,
            ino,
        }))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decision {
    Skip,
    Rename,
    Reuse,
    Replace,
}

impl Decision {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Rename => "rename",
            Self::Reuse => "reuse",
            Self::Replace => "replace",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        [Self::Skip, Self::Rename, Self::Reuse, Self::Replace]
            .into_iter()
            .find(|d| d.name() == raw)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub job: u64,
    pub path: PathBuf,
    pub existing: Option<Identity>,
    pub since_ms: u64,
    pub decision: Option<Decision>,
    pub detail: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Conflicts {
    version: u8,
    entries: Vec<Conflict>,
}

impl Stored for Conflicts {
    const NAME: &'static str = FILE;
    fn version(&self) -> u8 {
        self.version
    }
    fn valid(&self) -> bool {
        self.entries.len() <= MAX_ENTRIES
            && self.entries.iter().all(|c| {
                c.job > 0
                    && c.path.is_absolute()
                    && c.detail.len() <= MAX_DETAIL
                    && c.detail.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
                    && (c.decision != Some(Decision::Replace) || c.existing.is_some())
            })
    }
}

fn clean(detail: &str) -> String {
    detail
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_DETAIL)
        .collect()
}

impl Conflicts {
    pub fn load(root: &Path) -> Result<Self, Error> {
        load(root)
    }

    pub fn update<R>(root: &Path, change: impl FnOnce(&mut Self) -> R) -> Result<R, Error> {
        update(root, |c: &mut Self| {
            c.version = VERSION;
            change(c)
        })
    }

    #[must_use]
    pub fn entries(&self) -> &[Conflict] {
        &self.entries
    }

    #[must_use]
    pub fn get(&self, job: u64) -> Option<&Conflict> {
        self.entries.iter().find(|c| c.job == job)
    }

    pub fn record(
        &mut self,
        job: u64,
        path: &Path,
        existing: Option<Identity>,
        detail: &str,
        now_ms: u64,
    ) -> Conflict {
        if let Some(current) = self.get(job)
            && current.path == path
            && current.existing == existing
            && current.decision.is_none()
        {
            return current.clone();
        }
        self.remove(job);
        let entry = Conflict {
            job,
            path: path.to_owned(),
            existing,
            since_ms: now_ms,
            decision: None,
            detail: clean(detail),
        };
        if self.entries.len() < MAX_ENTRIES {
            self.entries.push(entry.clone());
        }
        entry
    }

    pub fn decide(&mut self, job: u64, decision: Decision) -> Option<Conflict> {
        let entry = self.entries.iter_mut().find(|c| c.job == job)?;
        if decision == Decision::Replace && entry.existing.is_none() {
            return None;
        }
        entry.decision = Some(decision);
        Some(entry.clone())
    }

    pub fn remove(&mut self, job: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|c| c.job != job);
        before != self.entries.len()
    }
}

fn split(name: &str) -> (&str, Option<&str>) {
    let Some(dot) = name.rfind('.') else {
        return (name, None);
    };
    let base = name[..dot].trim_end_matches('.');
    (base, Some(&name[dot + 1..]))
}

#[must_use]
pub fn renamed(name: &str, free: impl Fn(&str) -> bool) -> Option<String> {
    let (mut base, extension) = split(name);
    let mut counter: u32 = 2;
    if let Some((stem, digits)) = base.rsplit_once('_')
        && (1..=5).contains(&digits.len())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && let Ok(previous) = digits.parse::<u32>()
    {
        counter = previous + 1;
        base = stem;
    }
    (0..RENAME_ATTEMPTS)
        .map(|step| {
            let suffix = counter + step;
            extension.map_or_else(
                || format!("{base}_{suffix}"),
                |ext| format!("{base}_{suffix}.{ext}"),
            )
        })
        .find(|candidate| free(candidate))
}
