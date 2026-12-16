use crate::publish::{Collision, NameError, validate_name};
use std::{
    collections::HashSet,
    fmt, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
};

#[derive(Debug)]
pub enum Error {
    RelativeRoot,
    NotDirectory(PathBuf),
    Inspect { path: PathBuf, source: io::Error },
    InvalidName(NameError),
    Occupied { path: PathBuf, attempts: u32 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Inspect { source, .. } => Some(source),
            Self::InvalidName(e) => Some(e),
            _ => None,
        }
    }
}

fn claims() -> MutexGuard<'static, HashSet<PathBuf>> {
    static ACTIVE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);
    ACTIVE.lock().unwrap_or_else(PoisonError::into_inner)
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
        root.check_directory()?;
        Ok(root)
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    fn check_directory(&self) -> Result<(), Error> {
        let metadata = self.0.symlink_metadata().map_err(|source| Error::Inspect {
            path: self.0.clone(),
            source,
        })?;
        if !metadata.is_dir() {
            return Err(Error::NotDirectory(self.0.clone()));
        }
        Ok(())
    }

    pub fn reserve(&self, name: &str, policy: Collision) -> Result<Reservation, Error> {
        validate_name(name).map_err(Error::InvalidName)?;
        self.check_directory()?;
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
}

impl Drop for Reservation {
    fn drop(&mut self) {
        claims().remove(&self.path);
    }
}
