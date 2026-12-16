use crate::publish::validate_name;
use std::{
    collections::HashSet,
    fmt,
    fs::{self, File},
    io::{self, BufReader, Read},
    path::{Path, PathBuf},
};
use tempfile::{Builder, TempPath};
use zip::{CompressionMethod, ZipReadOptions, read::ZipFileEntry, unstable::read::ZipIterable};

const MIB: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_DIRECTORIES: usize = 8192;
const MAX_FILE: u64 = 256 * MIB;
const MAX_TOTAL: u64 = 512 * MIB;
const MAX_RATIO: u64 = 200;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidZip,
    UnsafeEntry,
    Limit,
    Exists,
    Io(io::ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidZip => "invalid or unsupported ZIP archive",
            Self::UnsafeEntry => "unsafe ZIP entry or path",
            Self::Limit => "ZIP extraction limit exceeded",
            Self::Exists => "extraction destination already exists",
            Self::Io(_) => "ZIP extraction I/O error",
        })
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(_: zip::result::ZipError) -> Self {
        Self::InvalidZip
    }
}

fn parent_dir(path: &Path) -> Result<&Path, Error> {
    let parent = path.parent().ok_or(Error::UnsafeEntry)?;
    for dir in parent.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        if !dir.symlink_metadata()?.is_dir() {
            return Err(Error::UnsafeEntry);
        }
    }
    Ok(if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    })
}

fn entry_path(entry: &ZipFileEntry<'_>) -> Result<String, Error> {
    let mode = entry.unix_mode().unwrap_or_default() & 0o170_000;
    let expected = if entry.is_dir() { 0o040_000 } else { 0o100_000 };
    if entry.is_symlink() || (mode != 0 && mode != expected) {
        return Err(Error::UnsafeEntry);
    }
    let name = entry.name()?;
    let path = name.strip_suffix('/').unwrap_or(&name);
    if path.len() > 1024 || path.split('/').count() > 32 {
        return Err(Error::Limit);
    }
    for component in path.split('/') {
        validate_name(component).map_err(|_| Error::UnsafeEntry)?;
    }
    Ok(path.to_owned())
}

fn create_dirs(root: &Path, path: &Path, dirs: &mut HashSet<PathBuf>) -> Result<(), Error> {
    if path.as_os_str().is_empty() || dirs.contains(path) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        create_dirs(root, parent, dirs)?;
    }
    if dirs.len() >= MAX_DIRECTORIES {
        return Err(Error::Limit);
    }
    fs::create_dir(root.join(path))?;
    dirs.insert(path.to_owned());
    Ok(())
}

fn unpack(file: File, root: &Path) -> Result<(), Error> {
    let mut compressed = file.metadata()?.len();
    if compressed > MAX_TOTAL {
        return Err(Error::Limit);
    }
    let mut archive = ZipIterable::try_new(BufReader::new(file), zip::read::Config::default())?
        .enforce_header_consistency(true);
    if archive.len() > MAX_ENTRIES {
        return Err(Error::Limit);
    }
    let mut remaining = MAX_TOTAL.min(MIB + MAX_RATIO * compressed);
    let mut names = HashSet::new();
    let mut dirs = HashSet::new();
    let files = archive.files()?;
    while let Some(entry) = files.next() {
        let entry = entry?;
        let name = entry_path(&entry)?;
        let path = Path::new(&name);
        if !names.insert(name.to_lowercase()) {
            return Err(Error::UnsafeEntry);
        }
        let size = entry.size();
        if entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
            || (entry.is_dir() && size != 0)
        {
            return Err(Error::InvalidZip);
        }
        compressed = compressed
            .checked_sub(entry.compressed_size())
            .ok_or(Error::Limit)?;
        if size > MAX_FILE || size > remaining || size > MIB + MAX_RATIO * entry.compressed_size() {
            return Err(Error::Limit);
        }
        let directory = entry.is_dir();
        let mut input = entry.with_reader(files.reader_mut(), ZipReadOptions::default())?;
        if directory {
            create_dirs(root, path, &mut dirs)?;
        } else {
            create_dirs(root, path.parent().ok_or(Error::UnsafeEntry)?, &mut dirs)?;
            let mut output = File::create_new(root.join(path))?;
            let written = io::copy(&mut input.by_ref().take(size), &mut output)?;
            if written != size {
                return Err(Error::InvalidZip);
            }
            remaining -= written;
        }
        if input.read(&mut [0])? != 0 {
            return Err(Error::InvalidZip);
        }
    }
    Ok(())
}

pub fn extract(source: &Path, dest: &Path) -> Result<(), Error> {
    let parent = parent_dir(dest)?;
    match dest.symlink_metadata() {
        Ok(_) => return Err(Error::Exists),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    parent_dir(source)?;
    if !source.symlink_metadata()?.is_file() {
        return Err(Error::UnsafeEntry);
    }
    let mut builder = Builder::new();
    builder.prefix(".jd-extract-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let stage = builder.tempdir_in(parent)?;
    let root = stage.path().join("contents");
    fs::create_dir(&root)?;
    unpack(File::open(source)?, &root)?;
    TempPath::try_from_path(root)?
        .persist_noclobber(dest)
        .map_err(|e| {
            if e.error.kind() == io::ErrorKind::AlreadyExists {
                Error::Exists
            } else {
                e.error.into()
            }
        })
}
