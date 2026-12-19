use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::File,
    io::{self, Read, Write},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const FILE: &str = "waits.json";
pub const VERSION: u8 = 1;
pub const RETRY_BUDGET: u32 = 5;
pub const BUDGET_WAIT: Duration = Duration::from_mins(30);
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 65_536;
const MAX_DETAIL: usize = 96;
const MAX_HOST: usize = 253;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("waits.json: {0}")]
    Io(#[from] io::Error),
    #[error("waits.json is corrupt; remove it to clear all cooldowns")]
    Corrupt,
    #[error("waits.json has unsupported version {0}")]
    Version(u8),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Cause {
    IpBlocked,
    HostUnavailable,
    FileUnavailable,
    Connection,
    Retry,
}

impl Cause {
    #[must_use]
    pub fn host_wide(self) -> bool {
        matches!(self, Self::IpBlocked | Self::HostUnavailable)
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::IpBlocked => "ip-blocked",
            Self::HostUnavailable => "host-unavailable",
            Self::FileUnavailable => "file-unavailable",
            Self::Connection => "connection",
            Self::Retry => "retry",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    Host(String),
    Job(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClearJobResult {
    None,
    Cleared,
    PreservedServerDeadline(u64),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Wait {
    pub scope: Scope,
    pub cause: Cause,
    pub since_ms: u64,
    pub until_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_until_ms: Option<u64>,
    pub detail: String,
    #[serde(default)]
    pub retries: u32,
}

impl Wait {
    #[must_use]
    pub fn remaining(&self, now_ms: u64) -> Duration {
        let total = self.until_ms.saturating_sub(self.since_ms);
        Duration::from_millis(self.until_ms.saturating_sub(now_ms).min(total))
    }

    #[must_use]
    pub fn binding_server_deadline(&self, now_ms: u64) -> Option<u64> {
        self.server_until_ms.filter(|&deadline| deadline > now_ms)
    }

    #[must_use]
    pub fn eligible_for_retry_now(&self, now_ms: u64) -> bool {
        matches!(self.scope, Scope::Job(_))
            && !self.cause.host_wide()
            && self.binding_server_deadline(now_ms).is_none()
    }

    fn valid(&self) -> bool {
        let scope = match &self.scope {
            Scope::Host(host) => {
                !host.is_empty()
                    && host.len() <= MAX_HOST
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b))
            }
            Scope::Job(id) => *id > 0,
        };
        scope
            && self.until_ms >= self.since_ms
            && self
                .server_until_ms
                .is_none_or(|d| d >= self.since_ms && d <= self.until_ms)
            && self.detail.len() <= MAX_DETAIL
            && self
                .detail
                .bytes()
                .all(|b| b.is_ascii_graphic() || b == b' ')
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Deferral {
    pub cause: Cause,
    pub wait: Duration,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Waits {
    version: u8,
    entries: Vec<Wait>,
}

#[must_use]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn clean(detail: &str) -> String {
    detail
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_DETAIL)
        .collect()
}

impl Waits {
    pub fn load(root: &Path) -> Result<Self, Error> {
        let path = root.join(FILE);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        };
        if !file.metadata()?.is_file() {
            return Err(Error::Corrupt);
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(Error::Corrupt);
        }
        let waits: Self = serde_json::from_slice(&bytes).map_err(|_| Error::Corrupt)?;
        if waits.version != VERSION {
            return Err(Error::Version(waits.version));
        }
        if waits.entries.len() > MAX_ENTRIES || !waits.entries.iter().all(Wait::valid) {
            return Err(Error::Corrupt);
        }
        Ok(waits)
    }

    fn save(&self, root: &Path) -> Result<(), Error> {
        let bytes = serde_json::to_vec(self).map_err(|_| Error::Corrupt)?;
        let mut temp = tempfile::NamedTempFile::new_in(root)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(root.join(FILE)).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn update<T>(root: &Path, change: impl FnOnce(&mut Self) -> T) -> Result<T, Error> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(format!("{FILE}.lock")))?;
        lock.lock()?;
        let mut waits = Self::load(root)?;
        waits.version = VERSION;
        let before = waits.clone();
        let value = change(&mut waits);
        waits.prune(now_ms());
        if waits != before {
            waits.save(root)?;
        }
        Ok(value)
    }

    #[must_use]
    pub fn entries(&self) -> &[Wait] {
        &self.entries
    }

    pub fn prune(&mut self, now_ms: u64) {
        for wait in &mut self.entries {
            if now_ms < wait.since_ms {
                let total = wait.until_ms - wait.since_ms;
                wait.since_ms = now_ms;
                wait.until_ms = now_ms.saturating_add(total);
            }
        }
        self.entries
            .retain(|w| w.until_ms > now_ms || (w.cause == Cause::Retry && w.retries > 0));
    }

    #[must_use]
    pub fn blocking(&self, job: u64, host: &str, now_ms: u64) -> Option<&Wait> {
        self.entries
            .iter()
            .filter(|w| match &w.scope {
                Scope::Job(id) => *id == job,
                Scope::Host(name) => name.eq_ignore_ascii_case(host),
            })
            .filter(|w| !w.remaining(now_ms).is_zero())
            .max_by_key(|w| w.remaining(now_ms))
    }

    #[must_use]
    pub fn next_due(&self, now_ms: u64) -> Option<Duration> {
        self.entries
            .iter()
            .map(|w| w.remaining(now_ms))
            .filter(|left| !left.is_zero())
            .min()
    }

    fn job_retries(&self, job: u64) -> u32 {
        self.entries
            .iter()
            .find(|w| w.scope == Scope::Job(job))
            .map_or(0, |w| w.retries)
    }

    pub fn defer(
        &mut self,
        job: u64,
        host: &str,
        deferral: Deferral,
        detail: &str,
        now_ms: u64,
    ) -> Wait {
        self.defer_with_server_deadline(job, host, deferral, None, detail, now_ms)
    }

    pub fn defer_with_server_deadline(
        &mut self,
        job: u64,
        host: &str,
        deferral: Deferral,
        server_wait: Option<Duration>,
        detail: &str,
        now_ms: u64,
    ) -> Wait {
        let mut deferral = deferral;
        let mut retries = 0;
        if deferral.cause == Cause::Retry {
            retries = self.job_retries(job).saturating_add(1);
            if retries > RETRY_BUDGET {
                deferral = Deferral {
                    cause: Cause::FileUnavailable,
                    wait: BUDGET_WAIT.max(deferral.wait),
                };
                retries = 0;
            }
        }
        let wait = u64::try_from(deferral.wait.as_millis()).unwrap_or(u64::MAX);
        let until_ms = now_ms.saturating_add(wait);
        let server_until_ms = server_wait.filter(|d| !d.is_zero()).map(|d| {
            let ms = u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
            now_ms.saturating_add(ms).min(until_ms)
        });
        let scope = if deferral.cause.host_wide() {
            Scope::Host(host.to_ascii_lowercase())
        } else {
            Scope::Job(job)
        };
        let entry = Wait {
            scope: scope.clone(),
            cause: deferral.cause,
            since_ms: now_ms,
            until_ms,
            server_until_ms,
            detail: clean(detail),
            retries,
        };
        self.entries.retain(|w| w.scope != scope);
        if self.entries.len() < MAX_ENTRIES {
            self.entries.push(entry.clone());
        }
        entry
    }

    pub fn clear_job(&mut self, job: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|w| w.scope != Scope::Job(job));
        before != self.entries.len()
    }

    pub fn clear_eligible_job(&mut self, job: u64, now_ms: u64) -> ClearJobResult {
        let Some(pos) = self.entries.iter().position(|w| w.scope == Scope::Job(job)) else {
            return ClearJobResult::None;
        };
        if let Some(deadline) = self.entries[pos].binding_server_deadline(now_ms) {
            if self.entries[pos].until_ms > deadline {
                self.entries[pos].until_ms = deadline;
            }
            return ClearJobResult::PreservedServerDeadline(deadline);
        }
        if self.entries[pos].eligible_for_retry_now(now_ms) {
            self.entries.remove(pos);
            return ClearJobResult::Cleared;
        }
        ClearJobResult::None
    }

    pub fn clear_host(&mut self, host: &str) -> bool {
        let before = self.entries.len();
        self.entries
            .retain(|w| !matches!(&w.scope, Scope::Host(h) if h.eq_ignore_ascii_case(host)));
        before != self.entries.len()
    }

    pub fn clear_all(&mut self) -> usize {
        std::mem::take(&mut self.entries).len()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    jobs: HashMap<u64, Wait>,
    hosts: HashMap<String, Wait>,
}

impl Index {
    #[must_use]
    pub fn new(waits: &Waits) -> Self {
        let mut index = Self::default();
        for wait in &waits.entries {
            match &wait.scope {
                Scope::Job(job) => index.jobs.insert(*job, wait.clone()),
                Scope::Host(host) => index.hosts.insert(host.to_ascii_lowercase(), wait.clone()),
            };
        }
        index
    }

    #[must_use]
    pub fn blocking(&self, job: u64, host: &str, now_ms: u64) -> Option<&Wait> {
        [
            self.jobs.get(&job),
            self.hosts.get(&host.to_ascii_lowercase()),
        ]
        .into_iter()
        .flatten()
        .filter(|w| !w.remaining(now_ms).is_zero())
        .max_by_key(|w| w.remaining(now_ms))
    }
}

pub use crate::collection::ProviderKind as Provider;

const fn mins(n: u64) -> Duration {
    Duration::from_mins(n)
}

#[must_use]
pub fn status(provider: Provider, code: u16) -> Option<Deferral> {
    use Cause::{FileUnavailable as File, HostUnavailable as Host};
    let (cause, wait) = match (provider, code) {
        (Provider::Bunkr, 403) | (Provider::Rapidgator, 416) => (File, mins(10)),
        (Provider::Bunkr, 416) => (Host, Duration::from_secs(30)),
        (Provider::Bunkr, 429) | (Provider::Cyberfile, 503) => (File, mins(1)),
        (Provider::Bunkr, 502) | (Provider::Filester, 429) => (Host, mins(1)),
        (Provider::Bunkr, 503) | (Provider::Cyberfile, 416) => (File, mins(2)),
        (Provider::Cyberfile, 403 | 404)
        | (Provider::Keep2Share, 503)
        | (Provider::Turbobit | Provider::Rapidgator, 403 | 404 | 503) => (File, mins(5)),
        (Provider::Keep2Share | Provider::Turbobit, 429) => (Host, mins(3)),
        (Provider::Keep2Share, 404) => (File, mins(30)),
        (Provider::Rapidgator, 500) => (File, mins(60)),
        (_, 429) => (Host, mins(5)),
        (_, 408 | 503 | 504) => (File, mins(15)),
        _ => return None,
    };
    Some(Deferral { cause, wait })
}

#[must_use]
pub fn with_retry_after(deferral: Deferral, retry_after: Option<Duration>) -> Deferral {
    Deferral {
        cause: deferral.cause,
        wait: deferral.wait.max(retry_after.unwrap_or_default()),
    }
}

#[must_use]
pub const fn maintenance() -> Deferral {
    Deferral {
        cause: Cause::FileUnavailable,
        wait: mins(120),
    }
}

#[must_use]
pub const fn network() -> Deferral {
    Deferral {
        cause: Cause::Connection,
        wait: Duration::from_secs(15),
    }
}

#[must_use]
pub const fn unknown_io() -> Deferral {
    Deferral {
        cause: Cause::Connection,
        wait: mins(10),
    }
}

#[must_use]
pub const fn retry() -> Deferral {
    Deferral {
        cause: Cause::Retry,
        wait: Duration::ZERO,
    }
}

#[must_use]
pub const fn host_blocked() -> Deferral {
    Deferral {
        cause: Cause::HostUnavailable,
        wait: mins(30),
    }
}

#[must_use]
pub const fn temporary() -> Deferral {
    Deferral {
        cause: Cause::FileUnavailable,
        wait: mins(1),
    }
}
