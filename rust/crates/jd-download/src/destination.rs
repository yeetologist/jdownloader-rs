use crate::{
    conflicts::{Existing, Identity},
    publish::{self, Collision, NameError, PublishErrorKind, validate_name},
    staging::{self, Stage},
};
use std::fs;
use std::{
    collections::HashSet,
    fmt,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

#[derive(Debug)]
pub enum Error {
    RelativeRoot,
    Stage(staging::Error),
    Publish(PublishErrorKind),
    NotDirectory(PathBuf),
    Inspect { path: PathBuf, source: io::Error },
    InvalidName(NameError),
    Occupied { path: PathBuf, attempts: u32 },
    Replaced(PathBuf),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stage(e) => e.fmt(f),
            Self::Publish(e) => e.fmt(f),
            Self::RelativeRoot => f.write_str("trusted destination root must be absolute"),
            Self::NotDirectory(path) => write!(f, "not a directory: {}", path.display()),
            Self::Inspect { path, source } => {
                write!(f, "cannot inspect {}: {source}", path.display())
            }
            Self::InvalidName(e) => e.fmt(f),
            Self::Occupied { path, attempts } => write!(
                f,
                "destination unavailable after {attempts} attempt(s): {}",
                path.display()
            ),
            Self::Replaced(path) => write!(
                f,
                "the file confirmed for replacement changed; kept {}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Stage(e) => Some(e),
            Self::Inspect { source, .. } | Self::Publish(PublishErrorKind::Io { source, .. }) => {
                Some(source)
            }
            Self::InvalidName(e) | Self::Publish(PublishErrorKind::InvalidName(e)) => Some(e),
            _ => None,
        }
    }
}

