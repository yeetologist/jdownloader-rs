use jd_form::cancel::CancelToken;
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Signal {
    Pause,
    Cancel,
}

impl Signal {
    fn path(self, dir: &Path) -> PathBuf {
        dir.join(match self {
            Self::Pause => "pause.signal",
            Self::Cancel => "cancel.signal",
        })
    }
}

#[derive(Debug)]
pub enum Error {
    InvalidDirectory,
    InvalidMarker,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidDirectory => "expected a job directory",
            Self::InvalidMarker => "expected an empty regular signal file",
        })
    }
}

impl std::error::Error for Error {}

fn check_directory(dir: &Path) -> io::Result<()> {
    if !dir.components().as_path().symlink_metadata()?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            Error::InvalidDirectory,
        ));
    }
    Ok(())
}

fn present(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() == 0 => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            Error::InvalidMarker,
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn send(dir: &Path, signal: Signal) -> io::Result<()> {
    check_directory(dir)?;
    let path = signal.path(dir);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&path) {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && present(&path)? => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn pending(dir: &Path) -> io::Result<Option<Signal>> {
    check_directory(dir)?;
    for signal in [Signal::Cancel, Signal::Pause] {
        if present(&signal.path(dir))? {
            return Ok(Some(signal));
        }
    }
    Ok(None)
}

pub fn clear(dir: &Path) -> io::Result<()> {
    check_directory(dir)?;
    for signal in [Signal::Pause, Signal::Cancel] {
        let path = signal.path(dir);
        if present(&path)?
            && let Err(e) = fs::remove_file(path)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
    }
    Ok(())
}

#[must_use]
#[derive(Debug)]
pub struct Guard {
    stop: Sender<()>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn watch(dir: &Path, token: CancelToken) -> io::Result<Guard> {
    if pending(dir)?.is_some() {
        token.cancel();
    }
    let (stop, receiver) = mpsc::channel();
    let dir = dir.to_owned();
    let worker = if token.is_cancelled() {
        None
    } else {
        Some(thread::Builder::new().spawn(move || {
            while let Err(RecvTimeoutError::Timeout) = receiver.recv_timeout(POLL_INTERVAL) {
                if token.is_cancelled() || !matches!(pending(&dir), Ok(None)) {
                    token.cancel();
                    break;
                }
            }
        })?)
    };
    Ok(Guard { stop, worker })
}
