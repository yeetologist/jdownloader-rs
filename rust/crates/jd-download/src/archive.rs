use crate::publish::validate_name;
use flate2::bufread::GzDecoder;
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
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
    InvalidTar,
    Invalid7z,
    Encrypted,
    Multipart,
    UnsupportedFormat,
    UnsafeEntry,
    Limit,
    Exists,
    Io(io::ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidZip => "invalid or unsupported ZIP archive",
            Self::InvalidTar => "invalid or unsupported TAR archive",
            Self::Invalid7z => "invalid or unsupported 7z archive",
            Self::Encrypted => "password-protected archives are not supported",
            Self::Multipart => "multipart archives are not supported",
            Self::UnsupportedFormat => "unsupported archive extension",
            Self::UnsafeEntry => "unsafe archive entry or path",
            Self::Limit => "archive extraction limit exceeded",
            Self::Exists => "extraction destination already exists",
            Self::Io(_) => "archive extraction I/O error",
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

impl From<sevenz_rust2::Error> for Error {
    fn from(error: sevenz_rust2::Error) -> Self {
        match error {
            sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => {
                Self::Encrypted
            }
            sevenz_rust2::Error::MaxMemLimited { .. }
            | sevenz_rust2::Error::EntryLimitExceeded { .. }
            | sevenz_rust2::Error::TotalSizeLimitExceeded { .. } => Self::Limit,
            _ => Self::Invalid7z,
        }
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

#[derive(Clone, Copy)]
enum Format {
    Zip,
    Tar,
    TarGz,
    SevenZ,
}

const SEVENZ_SIGNATURE: [u8; 6] = [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C];
const SEVENZ_MEMORY_KB: usize = 128 * 1024;

fn numbered(text: &str, prefix: &str) -> bool {
    text.strip_prefix(prefix)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn multipart(lower: &str) -> bool {
    let Some((stem, ext)) = lower.rsplit_once('.') else {
        return false;
    };
    let volume = |format: &str| {
        stem.strip_suffix(format).is_some()
            && !ext.is_empty()
            && ext.bytes().all(|b| b.is_ascii_digit())
    };
    volume(".7z")
        || volume(".zip")
        || volume(".tar")
        || volume(".rar")
        || numbered(ext, "z")
        || numbered(ext, "r")
        || (ext == "rar"
            && stem
                .rsplit_once('.')
                .is_some_and(|(_, part)| numbered(part, "part")))
}

#[must_use]
pub fn is_multipart(source: &Path) -> bool {
    source
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| multipart(&name.to_ascii_lowercase()))
}

#[must_use]
pub fn is_supported(source: &Path) -> bool {
    !is_multipart(source) && archive_name(source).is_some()
}

fn archive_name(source: &Path) -> Option<(&str, Format)> {
    let name = source.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    for (suffix, format) in [
        (".tar.gz", Format::TarGz),
        (".tar", Format::Tar),
        (".zip", Format::Zip),
        (".7z", Format::SevenZ),
    ] {
        if let Some(stem) = lower.strip_suffix(suffix) {
            return Some((&name[..stem.len()], format));
        }
    }
    None
}

fn validate_zip_type(entry: &ZipFileEntry<'_>) -> Result<(), Error> {
    let mode = entry.unix_mode().unwrap_or_default() & 0o170_000;
    let expected = if entry.is_dir() { 0o040_000 } else { 0o100_000 };
    if entry.is_symlink() || (mode != 0 && mode != expected) {
        return Err(Error::UnsafeEntry);
    }
    Ok(())
}

fn validate_path(path: &str) -> Result<(), Error> {
    if path.len() > 1024 || path.split('/').count() > 32 {
        return Err(Error::Limit);
    }
    for component in path.split('/') {
        validate_name(component).map_err(|_| Error::UnsafeEntry)?;
    }
    Ok(())
}

struct Extraction<'a> {
    root: &'a Path,
    remaining: u64,
    names: HashSet<String>,
    dirs: HashMap<String, PathBuf>,
}

impl Extraction<'_> {
    fn create_dirs(&mut self, path: &Path) -> Result<(), Error> {
        if path.as_os_str().is_empty() {
            return Ok(());
        }
        let key = path.to_str().ok_or(Error::UnsafeEntry)?.to_lowercase();
        if let Some(existing) = self.dirs.get(&key) {
            return if existing == path {
                Ok(())
            } else {
                Err(Error::UnsafeEntry)
            };
        }
        if self.names.contains(&key) {
            return Err(Error::UnsafeEntry);
        }
        if let Some(parent) = path.parent() {
            self.create_dirs(parent)?;
        }
        if self.dirs.len() >= MAX_DIRECTORIES {
            return Err(Error::Limit);
        }
        fs::create_dir(self.root.join(path))?;
        self.dirs.insert(key, path.to_owned());
        Ok(())
    }

    fn write_entry(
        &mut self,
        name: &str,
        directory: bool,
        size: u64,
        mut input: impl Read,
        invalid: Error,
    ) -> Result<(), Error> {
        let name = if directory {
            name.strip_suffix('/').unwrap_or(name)
        } else {
            name
        };
        validate_path(name)?;
        if self.names.len() >= MAX_ENTRIES || size > MAX_FILE || size > self.remaining {
            return Err(Error::Limit);
        }
        let key = name.to_lowercase();
        if self.names.contains(&key) || (!directory && self.dirs.contains_key(&key)) {
            return Err(Error::UnsafeEntry);
        }
        let path = Path::new(name);
        if directory {
            if size != 0 {
                return Err(invalid);
            }
            self.create_dirs(path)?;
        } else {
            self.create_dirs(path.parent().ok_or(Error::UnsafeEntry)?)?;
            let mut output = File::create_new(self.root.join(path))?;
            let written = io::copy(&mut input.by_ref().take(size), &mut output)?;
            if written != size {
                return Err(invalid);
            }
            self.remaining -= written;
        }
        self.names.insert(key);
        if input.read(&mut [0])? != 0 {
            return Err(invalid);
        }
        Ok(())
    }
}

fn unpack_zip(file: File, mut compressed: u64, stage: &mut Extraction<'_>) -> Result<(), Error> {
    let mut archive = ZipIterable::try_new(BufReader::new(file), zip::read::Config::default())?
        .enforce_header_consistency(true);
    if archive.len() > MAX_ENTRIES {
        return Err(Error::Limit);
    }
    let files = archive.files()?;
    while let Some(entry) = files.next() {
        let entry = entry?;
        validate_zip_type(&entry)?;
        let name = entry.name()?.into_owned();
        let size = entry.size();
        if entry.encrypted()
            || !matches!(
                entry.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            )
        {
            return Err(Error::InvalidZip);
        }
        compressed = compressed
            .checked_sub(entry.compressed_size())
            .ok_or(Error::Limit)?;
        if size > MIB + MAX_RATIO * entry.compressed_size() {
            return Err(Error::Limit);
        }
        let directory = entry.is_dir();
        let input = entry.with_reader(files.reader_mut(), ZipReadOptions::default())?;
        stage.write_entry(&name, directory, size, input, Error::InvalidZip)?;
    }
    Ok(())
}

fn hidden_suffix(field: &[u8]) -> bool {
    field.iter().skip_while(|&&b| b != 0).any(|&b| b != 0)
}

fn tar_path(header: &tar::Header) -> Result<String, Error> {
    let kind = header.entry_type();
    if !(kind.is_dir() || kind.is_file())
        || header.link_name_bytes().is_some()
        || hidden_suffix(&header.as_old().name)
        || header.as_ustar().is_some_and(|h| hidden_suffix(&h.prefix))
    {
        return Err(Error::UnsafeEntry);
    }
    String::from_utf8(header.path_bytes().into_owned()).map_err(|_| Error::UnsafeEntry)
}

fn read_tar(input: &mut impl Read, stage: &mut Extraction<'_>) -> Result<(), Error> {
    let mut archive = tar::Archive::new(&mut *input);
    for entry in archive.entries()?.raw(true) {
        let entry = entry.map_err(|_| Error::InvalidTar)?;
        let name = tar_path(entry.header())?;
        stage.write_entry(
            &name,
            entry.header().entry_type().is_dir(),
            entry.size(),
            entry,
            Error::InvalidTar,
        )?;
    }
    let mut padding = 0;
    let mut buffer = [0; 8192];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        if buffer[..n].iter().any(|&byte| byte != 0) {
            return Err(Error::InvalidTar);
        }
        padding += n;
    }
    if padding < 512 || !padding.is_multiple_of(512) {
        return Err(Error::InvalidTar);
    }
    Ok(())
}

