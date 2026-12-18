use super::{
    Cleanup, Entry, Settings, Status, identity,
    passwords::Book,
    store::{self, Fields, Store},
    template, trash,
};
use crate::archive::{self, Control, SpaceProbe};
use std::{
    fmt,
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Store(store::Error),
    Io(io::ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => error.fmt(f),
            Self::Io(_) => f.write_str("extraction queue I/O error"),
        }
    }
}

impl std::error::Error for Error {}

impl From<store::Error> for Error {
    fn from(error: store::Error) -> Self {
        Self::Store(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn free(path: &Path) -> io::Result<u64> {
    fs4::available_space(path)
}

pub struct Environment {
    pub space: SpaceProbe,
    pub trash: Option<PathBuf>,
    pub download_root: Option<PathBuf>,
    pub poll: Duration,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            space: free,
            trash: trash::home_trash(),
            download_root: None,
            poll: Duration::from_millis(250),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub finished: Vec<(u64, Status)>,
}

impl Summary {
    #[must_use]
    pub fn failed(&self) -> bool {
        self.finished
            .iter()
            .any(|(_, status)| *status == Status::Failed)
    }
}

pub fn block<T>(work: impl Future<Output = T>) -> Result<T> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(work))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Supported(PathBuf),
    Rar(PathBuf),
    Other,
}

fn numbered_volume(name: &str) -> Option<(&str, usize)> {
    let (base, ext) = name.rsplit_once('.')?;
    let lower = base.to_ascii_lowercase();
    let known = [".7z", ".zip", ".tar", ".tar.gz"]
        .iter()
        .any(|suffix| lower.ends_with(suffix));
    (known && ext.len() >= 3 && ext.bytes().all(|b| b.is_ascii_digit()))
        .then_some((base, ext.len()))
}

fn rar_first(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    if let Some(stem) = lower.strip_suffix(".rar") {
        if let Some((head, part)) = stem.rsplit_once(".part")
            && !part.is_empty()
            && part.bytes().all(|b| b.is_ascii_digit())
        {
            let width = part.len();
            return Some(format!("{}.part{:0width$}.rar", &name[..head.len()], 1));
        }
        return Some(name.to_owned());
    }
    let (stem, ext) = lower.rsplit_once('.')?;
    let digits = ext.strip_prefix('r')?;
    (digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| format!("{}.rar", &name[..stem.len()]))
}

#[must_use]
pub fn classify(path: &Path) -> Kind {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Kind::Other;
    };
    if let Some(first) = rar_first(name) {
        return Kind::Rar(path.with_file_name(first));
    }
    if let Some((base, width)) = numbered_volume(name) {
        return Kind::Supported(path.with_file_name(format!("{base}.{:0width$}", 1)));
    }
    if archive::is_supported(path) {
        return Kind::Supported(path.to_owned());
    }
    Kind::Other
}

pub fn enqueue(store: &Store, path: &Path, package: &str, host: &str) -> Result<Option<u64>> {
    let (source, status, detail) = match classify(path) {
        Kind::Supported(source) => (source, Status::Waiting, "waiting for volumes"),
        Kind::Rar(source) => (
            source,
            Status::Blocked,
            "rar_unsupported: RAR extraction awaits a licensing decision",
        ),
        Kind::Other => return Ok(None),
    };
    let (id, _) = block(store.insert(&source, package, host, status, detail))??;
    Ok(Some(id))
}

fn sibling(source: &Path, other: &Path) -> bool {
    let (Some(name), Some(other_name)) = (
        source.file_name().and_then(|n| n.to_str()),
        other.file_name().and_then(|n| n.to_str()),
    ) else {
        return false;
    };
    if source.parent() != other.parent() {
        return false;
    }
    match (numbered_volume(name), numbered_volume(other_name)) {
        (Some((base, _)), Some((other_base, _))) => base == other_base,
        _ => name == other_name,
    }
}

fn gap(source: &Path, found: usize) -> io::Result<Option<String>> {
    let Some((base, width)) = source
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(numbered_volume)
    else {
        return Ok(None);
    };
    let folder = source.parent().ok_or(io::ErrorKind::InvalidInput)?;
    for item in fs::read_dir(folder)? {
        let name = item?.file_name();
        let Some((other, _)) = name.to_str().and_then(numbered_volume) else {
            continue;
        };
        let index = name
            .to_str()
            .and_then(|n| n.rsplit_once('.'))
            .and_then(|(_, ext)| ext.parse::<usize>().ok())
            .unwrap_or_default();
        if other == base && index > found + 1 {
            return Ok(Some(format!("{base}.{:0width$}", found + 1)));
        }
    }
    Ok(None)
}

