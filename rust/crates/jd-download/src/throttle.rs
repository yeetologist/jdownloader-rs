use crate::{
    checkpoint::JobId,
    writecancel::{Cancelled, MAX_WRITE, Stage},
};
use jd_form::cancel::CancelToken;
use std::{
    collections::{HashMap, VecDeque},
    fmt, fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub type Body = Box<dyn Read + Send>;
const POLL: Duration = Duration::from_millis(50);
const BYTE: u128 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidRate,
    Overflow,
    InvalidRoot,
    InvalidFile,
    Poisoned,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidRate => "expected a nonnegative byte rate with an optional unit",
            Self::Overflow => "byte rate exceeds the supported range",
            Self::InvalidRoot => "expected a bandwidth settings directory",
            Self::InvalidFile => "invalid bandwidth setting",
            Self::Poisoned => "bandwidth accounting unavailable",
        })
    }
}

impl std::error::Error for Error {}

pub fn parse(rate: &str) -> Result<u64, Error> {
    let rate = rate.trim();
    let digits = rate.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return Err(Error::InvalidRate);
    }
    let (number, unit) = rate.split_at(digits);
    let unit = unit.trim().to_ascii_lowercase();
    let factor = match unit.strip_suffix("/s").unwrap_or(&unit) {
        "" | "b" => 1,
        "kb" => 1_000,
        "mb" => 1_000_000,
        "gb" => 1_000_000_000,
        "tb" => 1_000_000_000_000,
        "kib" => 1 << 10,
        "mib" => 1 << 20,
        "gib" => 1 << 30,
        "tib" => 1 << 40,
        _ => return Err(Error::InvalidRate),
    };
    number
        .parse::<u64>()
        .map_err(|_| Error::Overflow)?
        .checked_mul(factor)
        .ok_or(Error::Overflow)
}

fn path(root: &Path, id: Option<JobId>) -> PathBuf {
    match id {
        Some(JobId(n)) => root.join(format!("bandwidth-{n}")),
        None => root.join("bandwidth"),
    }
}

pub fn set(root: &Path, id: Option<JobId>, bytes_per_second: u64) -> io::Result<()> {
    let mut file = NamedTempFile::new_in(root)?;
    writeln!(file, "{bytes_per_second}")?;
    file.as_file().sync_all()?;
    file.persist(path(root, id)).map_err(|e| e.error)?;
    Ok(())
}

fn load(path: &Path) -> io::Result<u64> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
        Ok(meta) if meta.is_file() && meta.len() <= 21 => (),
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                Error::InvalidFile,
            ));
        }
    }
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, Error::InvalidFile))
}

struct Bucket {
    rate: u64,
    credit: u128,
    updated: Instant,
    checked: Option<Instant>,
    changed: Instant,
}

impl Bucket {
    fn new(now: Instant) -> Self {
        Self {
            rate: 0,
            credit: 0,
            updated: now,
            checked: None,
            changed: now,
        }
    }

    fn refresh(&mut self, root: &Path, id: Option<JobId>, now: Instant) -> io::Result<()> {
        if self
            .checked
            .is_none_or(|last| now.duration_since(last) >= POLL)
        {
            let rate = load(&path(root, id))?;
            if rate != self.rate {
                self.changed = now;
                self.rate = rate;
                self.credit = 0;
                self.updated = now;
            }
            self.checked = Some(now);
        }
        self.refill(now);
        Ok(())
    }

    fn refill(&mut self, now: Instant) {
        let elapsed = now.duration_since(self.updated).as_nanos();
        let rate = u128::from(self.rate);
        let cap = BYTE + rate * POLL.as_nanos();
        self.credit = self
            .credit
            .saturating_add(elapsed.saturating_mul(rate))
            .min(cap);
        self.updated = now;
    }

    fn available(&self) -> usize {
        if self.rate == 0 {
            usize::MAX
        } else {
            usize::try_from(self.credit / BYTE).unwrap_or(usize::MAX)
        }
    }

    fn refund(&mut self, reserved: Instant, bytes: usize) {
        if self.rate != 0 && reserved >= self.changed {
            self.credit += bytes as u128 * BYTE;
        }
    }

    fn charge(&mut self, bytes: usize) {
        if self.rate != 0 {
            self.credit -= bytes as u128 * BYTE;
        }
    }
}

struct Job {
    bucket: Bucket,
    readers: VecDeque<u64>,
}

