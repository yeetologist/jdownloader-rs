use crate::publish::validate_name;
use flate2::bufread::GzDecoder;
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
use tempfile::{Builder, TempPath};
use zip::{CompressionMethod, ZipReadOptions, read::ZipFileEntry, unstable::read::ZipIterable};

const MIB: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_DIRECTORIES: usize = 8192;
const MAX_FILE: u64 = 256 * MIB;
const MAX_TOTAL: u64 = 512 * MIB;
const MAX_RATIO: u64 = 200;
const MAX_VOLUMES: usize = 999;
const MAX_RENAMES: u16 = 99;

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
    WrongPassword,
    MissingVolume,
    Cancelled,
    NoSpace,
    Io(io::ErrorKind),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidZip => "invalid or unsupported ZIP archive",
            Self::InvalidTar => "invalid or unsupported TAR archive",
            Self::Invalid7z => "invalid or unsupported 7z archive",
            Self::Encrypted => "archive requires a password",
            Self::Multipart => {
                "only the first volume of a split 7z, ZIP or TAR archive can be extracted"
            }
            Self::UnsupportedFormat => "unsupported archive extension",
            Self::UnsafeEntry => "unsafe archive entry or path",
            Self::Limit => "archive extraction limit exceeded",
            Self::Exists => "extraction destination already exists",
            Self::WrongPassword => "archive password is incorrect",
            Self::MissingVolume => "archive volume set is incomplete",
            Self::Cancelled => "archive extraction was cancelled",
            Self::NoSpace => "insufficient disk space for extraction",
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
    fn from(error: zip::result::ZipError) -> Self {
        match error {
            zip::result::ZipError::InvalidPassword => Self::WrongPassword,
            _ => Self::InvalidZip,
        }
    }
}

impl From<sevenz_rust2::Error> for Error {
    fn from(error: sevenz_rust2::Error) -> Self {
        match error {
            sevenz_rust2::Error::PasswordRequired => Self::Encrypted,
            sevenz_rust2::Error::MaybeBadPassword(_) => Self::WrongPassword,
            sevenz_rust2::Error::MaxMemLimited { .. }
            | sevenz_rust2::Error::EntryLimitExceeded { .. }
            | sevenz_rust2::Error::TotalSizeLimitExceeded { .. } => Self::Limit,
            _ => Self::Invalid7z,
        }
    }
}

pub type SpaceProbe = fn(&Path) -> io::Result<u64>;

#[derive(Default)]
pub struct Control {
    cancel: AtomicBool,
    processed: AtomicU64,
    total: AtomicU64,
    checksum: AtomicBool,
    space: Option<SpaceProbe>,
}

impl Control {
    #[must_use]
    pub fn with_space_probe(space: SpaceProbe) -> Self {
        Self {
            space: Some(space),
            ..Self::default()
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn processed(&self) -> u64 {
        self.processed.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn checksum_failed(&self) -> bool {
        self.checksum.load(Ordering::Relaxed)
    }

    fn interrupt(&self) -> io::Result<()> {
        if self.cancelled() {
            return Err(io::Error::other("extraction cancelled"));
        }
        Ok(())
    }

    fn room(&self, dir: &Path, size: u64) -> Result<(), Error> {
        let Some(probe) = self.space else {
            return Ok(());
        };
        crate::space::check(size.saturating_add(crate::space::FORCED_FREE), probe(dir)?)
            .map_err(|_| Error::NoSpace)
    }

    fn observe(&self, error: &io::Error) {
        let sevenz = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<sevenz_rust2::Error>())
            .is_some_and(|inner| matches!(inner, sevenz_rust2::Error::ChecksumVerificationFailed));
        let zip =
            error.kind() == io::ErrorKind::InvalidData && error.to_string() == "Invalid checksum";
        if sevenz || zip {
            self.checksum.store(true, Ordering::Relaxed);
        }
    }
}

struct Counted<'a, R> {
    inner: R,
    control: &'a Control,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.control.interrupt()?;
        let read = self.inner.read(buf)?;
        self.control
            .processed
            .fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

impl<R: Seek> Seek for Counted<'_, R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

struct Tracked<'a, R> {
    inner: R,
    control: &'a Control,
}

impl<R: Read> Read for Tracked<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.control.interrupt()?;
        self.inner
            .read(buf)
            .inspect_err(|error| self.control.observe(error))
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
    file_name(source).is_some_and(|name| {
        first_volume(name).map_or_else(
            || !multipart(&name.to_ascii_lowercase()) && archive_name(name).is_some(),
            |(base, _)| archive_name(base).is_some(),
        )
    })
}