fn unpack_tar(input: impl Read, stage: &mut Extraction<'_>) -> Result<(), Error> {
    let mut bounded = input.take(stage.remaining + 1);
    let result = read_tar(&mut bounded, stage);
    if bounded.limit() == 0 {
        return Err(Error::Limit);
    }
    result
}

fn sevenz_entry(entry: &sevenz_rust2::ArchiveEntry) -> Result<(), Error> {
    let mode = (entry.windows_attributes >> 16) & 0o170_000;
    let expected = if entry.is_directory {
        0o040_000
    } else {
        0o100_000
    };
    if entry.is_anti_item
        || (entry.has_windows_attributes
            && (entry.windows_attributes & 0x400 != 0
                || (entry.windows_attributes & 0x8000 != 0 && mode != 0 && mode != expected)))
    {
        return Err(Error::UnsafeEntry);
    }
    Ok(())
}

fn unpack_7z(mut file: File, stage: &mut Extraction<'_>) -> Result<(), Error> {
    let archive = sevenz_rust2::Archive::read_with_memory_limit(
        &mut file,
        &sevenz_rust2::Password::empty(),
        SEVENZ_MEMORY_KB,
    )?;
    if archive.files.len() > MAX_ENTRIES {
        return Err(Error::Limit);
    }
    if (0..archive.files.len()).any(|index| archive.is_file_encrypted(index)) {
        return Err(Error::Encrypted);
    }
    let declared = archive
        .files
        .iter()
        .try_fold(0_u64, |total, entry| total.checked_add(entry.size));
    if declared.is_none_or(|total| total > stage.remaining) {
        return Err(Error::Limit);
    }
    for entry in &archive.files {
        sevenz_entry(entry)?;
    }
    let mut reader =
        sevenz_rust2::ArchiveReader::from_archive(archive, file, sevenz_rust2::Password::empty());
    reader.set_thread_count(1);
    let mut failure = None;
    let result = reader.for_each_entries(|entry, input| {
        match stage.write_entry(
            entry.name(),
            entry.is_directory,
            entry.size,
            input,
            Error::Invalid7z,
        ) {
            Ok(()) => Ok(true),
            Err(error) => {
                failure = Some(match error {
                    Error::Io(
                        io::ErrorKind::InvalidData
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::Other,
                    ) => Error::Invalid7z,
                    error => error,
                });
                Err(sevenz_rust2::Error::Other("entry rejected".into()))
            }
        }
    });
    match (failure, result) {
        (Some(error), _) => Err(error),
        (None, result) => Ok(result?),
    }
}