fn claims() -> MutexGuard<'static, HashSet<PathBuf>> {
    static ACTIVE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
    ACTIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn check_directory(path: &Path) -> Result<(), Error> {
    let metadata = path.symlink_metadata().map_err(|source| Error::Inspect {
        path: path.to_owned(),
        source,
    })?;
    if !metadata.is_dir() {
        return Err(Error::NotDirectory(path.to_owned()));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Root(PathBuf);

impl Root {
    pub fn approve_trusted(path: impl AsRef<Path>) -> Result<Self, Error> {
        let path = path.as_ref();
        if !path.is_absolute() {
            return Err(Error::RelativeRoot);
        }
        let canonical = path.canonicalize().map_err(|source| Error::Inspect {
            path: path.to_owned(),
            source,
        })?;
        let root = Self(canonical);
        check_directory(root.path())?;
        Ok(root)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn reserve(&self, name: &str, policy: Collision) -> Result<Reservation, Error> {
        validate_name(name).map_err(Error::InvalidName)?;
        check_directory(self.path())?;
        let max_suffix = match policy {
            Collision::Fail => 0,
            Collision::Numbered { max_suffix } => max_suffix,
        };
        let mut suffix = 0;
        loop {
            let leaf = candidate(name, suffix);
            if suffix != 0 {
                validate_name(&leaf).map_err(Error::InvalidName)?;
            }
            let path = self.0.join(&leaf);
            if claims().insert(path.clone()) {
                let slot = Reservation {
                    path: path.clone(),
                    name: leaf,
                    replace: None,
                };
                match path.symlink_metadata() {
                    Ok(_) => (),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(slot),
                    Err(source) => return Err(Error::Inspect { path, source }),
                }
            }
            if suffix == max_suffix {
                return Err(Error::Occupied {
                    path,
                    attempts: u32::from(suffix) + 1,
                });
            }
            suffix += 1;
        }
    }
}

impl Root {
    pub fn reserve_replacing(&self, name: &str, confirmed: Identity) -> Result<Reservation, Error> {
        validate_name(name).map_err(Error::InvalidName)?;
        check_directory(self.path())?;
        let path = self.0.join(name);
        if !claims().insert(path.clone()) {
            return Err(Error::Occupied { path, attempts: 1 });
        }
        let slot = Reservation {
            path,
            name: name.to_owned(),
            replace: Some(confirmed),
        };
        slot.confirm()?;
        Ok(slot)
    }
}

fn candidate(name: &str, suffix: u16) -> String {
    if suffix == 0 {
        return name.to_owned();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({suffix}).{ext}"),
        _ => format!("{name} ({suffix})"),
    }
}

#[derive(Debug)]
#[must_use]
pub struct Reservation {
    path: PathBuf,
    name: String,
    replace: Option<Identity>,
}

impl Reservation {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn replaces(&self) -> Option<Identity> {
        self.replace
    }

    fn confirm(&self) -> Result<(), Error> {
        let current = Existing::of(&self.path).map_err(|source| Error::Inspect {
            path: self.path.clone(),
            source,
        })?;
        match (current, self.replace) {
            (Existing::Absent, _) => Ok(()),
            (Existing::File(found), Some(confirmed)) if found == confirmed => Ok(()),
            _ => Err(Error::Replaced(self.path.clone())),
        }
    }

    pub fn publish(&self, sealed: tempfile::NamedTempFile) -> Result<PathBuf, Error> {
        let current = match self.replace {
            None => Existing::Absent,
            Some(_) => Existing::of(&self.path).map_err(|source| Error::Inspect {
                path: self.path.clone(),
                source,
            })?,
        };
        match (current, self.replace) {
            (Existing::Absent, _) => publish::publish(sealed, &self.name, Collision::Fail)
                .map_err(|failure| Error::Publish(failure.kind)),
            (Existing::File(found), Some(confirmed)) if found == confirmed => {
                sealed
                    .persist(&self.path)
                    .map_err(|failure| Error::Inspect {
                        path: self.path.clone(),
                        source: failure.error,
                    })?;
                Ok(self.path.clone())
            }
            _ => Err(Error::Replaced(self.path.clone())),
        }
    }

    pub fn stage(self, expected: u64) -> Result<Staged, Error> {
        let parent = self.path.parent().ok_or(Error::RelativeRoot)?;
        check_directory(parent)?;
        let mut stage = Stage::new(parent, expected).map_err(Error::Stage)?;
        stage.preallocate(expected).map_err(Error::Stage)?;
        Ok(Staged {
            stage,
            reservation: self,
            expected,
        })
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        claims().remove(&self.path);
    }
}

#[must_use]
pub struct Staged {
    stage: Stage,
    reservation: Reservation,
    expected: u64,
}

impl Write for Staged {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stage.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stage.flush()
    }
}

impl Staged {
    #[must_use]
    pub fn reservation(&self) -> &Reservation {
        &self.reservation
    }

    #[must_use]
    pub fn progress(&self) -> u64 {
        self.stage.progress()
    }

    pub fn abort(self) -> Result<(), Error> {
        self.stage.abort().map_err(Error::Stage)
    }

    pub fn publish(self) -> Result<PathBuf, Error> {
        let sealed = self.stage.seal(self.expected).map_err(Error::Stage)?;
        self.reservation.publish(sealed)
    }
}

const MAX_SUBDIR_DEPTH: usize = 16;

fn canonical_authorized_roots(
    authorized: &[PathBuf],
    state_canon: Option<&Path>,
) -> Vec<(PathBuf, PathBuf)> {
    let mut out = Vec::new();
    for raw in authorized {
        if !raw.is_absolute() {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(raw) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        let Ok(canon) = fs::canonicalize(raw) else {
            continue;
        };
        if state_canon.is_some_and(|s| canon.starts_with(s)) {
            continue;
        }
        out.push((raw.clone(), canon));
    }
    out
}

fn validate_subdir_segments(rel: &Path) -> io::Result<Vec<String>> {
    let mut segments = Vec::new();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(part) => {
                let seg = part
                    .to_str()
                    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "non-UTF-8 path"))?;
                if seg.starts_with('.') {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "hidden or dot subdirectory segment rejected",
                    ));
                }
                crate::publish::validate_name(seg)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
                segments.push(seg.to_owned());
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "unsafe path component in Packagizer subdirectory",
                ));
            }
        }
    }
    if segments.len() > MAX_SUBDIR_DEPTH {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Packagizer subdirectory nesting exceeds limit",
        ));
    }
    Ok(segments)
}