struct State {
    global: Bucket,
    jobs: HashMap<JobId, Job>,
    waiting: VecDeque<JobId>,
    next: u64,
}

impl State {
    fn enqueue(&mut self, id: JobId) -> u64 {
        let job = self.jobs.entry(id).or_insert_with(|| Job {
            bucket: Bucket::new(Instant::now()),
            readers: VecDeque::new(),
        });
        if job.readers.is_empty() {
            self.waiting.push_back(id);
        }
        self.next = self.next.wrapping_add(1);
        job.readers.push_back(self.next);
        self.next
    }

    fn withdraw(&mut self, id: JobId, ticket: u64) {
        if let Some(job) = self.jobs.get_mut(&id) {
            job.readers.retain(|n| *n != ticket);
            self.waiting.retain(|other| *other != id);
            if !job.readers.is_empty() {
                self.waiting.push_back(id);
            }
        }
    }

    fn grant(&mut self, root: &Path, id: JobId, ticket: u64, wanted: usize) -> io::Result<usize> {
        let now = Instant::now();
        self.global.refresh(root, None, now)?;
        let job = self
            .jobs
            .get_mut(&id)
            .ok_or_else(|| io::Error::other(Error::Poisoned))?;
        job.bucket.refresh(root, Some(id), now)?;
        let count = wanted
            .min(self.global.available())
            .min(job.bucket.available());
        if count == 0 || job.readers.front() != Some(&ticket) {
            return Ok(0);
        }
        if self.global.rate != 0 {
            for other in self.waiting.iter().take_while(|other| **other != id) {
                if let Some(job) = self.jobs.get_mut(other) {
                    job.bucket.refill(now);
                    if job.bucket.available() > 0 {
                        return Ok(0);
                    }
                }
            }
        }
        self.global.charge(count);
        if let Some(job) = self.jobs.get_mut(&id) {
            job.bucket.charge(count);
        }
        Ok(count)
    }
}

struct Shared {
    root: PathBuf,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Clone)]
pub struct Limits(Arc<Shared>);

impl Limits {
    pub fn open(root: &Path) -> io::Result<Self> {
        if !root.metadata()?.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                Error::InvalidRoot,
            ));
        }
        let now = Instant::now();
        let mut global = Bucket::new(now);
        global.refresh(root, None, now)?;
        Ok(Self(Arc::new(Shared {
            root: root.to_owned(),
            state: Mutex::new(State {
                global,
                jobs: HashMap::new(),
                waiting: VecDeque::new(),
                next: 0,
            }),
            changed: Condvar::new(),
        })))
    }

    #[must_use]
    pub fn wrap(&self, id: JobId, body: Body, token: CancelToken) -> Body {
        Box::new(Reader {
            shared: Arc::clone(&self.0),
            id,
            body,
            token,
        })
    }
}

struct Reader {
    shared: Arc<Shared>,
    id: JobId,
    body: Body,
    token: CancelToken,
}

impl Reader {
    fn reserve(&self, wanted: usize) -> io::Result<(Instant, usize)> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| io::Error::other(Error::Poisoned))?;
        let ticket = state.enqueue(self.id);
        let result = loop {
            if self.token.is_cancelled() {
                break Err(io::Error::other(Cancelled(Stage::Read)));
            }
            match state.grant(&self.shared.root, self.id, ticket, wanted) {
                Ok(0) => (),
                result => break result,
            }
            (state, _) = self
                .shared
                .changed
                .wait_timeout(state, Duration::from_millis(10))
                .map_err(|_| io::Error::other(Error::Poisoned))?;
        };
        state.withdraw(self.id, ticket);
        self.shared.changed.notify_all();
        result.map(|count| (state.global.updated, count))
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let (reserved, granted) = self.reserve(buf.len().min(MAX_WRITE))?;
        let result = self.body.read(&mut buf[..granted]);
        let used = result.as_ref().copied().unwrap_or_default();
        if used < granted {
            let refund = granted - used;
            let mut state = self
                .shared
                .state
                .lock()
                .map_err(|_| io::Error::other(Error::Poisoned))?;
            state.global.refund(reserved, refund);
            if let Some(job) = state.jobs.get_mut(&self.id) {
                job.bucket.refund(reserved, refund);
            }
            self.shared.changed.notify_all();
        }
        if self.token.is_cancelled() {
            return Err(io::Error::other(Cancelled(Stage::Read)));
        }
        result
    }
}
