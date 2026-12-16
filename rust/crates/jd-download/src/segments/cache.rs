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

pub fn cleanup(dir: &Path) -> io::Result<()> {
    let cache = dir.join(DIRECTORY);
    if !directory(dir)? || !directory(&cache)? {
        return Ok(());
    }
    for entry in fs::read_dir(&cache)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let chunk = name.strip_suffix(".chunk").is_some_and(|offset| {
            offset.len() == 16 && offset.bytes().all(|b| b.is_ascii_hexdigit())
        });
        let temporary = name
            .strip_prefix(".tmp")
            .or_else(|| name.strip_prefix(TEMP))
            .is_some_and(|suffix| {
                suffix.len() == 6 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            });
        if (chunk || temporary) && regular(&entry.path())?.is_some() {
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

    fn checksum(&self, offset: u64, bytes: &[u8]) -> [u8; 32] {
        self.identity
            .clone()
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
        let mut temp = tempfile::Builder::new()
            .prefix(TEMP)
            .tempfile_in(&self.dir)?;
        temp.write_all(&self.checksum(offset, bytes))?;
        temp.write_all(bytes)?;
        temp.as_file().sync_all()?;
        temp.persist(self.path(offset)).map_err(|e| e.error)?;
        sync_dir(&self.dir)
    }
}
