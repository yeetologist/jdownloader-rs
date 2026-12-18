use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    pub path: PathBuf,
    pub len: u64,
    pub modified: u128,
    pub device: u64,
    pub inode: u64,
}

#[cfg(unix)]
fn node(meta: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

#[cfg(not(unix))]
fn node(_: &fs::Metadata) -> (u64, u64) {
    (0, 0)
}

fn observe(path: &Path) -> io::Result<Volume> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let modified = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?
        .as_nanos();
    let (device, inode) = node(&meta);
    Ok(Volume {
        path: path.to_owned(),
        len: meta.len(),
        modified,
        device,
        inode,
    })
}

pub fn capture(paths: &[PathBuf]) -> io::Result<Vec<Volume>> {
    paths.iter().map(|path| observe(path)).collect()
}

#[must_use]
pub fn unchanged(volumes: &[Volume]) -> bool {
    !volumes.is_empty()
        && volumes
            .iter()
            .all(|volume| observe(&volume.path).is_ok_and(|now| &now == volume))
}
