use crate::{catalog::State, checkpoint::JobId, progress::Progress};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    io::{self, BufWriter, Write},
    ops::Bound::{Excluded, Unbounded},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

const FILE: &str = "queue.snapshot";
const HISTORY: usize = 128;
const INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub struct Monitor(Arc<Mutex<Writer>>);

struct Writer {
    root: PathBuf,
    started: Instant,
    running: HashMap<JobId, Sample>,
    latest: BTreeMap<u64, String>,
    history: VecDeque<String>,
}

struct Sample {
    progress: Progress,
    published: Duration,
}

impl Monitor {
    pub fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let (status, events) = read(root)?;
        let mut latest = BTreeMap::new();
        for line in status.lines() {
            let (id, _) = line.split_once(' ').ok_or(io::ErrorKind::InvalidData)?;
            let id = id.parse().map_err(|_| io::ErrorKind::InvalidData)?;
            latest.insert(id, line.to_owned());
        }
        Ok(Self(Arc::new(Mutex::new(Writer {
            root: root.to_owned(),
            started: Instant::now(),
            running: HashMap::new(),
            latest,
            history: events.lines().map(str::to_owned).collect(),
        }))))
    }

    pub fn remove(&self, id: JobId) -> io::Result<()> {
        let mut writer = self.0.lock().map_err(|_| io::ErrorKind::Other)?;
        if writer.latest.contains_key(&id.0) {
            writer.publish(id, None)?;
            writer.running.remove(&id);
        }
        Ok(())
    }

    pub fn update(
        &self,
        id: JobId,
        state: State,
        received: u64,
        total: Option<u64>,
    ) -> io::Result<()> {
        let mut writer = self.0.lock().map_err(|_| io::ErrorKind::Other)?;
        let now = writer.started.elapsed();
        let (speed, eta) = if state == State::Running {
            let Some(snapshot) = writer.sample(id, received, total, now)? else {
                return Ok(());
            };
            (snapshot.bytes_per_second.unwrap_or_default(), snapshot.eta)
        } else {
            (0, (state == State::Completed).then_some(Duration::ZERO))
        };
        let total = total.map_or_else(|| String::from("--"), |n| n.to_string());
        let eta = eta.map_or_else(
            || String::from("--"),
            |d| format!("{}s", d.as_nanos().div_ceil(1_000_000_000)),
        );
        let line = format!(
            "{} {state:?} {received}/{total} bytes ({speed} B/s, ETA {eta})",
            id.0
        );
        if writer.latest.get(&id.0) == Some(&line) {
            return Ok(());
        }
        if let Err(error) = writer.publish(id, Some(line)) {
            writer.running.remove(&id);
            return Err(error);
        }
        if state != State::Running {
            writer.running.remove(&id);
        }
        Ok(())
    }
}

impl Writer {
    fn sample(
        &mut self,
        id: JobId,
        received: u64,
        total: Option<u64>,
        now: Duration,
    ) -> io::Result<Option<crate::progress::Snapshot>> {
        if let Some(sample) = self.running.get_mut(&id) {
            let previous = sample.progress.snapshot();
            if previous.total == total && received >= previous.position {
                sample
                    .progress
                    .record(received - previous.position, now)
                    .map_err(io::Error::other)?;
                let boundary = received > previous.position
                    && (previous.written == 0 || Some(received) == total);
                if !boundary && now.saturating_sub(sample.published) < INTERVAL {
                    return Ok(None);
                }
                sample.published = now;
                return Ok(Some(sample.progress.snapshot()));
            }
        }
        let progress = Progress::new(received, total, now).map_err(io::Error::other)?;
        let snapshot = progress.snapshot();
        self.running.insert(
            id,
            Sample {
                progress,
                published: now,
            },
        );
        Ok(Some(snapshot))
    }

    fn publish(&mut self, id: JobId, line: Option<String>) -> io::Result<()> {
        let mut file = NamedTempFile::new_in(&self.root)?;
        let mut output = BufWriter::new(&mut file);
        for (_, row) in self.latest.range(..id.0) {
            writeln!(output, "{row}")?;
        }
        if let Some(row) = &line {
            writeln!(output, "{row}")?;
        }
        for (_, row) in self.latest.range((Excluded(id.0), Unbounded)) {
            writeln!(output, "{row}")?;
        }
        writeln!(output)?;
        let full = line.is_some() && self.history.len() == HISTORY;
        for row in self.history.iter().skip(usize::from(full)) {
            writeln!(output, "{row}")?;
        }
        if let Some(row) = &line {
            writeln!(output, "{row}")?;
        }
        output.flush()?;
        drop(output);
        file.persist(self.root.join(FILE)).map_err(|e| e.error)?;
        let Some(line) = line else {
            self.latest.remove(&id.0);
            return Ok(());
        };
        self.latest.insert(id.0, line.clone());
        if full {
            self.history.pop_front();
        }
        self.history.push_back(line);
        Ok(())
    }
}

fn read(root: &Path) -> io::Result<(String, String)> {
    let mut text = match fs::read_to_string(root.join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((String::new(), String::new())),
        Err(e) => return Err(e),
    };
    if !text.ends_with('\n') || text.contains([':', '\r', '\0']) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if text.starts_with('\n') {
        text.remove(0);
        if text.lines().count() > HISTORY {
            return Err(io::ErrorKind::InvalidData.into());
        }
        return Ok((String::new(), text));
    }
    let split = text.find("\n\n").ok_or(io::ErrorKind::InvalidData)?;
    let events = text.split_off(split + 2);
    text.truncate(split + 1);
    if events.lines().count() > HISTORY {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((text, events))
}

pub fn status(root: &Path) -> io::Result<String> {
    Ok(read(root)?.0)
}

pub fn events(root: &Path) -> io::Result<String> {
    Ok(read(root)?.1)
}