fn readiness(entry: &Entry, pending: &[PathBuf]) -> (Status, String) {
    if pending.iter().any(|path| sibling(&entry.source, path)) {
        return (Status::Waiting, "waiting for downloads".to_owned());
    }
    match archive::volumes(&entry.source) {
        Ok(volumes) => match gap(&entry.source, volumes.len()) {
            Ok(Some(missing)) => (Status::Waiting, format!("missing_volume: {missing}")),
            Ok(None) => (Status::Queued, String::new()),
            Err(_) => (Status::Failed, "io".to_owned()),
        },
        Err(archive::Error::MissingVolume) => {
            let next = entry
                .source
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(numbered_volume)
                .map_or_else(String::new, |(base, width)| format!("{base}.{:0width$}", 2));
            (Status::Waiting, format!("missing_volume: {next}"))
        }
        Err(archive::Error::Io(io::ErrorKind::NotFound)) => {
            (Status::Waiting, "missing_volume: first volume".to_owned())
        }
        Err(error) => (Status::Failed, code(&error, false).to_owned()),
    }
}

pub fn evaluate(store: &Store, pending: &[PathBuf]) -> Result<()> {
    block(store.settle(Status::Waiting, |entry| {
        let (status, detail) = readiness(entry, pending);
        (status != Status::Waiting || detail != entry.detail).then_some((status, detail))
    }))??;
    Ok(())
}

#[must_use]
pub const fn code(error: &archive::Error, checksum: bool) -> &'static str {
    use archive::Error as E;
    if checksum {
        return "crc";
    }
    match error {
        E::InvalidZip | E::InvalidTar | E::Invalid7z => "invalid",
        E::Encrypted => "password_required",
        E::WrongPassword => "wrong_password",
        E::Multipart => "multipart",
        E::UnsupportedFormat => "unsupported",
        E::UnsafeEntry => "unsafe",
        E::Limit => "limit",
        E::Exists => "exists",
        E::MissingVolume => "missing_volume",
        E::Cancelled => "cancelled",
        E::NoSpace => "no_space",
        E::Io(_) => "io",
    }
}

#[must_use]
pub fn stage_prefix(id: u64) -> String {
    format!("{}q{id}-", archive::STAGE_PREFIX)
}

fn destination(entry: &Entry, settings: &Settings, env: &Environment) -> Option<PathBuf> {
    let folder = entry.source.parent()?;
    let stem = archive::auto_destination(&entry.source).ok()?;
    let name = stem.file_name()?.to_str()?;
    template::resolve(
        &settings.template,
        &template::Context {
            folder,
            archive: name,
            package: &entry.package,
            host: &entry.host,
            download_root: env.download_root.as_deref(),
            now: chrono::Local::now(),
        },
    )
    .ok()
}

fn occupied(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn preflight(entry: &Entry, dest: &Path, env: &Environment) -> std::result::Result<(), String> {
    let volumes = archive::volumes(&entry.source).map_err(|e| code(&e, false).to_owned())?;
    let volume_total = volumes
        .iter()
        .map(|path| path.metadata().map(|m| m.len()))
        .sum::<io::Result<u64>>()
        .map_err(|_| "io".to_owned())?;
    let needed = if volumes.len() > 1 {
        volume_total.saturating_mul(2)
    } else {
        volume_total
    };
    let parent = dest.parent().ok_or_else(|| "invalid_template".to_owned())?;
    let available = (env.space)(parent).map_err(|_| "io".to_owned())?;
    crate::space::decide(needed, 0, available).map_err(|_| "no_space".to_owned())
}

struct Job<'a> {
    store: &'a Store,
    entry: &'a Entry,
    settings: &'a Settings,
    env: &'a Environment,
}

fn failure_status(error: &archive::Error) -> Status {
    match error {
        archive::Error::Cancelled => Status::Cancelled,
        archive::Error::Encrypted | archive::Error::WrongPassword => Status::Password,
        archive::Error::MissingVolume => Status::Waiting,
        _ => Status::Failed,
    }
}