fn verify_writable_and_space(dir: &Path, known_size: Option<u64>) -> io::Result<()> {
    let _root = Root::approve_trusted(dir)
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
    let probe = tempfile::Builder::new()
        .prefix(".jd-dir-probe-")
        .tempfile_in(dir)?;
    drop(probe);
    let required = crate::space::FORCED_FREE.saturating_add(known_size.unwrap_or(0));
    crate::space::ensure(dir, required)
}

fn step_subdir(
    current: &Path,
    seg: &str,
    auth_canon: &Path,
    state_canon: Option<&Path>,
) -> io::Result<PathBuf> {
    let next = current.join(seg);
    match fs::symlink_metadata(&next) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "symlink traversal rejected in Packagizer folder",
            ));
        }
        Ok(meta) if !meta.is_dir() => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Packagizer folder collides with an existing file",
            ));
        }
        Ok(_) => (),
        Err(err) if err.kind() == io::ErrorKind::NotFound => match fs::create_dir(&next) {
            Ok(()) => (),
            Err(race) if race.kind() == io::ErrorKind::AlreadyExists => {
                let meta = fs::symlink_metadata(&next)?;
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "unsafe path created concurrently in Packagizer folder",
                    ));
                }
            }
            Err(other) => return Err(other),
        },
        Err(err) => return Err(err),
    }
    let canon = fs::canonicalize(&next)?;
    if !canon.starts_with(auth_canon) || state_canon.is_some_and(|s| canon.starts_with(s)) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Packagizer folder escapes authorized destination",
        ));
    }
    Ok(canon)
}

pub fn ensure_safe_subdir(
    authorized: &[PathBuf],
    state_root: &Path,
    target: &Path,
    known_size: Option<u64>,
) -> io::Result<PathBuf> {
    let raw = target
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "non-UTF-8 folder path"))?;
    if raw.is_empty()
        || raw.chars().any(char::is_control)
        || target
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsafe Packagizer folder path",
        ));
    }
    let state_canon = fs::canonicalize(state_root).ok();
    let roots = canonical_authorized_roots(authorized, state_canon.as_deref());

    let (auth_canon, rel) = if target.is_relative() {
        let Some((_, canon)) = roots.first() else {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "no authorized destination available",
            ));
        };
        (canon.clone(), target.to_path_buf())
    } else {
        let matched = roots
            .iter()
            .filter_map(|(orig, canon)| {
                target
                    .strip_prefix(canon)
                    .or_else(|_| target.strip_prefix(orig))
                    .ok()
                    .map(|tail| {
                        (
                            canon.clone(),
                            tail.to_path_buf(),
                            canon.components().count(),
                        )
                    })
            })
            .max_by_key(|(_, _, depth)| *depth);
        if let Some((canon, tail, _)) = matched {
            (canon, tail)
        } else {
            let meta = fs::symlink_metadata(target).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Packagizer folder is outside authorized destination",
                )
            })?;
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Packagizer folder is not a real directory",
                ));
            }
            let canon = fs::canonicalize(target)?;
            if state_canon.as_deref().is_some_and(|s| canon.starts_with(s)) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Packagizer folder cannot target state directory",
                ));
            }
            verify_writable_and_space(&canon, known_size)?;
            return Ok(canon);
        }
    };

    let segments = validate_subdir_segments(&rel)?;
    let mut current = auth_canon.clone();
    for seg in &segments {
        current = step_subdir(&current, seg, &auth_canon, state_canon.as_deref())?;
    }
    verify_writable_and_space(&current, known_size)?;
    Ok(current)
}