#[must_use]
pub fn is_first_volume(source: &Path) -> bool {
    file_name(source)
        .and_then(first_volume)
        .is_some_and(|(base, _)| archive_name(base).is_some())
}

fn file_name(source: &Path) -> Option<&str> {
    source.file_name()?.to_str()
}

fn first_volume(name: &str) -> Option<(&str, usize)> {
    let (base, ext) = name.rsplit_once('.')?;
    let lower = base.to_ascii_lowercase();
    let known = [".7z", ".zip", ".tar", ".tar.gz"]
        .iter()
        .any(|suffix| lower.ends_with(suffix));
    (known
        && ext.len() >= 3
        && ext.bytes().all(|b| b.is_ascii_digit())
        && ext.parse::<u32>().ok() == Some(1))
    .then_some((base, ext.len()))
}

fn archive_name(name: &str) -> Option<(&str, Format)> {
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

fn volume_set(source: &Path) -> Result<Vec<PathBuf>, Error> {
    let Some((base, width)) = file_name(source).and_then(first_volume) else {
        if is_multipart(source) {
            return Err(Error::Multipart);
        }
        return Ok(vec![source.to_owned()]);
    };
    let mut volumes = vec![source.to_owned()];
    for index in 2..=MAX_VOLUMES {
        let next = source.with_file_name(format!("{base}.{index:0width$}"));
        match next.symlink_metadata() {
            Ok(_) => volumes.push(next),
            Err(e) if e.kind() == io::ErrorKind::NotFound => break,
            Err(e) => return Err(e.into()),
        }
    }
    if volumes.len() < 2 {
        return Err(Error::MissingVolume);
    }
    let extra = source.with_file_name(format!("{base}.{:0width$}", volumes.len() + 1));
    if volumes.len() == MAX_VOLUMES && extra.symlink_metadata().is_ok() {
        return Err(Error::Limit);
    }
    Ok(volumes)
}

fn join_volumes(volumes: &[PathBuf], into: &Path, control: &Control) -> Result<File, Error> {
    let mut output = File::create_new(into)?;
    let mut remaining = MAX_TOTAL;
    for volume in volumes {
        let mut input = Counted {
            inner: File::open(volume)?,
            control,
        }
        .take(remaining + 1);
        let copied = io::copy(&mut input, &mut output)?;
        remaining = remaining.checked_sub(copied).ok_or(Error::Limit)?;
    }
    drop(output);
    Ok(File::open(into)?)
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
    control: &'a Control,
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
        input: impl Read,
        invalid: Error,
    ) -> Result<(), Error> {
        let mut input = Tracked {
            inner: input,
            control: self.control,
        };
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
            self.control.room(self.root, size)?;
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

fn unpack_zip(
    file: impl Read + Seek,
    mut compressed: u64,
    password: Option<&str>,
    stage: &mut Extraction<'_>,
) -> Result<(), Error> {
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
        if entry.encrypted() && password.is_none() {
            return Err(Error::Encrypted);
        }
        if !matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return Err(Error::InvalidZip);
        }
        compressed = compressed
            .checked_sub(entry.compressed_size())
            .ok_or(Error::Limit)?;
        if size > MIB + MAX_RATIO * entry.compressed_size() {
            return Err(Error::Limit);
        }
        let directory = entry.is_dir();
        let options = ZipReadOptions::default().password(password.map(str::as_bytes));
        let input = entry.with_reader(files.reader_mut(), options)?;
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

fn unpack_7z(
    mut file: impl Read + Seek,
    password: Option<&str>,
    stage: &mut Extraction<'_>,
) -> Result<(), Error> {
    let secret = password.map_or_else(sevenz_rust2::Password::empty, sevenz_rust2::Password::from);
    let archive =
        sevenz_rust2::Archive::read_with_memory_limit(&mut file, &secret, SEVENZ_MEMORY_KB)?;
    if archive.files.len() > MAX_ENTRIES {
        return Err(Error::Limit);
    }
    if password.is_none() && (0..archive.files.len()).any(|index| archive.is_file_encrypted(index))
    {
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
    let mut reader = sevenz_rust2::ArchiveReader::from_archive(archive, file, secret);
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

fn unpack(
    file: File,
    root: &Path,
    format: Format,
    password: Option<&str>,
    control: &Control,
) -> Result<(), Error> {
    let compressed = file.metadata()?.len();
    if compressed > MAX_TOTAL {
        return Err(Error::Limit);
    }
    control.total.store(compressed, Ordering::Relaxed);
    control.processed.store(0, Ordering::Relaxed);
    let file = Counted {
        inner: file,
        control,
    };
    let mut stage = Extraction {
        root,
        control,
        remaining: MAX_TOTAL.min(MIB + MAX_RATIO * compressed),
        names: HashSet::new(),
        dirs: HashMap::new(),
    };
    match format {
        Format::Zip => unpack_zip(file, compressed, password, &mut stage),
        Format::SevenZ => unpack_7z(file, password, &mut stage),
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

fn detect(source: &Path, joined: &Path) -> Result<Format, Error> {
    let name = file_name(source).unwrap_or_default();
    let base = first_volume(name).map_or(name, |(base, _)| base);
    if let Some((_, format)) = archive_name(base) {
        return Ok(format);
    }
    let mut magic = [0; 6];
    let read = File::open(joined)?.read(&mut magic)?;
    Ok(if read == magic.len() && magic == SEVENZ_SIGNATURE {
        Format::SevenZ
    } else {
        Format::Zip
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Existing {
    #[default]
    Fail,
    Skip,
    Rename,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cleanup {
    #[default]
    Keep,
    DeleteArchive,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub passwords: Vec<String>,
    pub existing: Existing,
    pub cleanup: Cleanup,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Extracted {
        dest: PathBuf,
        removed: Vec<PathBuf>,
    },
    Skipped(PathBuf),
}

pub fn auto_destination(source: &Path) -> Result<PathBuf, Error> {
    let name = file_name(source).ok_or(Error::UnsupportedFormat)?;
    let base = match first_volume(name) {
        Some((base, _)) => base,
        None if multipart(&name.to_ascii_lowercase()) => return Err(Error::Multipart),
        None => name,
    };
    let (stem, _) = archive_name(base).ok_or(Error::UnsupportedFormat)?;
    validate_name(stem).map_err(|_| Error::UnsafeEntry)?;
    Ok(source.with_file_name(stem))
}

pub fn extract_auto(source: &Path) -> Result<PathBuf, Error> {
    let dest = auto_destination(source)?;
    extract(source, &dest)?;
    Ok(dest)
}

pub fn extract(source: &Path, dest: &Path) -> Result<(), Error> {
    match extract_with(source, dest, &Options::default())? {
        Outcome::Extracted { .. } => Ok(()),
        Outcome::Skipped(_) => Err(Error::Exists),
    }
}

fn occupied(path: &Path) -> Result<bool, Error> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn renamed(dest: &Path, suffix: u16) -> Result<PathBuf, Error> {
    let name = file_name(dest).ok_or(Error::UnsafeEntry)?;
    let leaf = format!("{name} ({suffix})");
    validate_name(&leaf).map_err(|_| Error::UnsafeEntry)?;
    Ok(dest.with_file_name(leaf))
}

fn private_stage(parent: &Path, prefix: &str) -> Result<tempfile::TempDir, Error> {
    let mut builder = Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(parent)?)
}

fn unpack_with_passwords(
    joined: &Path,
    root: &Path,
    format: Format,
    passwords: &[String],
    control: &Control,
) -> Result<Option<usize>, Error> {
    let candidates: Vec<Option<&str>> = if passwords.is_empty() {
        vec![None]
    } else {
        std::iter::once(None)
            .chain(passwords.iter().map(|p| Some(p.as_str())))
            .collect()
    };
    let mut last = Error::Encrypted;
    for (index, password) in candidates.into_iter().enumerate() {
        fs::create_dir(root)?;
        match unpack(File::open(joined)?, root, format, password, control) {
            Ok(()) => return Ok(index.checked_sub(1)),
            Err(_) if control.cancelled() => return Err(Error::Cancelled),
            Err(error @ (Error::Encrypted | Error::WrongPassword)) => last = error,
            Err(Error::InvalidZip | Error::Invalid7z) if password.is_some() => {
                last = Error::WrongPassword;
            }
            Err(error) => return Err(error),
        }
        fs::remove_dir_all(root)?;
    }
    Err(last)
}

fn persist(root: PathBuf, dest: &Path, existing: Existing) -> Result<PathBuf, Error> {
    let mut stage = TempPath::try_from_path(root)?;
    let mut suffix = 0;
    loop {
        let target = if suffix == 0 {
            dest.to_owned()
        } else {
            renamed(dest, suffix)?
        };
        match stage.persist_noclobber(&target) {
            Ok(()) => return Ok(target),
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => stage = e.path,
            Err(e) => return Err(e.error.into()),
        }
        if existing != Existing::Rename || suffix == MAX_RENAMES {
            return Err(Error::Exists);
        }
        suffix += 1;
    }
}

fn remove_volumes(volumes: Vec<PathBuf>) -> Vec<PathBuf> {
    volumes
        .into_iter()
        .filter(|volume| fs::remove_file(volume).is_ok())
        .collect()
}

pub const STAGE_PREFIX: &str = ".jd-extract-";

pub struct Staged {
    pub stage: PathBuf,
    pub volumes: Vec<PathBuf>,
    pub password: Option<usize>,
}

fn checked_volumes(source: &Path) -> Result<Vec<PathBuf>, Error> {
    parent_dir(source)?;
    let volumes = volume_set(source)?;
    for volume in &volumes {
        if !volume.symlink_metadata()?.is_file() {
            return Err(Error::UnsafeEntry);
        }
    }
    Ok(volumes)
}

pub fn volumes(source: &Path) -> Result<Vec<PathBuf>, Error> {
    checked_volumes(source)
}

fn prepare(
    source: &Path,
    parent: &Path,
    passwords: &[String],
    control: &Control,
    prefix: &str,
) -> Result<(tempfile::TempDir, Vec<PathBuf>, Option<usize>), Error> {
    let volumes = checked_volumes(source)?;
    let stage = private_stage(parent, prefix)?;
    let joined = if volumes.len() > 1 {
        let path = stage.path().join("joined");
        join_volumes(&volumes, &path, control).map_err(|error| {
            if control.cancelled() {
                Error::Cancelled
            } else {
                error
            }
        })?;
        path
    } else {
        source.to_owned()
    };
    let format = detect(source, &joined)?;
    let root = stage.path().join("contents");
    let password = unpack_with_passwords(&joined, &root, format, passwords, control)?;
    if volumes.len() > 1 {
        fs::remove_file(&joined)?;
    }
    Ok((stage, volumes, password))
}

pub fn stage(
    source: &Path,
    dest: &Path,
    passwords: &[String],
    control: &Control,
    prefix: &str,
) -> Result<Staged, Error> {
    let parent = parent_dir(dest)?;
    let (stage, volumes, password) = prepare(source, parent, passwords, control, prefix)?;
    Ok(Staged {
        stage: stage.keep(),
        volumes,
        password,
    })
}

pub fn persist_stage(stage: &Path, dest: &Path, existing: Existing) -> Result<PathBuf, Error> {
    parent_dir(dest)?;
    if !stage.symlink_metadata()?.is_dir() {
        return Err(Error::UnsafeEntry);
    }
    let root = stage.join("contents");
    if !root.symlink_metadata()?.is_dir() {
        return Err(Error::UnsafeEntry);
    }
    let dest = persist_dir(&root, dest, existing)?;
    fs::remove_dir(stage)?;
    Ok(dest)
}

fn persist_dir(root: &Path, dest: &Path, existing: Existing) -> Result<PathBuf, Error> {
    let mut suffix = 0;
    loop {
        let target = if suffix == 0 {
            dest.to_owned()
        } else {
            renamed(dest, suffix)?
        };
        if !occupied(&target)? {
            match rename_noclobber(root, &target) {
                Ok(()) => return Ok(target),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e.into()),
            }
        }
        if existing != Existing::Rename || suffix == MAX_RENAMES {
            return Err(Error::Exists);
        }
        suffix += 1;
    }
}

fn rename_noclobber(from: &Path, to: &Path) -> io::Result<()> {
    let path = TempPath::try_from_path(from)?;
    match path.persist_noclobber(to) {
        Ok(()) => Ok(()),
        Err(e) => {
            e.path.keep()?;
            Err(e.error)
        }
    }
}

pub fn extract_with(source: &Path, dest: &Path, options: &Options) -> Result<Outcome, Error> {
    let parent = parent_dir(dest)?;
    if occupied(dest)? {
        match options.existing {
            Existing::Fail => return Err(Error::Exists),
            Existing::Skip => return Ok(Outcome::Skipped(dest.to_owned())),
            Existing::Rename => (),
        }
    }
    let control = Control::default();
    let (stage, volumes, _) = prepare(source, parent, &options.passwords, &control, STAGE_PREFIX)?;
    let root = stage.path().join("contents");
    let dest = persist(root, dest, options.existing)?;
    let removed = match options.cleanup {
        Cleanup::Keep => Vec::new(),
        Cleanup::DeleteArchive => remove_volumes(volumes),
    };
    Ok(Outcome::Extracted { dest, removed })
}