impl Job<'_> {
    fn finish(&self, from: Status, to: Status, detail: &str, fields: Fields<'_>) -> Result<Status> {
        block(
            self.store
                .update(self.entry.id, &[from], to, detail, fields),
        )??;
        Ok(to)
    }

    fn fail(&self, to: Status, detail: &str) -> Result<Status> {
        self.finish(Status::Running, to, detail, Fields::default())
    }

    fn watched(
        &self,
        work: impl FnOnce(&Control) -> std::result::Result<archive::Staged, archive::Error>,
    ) -> std::result::Result<archive::Staged, (archive::Error, bool)> {
        let control = Control::with_space_probe(self.env.space);
        let finished = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut reported = None;
                while !finished.load(Ordering::Relaxed) {
                    std::thread::sleep(self.env.poll);
                    if finished.load(Ordering::Relaxed) {
                        break;
                    }
                    let now = (control.processed(), control.total());
                    let report = self.store.progress(self.entry.id, now.0, now.1);
                    if reported != Some(now) && matches!(block(report), Ok(Ok(true))) {
                        control.cancel();
                    }
                    reported = Some(now);
                }
            });
            let result = work(&control).map_err(|e| (e, control.checksum_failed()));
            finished.store(true, Ordering::Relaxed);
            result
        })
    }

    fn process(&self, book: &Book) -> Result<Status> {
        let entry = self.entry;
        let Some(dest) = destination(entry, self.settings, self.env) else {
            return self.fail(Status::Failed, "invalid_template");
        };
        if occupied(&dest) {
            match self.settings.existing {
                archive::Existing::Skip => {
                    return self.fail(Status::Done, "skipped: destination exists");
                }
                archive::Existing::Fail => return self.fail(Status::Failed, "exists"),
                archive::Existing::Rename => (),
            }
        }
        if let Err(detail) = preflight(entry, &dest, self.env) {
            let status = if detail == "missing_volume" {
                Status::Waiting
            } else {
                Status::Failed
            };
            return self.fail(status, &detail);
        }
        let identity = archive::volumes(&entry.source)
            .map_err(|_| ())
            .and_then(|volumes| identity::capture(&volumes).map_err(|_| ()));
        let Ok(identity) = identity else {
            return self.fail(Status::Failed, "io");
        };
        let stem = archive::auto_destination(&entry.source)
            .ok()
            .and_then(|p| p.file_name().and_then(|n| n.to_str()).map(str::to_owned))
            .unwrap_or_default();
        let candidates = book.candidates(&entry.source, &entry.package, &stem);
        let prefix = stage_prefix(entry.id);
        let staged = self
            .watched(|control| archive::stage(&entry.source, &dest, &candidates, control, &prefix));
        match staged {
            Ok(staged) => {
                let fields = Fields {
                    dest: Some(&dest),
                    stage: Some(&staged.stage),
                    identity: Some(&identity),
                };
                self.finish(Status::Running, Status::Staged, "staged", fields)?;
                self.publish(&staged.stage, &dest, &identity)
            }
            Err((error, checksum)) => {
                let fields = Fields {
                    dest: Some(&dest),
                    stage: None,
                    identity: Some(&identity),
                };
                let guessed = candidates.iter().all(|c| c.as_str() == stem.trim());
                let detail = if guessed && error == archive::Error::WrongPassword {
                    "password_required"
                } else {
                    code(&error, checksum)
                };
                self.finish(Status::Running, failure_status(&error), detail, fields)
            }
        }
    }

    fn publish(&self, stage: &Path, dest: &Path, identity: &[identity::Volume]) -> Result<Status> {
        match archive::persist_stage(stage, dest, self.settings.existing) {
            Ok(target) => {
                let detail = cleanup(identity, self.settings.cleanup, self.env);
                let fields = Fields {
                    dest: Some(&target),
                    ..Fields::default()
                };
                self.finish(Status::Staged, Status::Done, &detail, fields)
            }
            Err(error) => {
                let _ = fs::remove_dir_all(stage);
                let detail = code(&error, false);
                self.finish(Status::Staged, Status::Failed, detail, Fields::default())
            }
        }
    }
}

