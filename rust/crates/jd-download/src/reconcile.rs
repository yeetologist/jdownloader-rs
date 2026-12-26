use crate::integrity::{self, Digest};
use jd_form::cancel::{CancelToken, Cancellable};
use std::{
    fmt,
    fs::{File, Metadata},
    io::{self, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const PROOF: &str = "completion.proof";
const MAGIC: &[u8; 4] = b"JDP1";

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Io(io::ErrorKind),
    UnsafePath,
    MissingProof,
    InvalidProof,
    Mismatch,
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(kind) => write!(f, "completion check failed: {kind}"),
            Self::UnsafePath => f.write_str("unsafe completion path"),
            Self::MissingProof => f.write_str("output exists without a completion proof"),
            Self::InvalidProof => f.write_str("invalid completion proof"),
            Self::Mismatch => f.write_str("output identity mismatch"),
            Self::Cancelled => f.write_str("completion check cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

fn check_dir(dir: &Path) -> Result<(), Error> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err(Error::UnsafePath);
    }
    Ok(())
}

fn regular(path: &Path) -> Result<Option<Metadata>, Error> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Ok(_) => Err(Error::UnsafePath),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn record(dir: &Path, total: u64, digest: Digest) -> Result<(), Error> {
    check_dir(dir)?;
    let path = dir.join(PROOF);
    regular(&path)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(MAGIC)?;
    temp.write_all(&total.to_be_bytes())?;
    temp.write_all(digest.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn proof(path: &Path, meta: &Metadata) -> Result<(u64, Digest), Error> {
    if meta.len() != 44 {
        return Err(Error::InvalidProof);
    }
    let mut file = File::open(path)?;
    let mut magic = [0; 4];
    let mut total = [0; 8];
    let mut digest = [0; 32];
    file.read_exact(&mut magic)?;
    file.read_exact(&mut total)?;
    file.read_exact(&mut digest)?;
    if &magic != MAGIC {
        return Err(Error::InvalidProof);
    }
    Ok((u64::from_be_bytes(total), digest.into()))
}

fn unchanged(before: &Metadata, after: &Metadata) -> Result<(), Error> {
    if !after.is_file() || before.len() != after.len() {
        return Err(Error::Mismatch);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev()
            || before.ino() != after.ino()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return Err(Error::Mismatch);
        }
    }
    Ok(())
}

pub fn inspect(
    dir: &Path,
    output: &Path,
    expected: Option<Digest>,
    token: &CancelToken,
) -> Result<bool, Error> {
    if token.is_cancelled() {
        return Err(Error::Cancelled);
    }
    check_dir(dir)?;
    let path = dir.join(PROOF);
    let stored = regular(&path)?;
    check_dir(output.parent().ok_or(Error::UnsafePath)?)?;
    let Some(meta) = regular(output)? else {
        return Ok(false);
    };
    let (total, digest) = proof(&path, &stored.ok_or(Error::MissingProof)?)?;
    if meta.len() != total || expected.is_some_and(|d| d != digest) {
        return Err(Error::Mismatch);
    }
    let file = File::open(output)?;
    unchanged(&meta, &file.metadata()?)?;
    let mut reader = Cancellable::new(file, token.clone());
    let result = integrity::verify(&mut reader, total, digest);
    if token.is_cancelled() {
        return Err(Error::Cancelled);
    }
    result.map_err(|e| match e {
        integrity::Error::Read { source, .. } => Error::from(source),
        _ => Error::Mismatch,
    })?;
    unchanged(&meta, &output.symlink_metadata()?)?;
    Ok(true)
}

#[must_use]
pub fn proven(dir: &Path) -> bool {
    dir.join(PROOF).symlink_metadata().is_ok()
}