fn unpack(file: File, root: &Path, format: Format) -> Result<(), Error> {
    let compressed = file.metadata()?.len();
    if compressed > MAX_TOTAL {
        return Err(Error::Limit);
    }
    let mut stage = Extraction {
        root,
        remaining: MAX_TOTAL.min(MIB + MAX_RATIO * compressed),
        names: HashSet::new(),
        dirs: HashMap::new(),
    };
    match format {
        Format::Zip => unpack_zip(file, compressed, &mut stage),
        Format::SevenZ => unpack_7z(file, &mut stage),
        Format::Tar => unpack_tar(BufReader::new(file), &mut stage),
        Format::TarGz => {
            let mut input = BufReader::new(file);
            unpack_tar(GzDecoder::new(&mut input), &mut stage)?;
            if !input.fill_buf()?.is_empty() {
                return Err(Error::InvalidTar);
            }
            Ok(())
        }
    }
}

fn detect(source: &Path) -> Result<Format, Error> {
    if is_multipart(source) {
        return Err(Error::Multipart);
    }
    if let Some((_, format)) = archive_name(source) {
        return Ok(format);
    }
    let mut magic = [0; 6];
    let read = File::open(source)?.read(&mut magic)?;
    Ok(if read == magic.len() && magic == SEVENZ_SIGNATURE {
        Format::SevenZ
    } else {
        Format::Zip
    })
}

pub fn extract_auto(source: &Path) -> Result<PathBuf, Error> {
    if is_multipart(source) {
        return Err(Error::Multipart);
    }
    let (stem, _) = archive_name(source).ok_or(Error::UnsupportedFormat)?;
    validate_name(stem).map_err(|_| Error::UnsafeEntry)?;
    let dest = source.with_file_name(stem);
    extract(source, &dest)?;
    Ok(dest)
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
    let format = detect(source)?;
    unpack(File::open(source)?, &root, format)?;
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