#[must_use]
pub fn cleanup(identity: &[identity::Volume], policy: Cleanup, env: &Environment) -> String {
    if policy == Cleanup::Keep {
        return "extracted".to_owned();
    }
    if !identity::unchanged(identity) {
        return "extracted; cleanup skipped: archive volumes changed after verification".to_owned();
    }
    let total = identity.len();
    let mut removed = 0;
    for volume in identity {
        let outcome = match (policy, env.trash.as_deref()) {
            (Cleanup::Delete, _) => fs::remove_file(&volume.path),
            (Cleanup::Trash, Some(trash)) => trash::move_to(trash, &volume.path).map(|_| ()),
            _ => Err(io::ErrorKind::Unsupported.into()),
        };
        if outcome.is_err() {
            break;
        }
        removed += 1;
    }
    let verb = if policy == Cleanup::Trash {
        "trashed"
    } else {
        "deleted"
    };
    if removed == total {
        format!("extracted; {verb} {removed}/{total} volumes")
    } else {
        format!("extracted; cleanup failed: {verb} {removed}/{total} volumes")
    }
}

pub fn lock(path: &Path) -> Result<Option<File>> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn remove_stages(entry: &Entry) -> io::Result<()> {
    let folder = entry
        .dest
        .as_deref()
        .and_then(Path::parent)
        .or_else(|| entry.source.parent())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let prefix = stage_prefix(entry.id);
    for item in fs::read_dir(folder)? {
        let item = item?;
        let starts = item
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&prefix));
        if starts && item.path().symlink_metadata()?.is_dir() {
            fs::remove_dir_all(item.path())?;
        }
    }
    Ok(())
}

pub fn recover(store: &Store, settings: &Settings, env: &Environment) -> Result<()> {
    for entry in block(store.with_status(Status::Running))?? {
        let detail = match remove_stages(&entry) {
            Ok(()) => "recovered after interruption",
            Err(_) => "recovered after interruption; stale staging not removed",
        };
        block(store.transition(entry.id, &[Status::Running], Status::Queued, detail))??;
    }
    for entry in block(store.with_status(Status::Staged))?? {
        let job = Job {
            store,
            entry: &entry,
            settings,
            env,
        };
        match (entry.stage.as_deref(), entry.dest.as_deref()) {
            (Some(stage), Some(dest)) if stage.join("contents").is_dir() => {
                job.publish(stage, dest, &entry.identity)?;
            }
            (Some(stage), Some(_)) => {
                if stage.is_dir() {
                    fs::remove_dir(stage)?;
                }
                let detail = cleanup(&entry.identity, settings.cleanup, env);
                job.finish(Status::Staged, Status::Done, &detail, Fields::default())?;
            }
            _ => {
                job.finish(Status::Staged, Status::Failed, "io", Fields::default())?;
            }
        }
    }
    Ok(())
}

pub struct Drain<'a> {
    pub store: &'a Store,
    pub env: &'a Environment,
    pub book: &'a Book,
    pub pending: &'a (dyn Fn() -> Vec<PathBuf> + Sync),
    pub stop: &'a (dyn Fn() -> bool + Sync),
}

impl Drain<'_> {
    fn pass(&self, settings: &Settings) -> Result<Vec<(u64, Status)>> {
        evaluate(self.store, &(self.pending)())?;
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..settings.concurrency.max(1))
                .map(|_| {
                    scope.spawn(|| -> Result<Vec<(u64, Status)>> {
                        let mut finished = Vec::new();
                        while let Some(entry) = block(self.store.claim())?? {
                            let job = Job {
                                store: self.store,
                                entry: &entry,
                                settings,
                                env: self.env,
                            };
                            finished.push((entry.id, job.process(self.book)?));
                        }
                        Ok(finished)
                    })
                })
                .collect();
            let mut all = Vec::new();
            for worker in workers {
                all.extend(
                    worker
                        .join()
                        .map_err(|_| Error::Io(io::ErrorKind::Other))??,
                );
            }
            Ok(all)
        })
    }

    pub fn run(&self) -> Result<Summary> {
        let mut summary = Summary::default();
        loop {
            let settings = block(self.store.settings())??;
            let stopping = (self.stop)();
            summary.finished.extend(self.pass(&settings)?);
            if stopping {
                return Ok(summary);
            }
            std::thread::sleep(self.env.poll);
        }
    }
}
