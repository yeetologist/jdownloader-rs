use super::{Error, Input, SIZE};
use crate::{
    contentrange::{ContentRange, Segment},
    ranges::ClosedRange,
};
use sha2::{Digest as _, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const DIRECTORY: &str = "segments";
const TEMP: &str = ".pending-";
const PARTIAL: &str = ".part";

fn random(suffix: &str) -> bool {
    suffix.len() == 6 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn temporary(name: &str) -> bool {
    name.strip_prefix(TEMP).is_some_and(random) || name.strip_prefix(".tmp").is_some_and(random)
}

fn sweep(dir: &Path) -> io::Result<()> {
    let mut removed = false;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_str().is_some_and(temporary) && regular(&entry.path())?.is_some() {
            fs::remove_file(entry.path())?;
            removed = true;
        }
    }
    if removed {
        sync_dir(dir)?;
    }
    Ok(())
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

fn directory(dir: &Path) -> io::Result<bool> {
    match dir.symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn regular(path: &Path) -> io::Result<Option<u64>> {
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(meta.len()))
}

pub fn required_space(dir: &Path, total: u64) -> io::Result<u64> {
    let cache = dir.join(DIRECTORY);
    let mut missing = total.saturating_add(total.div_ceil(SIZE).saturating_mul(32));
    if directory(dir)? && directory(&cache)? {
        sweep(&cache)?;
        for entry in fs::read_dir(cache)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(offset) = name
                .to_str()
                .and_then(|s| s.strip_suffix(".chunk"))
                .filter(|s| s.len() == 16)
                .and_then(|s| u64::from_str_radix(s, 16).ok())
                .filter(|offset| *offset < total && offset % SIZE == 0)
            else {
                continue;
            };
            let length = (total - offset).min(SIZE) + 32;
            if regular(&entry.path())? == Some(length) {
                missing = missing.saturating_sub(length);
            }
        }
    }
    Ok(total.saturating_add(missing))
}

pub fn cleanup(dir: &Path) -> io::Result<()> {
    let cache = dir.join(DIRECTORY);
    if !directory(dir)? || !directory(&cache)? {
        return Ok(());
    }
    for entry in fs::read_dir(&cache)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let chunk = [".chunk", PARTIAL].iter().any(|suffix| {
            name.strip_suffix(suffix).is_some_and(|offset| {
                offset.len() == 16 && offset.bytes().all(|b| b.is_ascii_hexdigit())
            })
        });
        let stale = temporary(name);
        if (chunk || stale) && regular(&entry.path())?.is_some() {
            fs::remove_file(entry.path())?;
        }
    }
    fs::remove_dir(cache)?;
    sync_dir(dir)
}

pub(super) struct Cache {
    dir: PathBuf,
    identity: Sha256,
    total: u64,
}

impl Cache {
    pub(super) fn open(input: &Input<'_>) -> Result<Self, Error> {
        let dir = input.dir.join(DIRECTORY);
        if !directory(input.dir)? {
            return Err(Error::Assembly);
        }
        if !directory(&dir)? {
            fs::create_dir(&dir)?;
            sync_dir(input.dir)?;
        }
        sweep(&dir)?;
        let condition = input.validator.if_range().map_err(Error::Validator)?;
        let identity = Sha256::new()
            .chain_update(b"jd-segments-v1")
            .chain_update(SIZE.to_be_bytes())
            .chain_update(input.total.to_be_bytes())
            .chain_update(input.digest.as_bytes())
            .chain_update(condition.as_bytes());
        Ok(Self {
            dir,
            identity,
            total: input.total,
        })
    }

    pub(super) fn workspace(&self) -> &Path {
        &self.dir
    }

    fn path(&self, offset: u64) -> PathBuf {
        self.dir.join(format!("{offset:016x}.chunk"))
    }

    fn partial_path(&self, offset: u64) -> PathBuf {
        self.dir.join(format!("{offset:016x}{PARTIAL}"))
    }

    fn checksum(&self, offset: u64, bytes: &[u8]) -> [u8; 32] {
        self.seal(b"", offset, bytes)
    }

    fn seal(&self, domain: &[u8], offset: u64, bytes: &[u8]) -> [u8; 32] {
        self.identity
            .clone()
            .chain_update(domain)
            .chain_update(offset.to_be_bytes())
            .chain_update(bytes)
            .finalize()
            .into()
    }

    pub(super) fn load(&self, range: ClosedRange) -> Result<Option<(Segment, Vec<u8>)>, Error> {
        let first = range.first();
        let last = range.last();
        let length = last - first + 1;
        let path = self.path(first);
        if regular(&path)? != Some(32 + length) {
            return Ok(None);
        }
        let mut file = File::open(path)?;
        let mut checksum = [0; 32];
        file.read_exact(&mut checksum)?;
        let mut bytes = vec![0; usize::try_from(length).map_err(|_| Error::Request)?];
        file.read_exact(&mut bytes)?;
        if self.checksum(first, &bytes) != checksum {
            return Ok(None);
        }
        let Ok(ContentRange::Satisfied(segment)) =
            format!("bytes {first}-{last}/{}", self.total).parse()
        else {
            return Err(Error::Request);
        };
        Ok(Some((segment, bytes)))
    }

    pub(super) fn store(&self, segment: Segment, bytes: &[u8]) -> io::Result<()> {
        let offset = segment.offset();
        self.persist(&self.path(offset), &self.checksum(offset, bytes), bytes)?;
        self.discard_partial(offset)
    }

    pub(super) fn load_partial(&self, range: ClosedRange) -> Result<Vec<u8>, Error> {
        let first = range.first();
        let length = range.last() - first + 1;
        let path = self.partial_path(first);
        let Some(size) = regular(&path)? else {
            return Ok(Vec::new());
        };
        if size <= 32 || size >= 32 + length {
            return Ok(Vec::new());
        }
        let mut file = File::open(path)?;
        let mut checksum = [0; 32];
        file.read_exact(&mut checksum)?;
        let mut bytes = vec![0; usize::try_from(size - 32).map_err(|_| Error::Request)?];
        file.read_exact(&mut bytes)?;
        if self.seal(b"partial", first, &bytes) != checksum {
            return Ok(Vec::new());
        }
        Ok(bytes)
    }

    pub(super) fn store_partial(&self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let checksum = self.seal(b"partial", offset, bytes);
        self.persist(&self.partial_path(offset), &checksum, bytes)
    }

    fn discard_partial(&self, offset: u64) -> io::Result<()> {
        let path = self.partial_path(offset);
        if regular(&path)?.is_none() {
            return Ok(());
        }
        fs::remove_file(path)?;
        sync_dir(&self.dir)
    }

    fn persist(&self, path: &Path, checksum: &[u8; 32], bytes: &[u8]) -> io::Result<()> {
        let mut temp = tempfile::Builder::new()
            .prefix(TEMP)
            .tempfile_in(&self.dir)?;
        temp.write_all(checksum)?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|e| e.error)?;
        sync_dir(&self.dir)
    }
}
