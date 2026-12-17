use super::{Error, ExcludedCategory, ExcludedItem};
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};
use zip::ZipArchive;

pub const MAX_ZIP_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 50_000;
pub const MAX_ENTRY_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_TOTAL_UNCOMPRESSED_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_JSON_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_COMPRESSION_RATIO: u64 = 100;
const RATIO_THRESHOLD_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, Default)]
pub struct DiscoveredCopy {
    pub download_list: Option<PathBuf>,
    pub link_collector: Option<PathBuf>,
    pub packagizer_rules: Option<PathBuf>,
    pub filter_rules: Option<PathBuf>,
    pub general_settings: Option<PathBuf>,
    pub excluded_files: Vec<ExcludedItem>,
    pub source_fingerprint: String,
}

#[derive(Clone, Debug)]
pub struct ZipBounds {
    pub max_zip_bytes: u64,
    pub max_entries: usize,
    pub max_entry_bytes: u64,
    pub max_total_bytes: u64,
    pub max_ratio: u64,
}

impl Default for ZipBounds {
    fn default() -> Self {
        Self {
            max_zip_bytes: MAX_ZIP_BYTES,
            max_entries: MAX_ENTRIES,
            max_entry_bytes: MAX_ENTRY_BYTES,
            max_total_bytes: MAX_TOTAL_UNCOMPRESSED_BYTES,
            max_ratio: MAX_COMPRESSION_RATIO,
        }
    }
}

pub fn discover_explicit_copy(source: &Path) -> Result<DiscoveredCopy, Error> {
    let meta = fs::symlink_metadata(source).map_err(|_| Error::SourceNotFound)?;
    if meta.file_type().is_symlink() {
        return Err(Error::UnsafeSourcePath);
    }
    if meta.is_file() {
        return discover_single_file(source);
    }
    if !meta.is_dir() {
        return Err(Error::SourceNotFound);
    }
    let cfg_dir = if source.join("cfg").is_dir() {
        let cfg = source.join("cfg");
        if fs::symlink_metadata(&cfg).map_or(true, |m| m.file_type().is_symlink()) {
            return Err(Error::UnsafeSourcePath);
        }
        cfg
    } else {
        source.to_path_buf()
    };
    discover_cfg_dir(&cfg_dir)
}

fn discover_single_file(path: &Path) -> Result<DiscoveredCopy, Error> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(Error::UnsafeSourcePath)?;
    let mut out = DiscoveredCopy::default();
    if let Some(reason) = classify_excluded_filename(name) {
        out.excluded_files.push(ExcludedItem {
            category: reason,
            source: name.to_owned(),
            reason: "excluded sensitive or script file".to_owned(),
        });
        out.source_fingerprint = hash_files(&[])?;
        return Ok(out);
    }
    let lower = name.to_ascii_lowercase();
    let is_zip = has_ext(name, "zip");
    let is_json = has_ext(name, "json");
    if lower.starts_with("downloadlist") && is_zip {
        out.download_list = Some(path.to_path_buf());
    } else if lower.starts_with("linkcollector") && is_zip {
        out.link_collector = Some(path.to_path_buf());
    } else if lower.contains("packagizersettings") && is_json {
        out.packagizer_rules = Some(path.to_path_buf());
    } else if lower.contains("linkfiltersettings") && is_json {
        out.filter_rules = Some(path.to_path_buf());
    } else if lower.contains("generalsettings") && is_json {
        out.general_settings = Some(path.to_path_buf());
    } else {
        return Err(Error::UnsupportedSourceFile(name.to_owned()));
    }
    out.source_fingerprint = hash_files(&[path])?;
    Ok(out)
}

fn discover_cfg_dir(cfg_dir: &Path) -> Result<DiscoveredCopy, Error> {
    let mut out = DiscoveredCopy::default();
    let mut dl_candidates: Vec<(u64, bool, PathBuf)> = Vec::new();
    let mut lc_candidates: Vec<(u64, bool, PathBuf)> = Vec::new();

    let entries = fs::read_dir(cfg_dir).map_err(|_| Error::SourceNotFound)?;
    for entry_res in entries {
        let entry = entry_res.map_err(|_| Error::Io)?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|_| Error::Io)?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        if let Some(category) = classify_excluded_filename(&name) {
            out.excluded_files.push(ExcludedItem {
                category,
                source: name,
                reason: "excluded sensitive, credential, or script artifact".to_owned(),
            });
            continue;
        }
        classify_cfg_file(
            &name,
            path,
            &mut out,
            &mut dl_candidates,
            &mut lc_candidates,
        );
    }

    out.download_list = pick_latest_list(dl_candidates);
    out.link_collector = pick_latest_list(lc_candidates);
    out.excluded_files.sort_by(|a, b| a.source.cmp(&b.source));

    let mut hash_inputs: Vec<&Path> = Vec::new();
    for p in [
        out.download_list.as_deref(),
        out.link_collector.as_deref(),
        out.packagizer_rules.as_deref(),
        out.filter_rules.as_deref(),
        out.general_settings.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        hash_inputs.push(p);
    }
    out.source_fingerprint = hash_files(&hash_inputs)?;
    Ok(out)
}

fn classify_cfg_file(
    name: &str,
    path: PathBuf,
    out: &mut DiscoveredCopy,
    dl_candidates: &mut Vec<(u64, bool, PathBuf)>,
    lc_candidates: &mut Vec<(u64, bool, PathBuf)>,
) {
    let lower = name.to_ascii_lowercase();
    if let Some((num, is_numbered)) = parse_list_zip(&lower, "downloadlist") {
        dl_candidates.push((num, is_numbered, path));
    } else if let Some((num, is_numbered)) = parse_list_zip(&lower, "linkcollector") {
        lc_candidates.push((num, is_numbered, path));
    } else if lower == "org.jdownloader.controlling.packagizer.packagizersettings.rulelist.json" {
        out.packagizer_rules = Some(path);
    } else if lower == "org.jdownloader.controlling.filter.linkfiltersettings.filterlist.json" {
        out.filter_rules = Some(path);
    } else if lower == "org.jdownloader.settings.generalsettings.json" {
        out.general_settings = Some(path);
    }
}

fn parse_list_zip(lower: &str, prefix: &str) -> Option<(u64, bool)> {
    let rest = lower.strip_prefix(prefix)?.strip_suffix(".zip")?;
    if rest.is_empty() {
        Some((0, false))
    } else if rest.bytes().all(|b| b.is_ascii_digit()) {
        rest.parse::<u64>().ok().map(|n| (n, true))
    } else {
        None
    }
}

fn pick_latest_list(mut candidates: Vec<(u64, bool, PathBuf)>) -> Option<PathBuf> {
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    candidates.into_iter().next().map(|(_, _, path)| path)
}

fn has_ext(name: &str, ext: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

pub fn classify_excluded_filename(name: &str) -> Option<ExcludedCategory> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("accountsettings")
        || lower.contains("authentication")
        || lower.contains("myjdownloader")
        || lower.contains("cookie")
        || lower.contains("password")
        || has_ext(name, "ejs")
    {
        return Some(ExcludedCategory::Credentials);
    }
    if lower.contains("eventscripter")
        || lower.contains("reconnect")
        || has_ext(name, "js")
        || has_ext(name, "sh")
        || has_ext(name, "bat")
        || has_ext(name, "cmd")
        || has_ext(name, "ps1")
    {
        return Some(ExcludedCategory::Script);
    }
    if has_ext(name, "part") || has_ext(name, "jd2") {
        return Some(ExcludedCategory::PartialState);
    }
    None
}

pub fn read_bounded_zip(
    path: &Path,
    bounds: &ZipBounds,
) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    let meta = fs::symlink_metadata(path).map_err(|_| Error::Io)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(Error::UnsafeSourcePath);
    }
    if meta.len() > bounds.max_zip_bytes {
        return Err(Error::ArchiveLimitExceeded(
            "compressed archive exceeds limit",
        ));
    }
    let file = File::open(path).map_err(|_| Error::Io)?;
    let mut archive = ZipArchive::new(file).map_err(|_| Error::InvalidArchive)?;
    if archive.is_empty() {
        return Err(Error::InvalidArchive);
    }
    if archive.len() > bounds.max_entries {
        return Err(Error::ArchiveLimitExceeded(
            "archive entry count exceeds limit",
        ));
    }

    let mut entries = BTreeMap::new();
    let mut total_bytes: u64 = 0;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| Error::InvalidArchive)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|_| Error::InvalidArchive)?
            .into_owned();
        validate_zip_entry_name(&name)?;
        let declared_size = entry.size();
        let compressed_size = entry.compressed_size();
        if declared_size > bounds.max_entry_bytes {
            return Err(Error::ArchiveLimitExceeded(
                "archive entry exceeds size limit",
            ));
        }
        if declared_size > RATIO_THRESHOLD_BYTES {
            let ratio_limit = compressed_size.max(1).saturating_mul(bounds.max_ratio);
            if declared_size > ratio_limit {
                return Err(Error::ArchiveLimitExceeded(
                    "archive compression ratio exceeds limit",
                ));
            }
        }
        let mut buf = Vec::new();
        let limit = bounds.max_entry_bytes.saturating_add(1);
        entry
            .take(limit)
            .read_to_end(&mut buf)
            .map_err(|_| Error::InvalidArchive)?;
        let actual = u64::try_from(buf.len()).unwrap_or(u64::MAX);
        if actual > bounds.max_entry_bytes {
            return Err(Error::ArchiveLimitExceeded(
                "archive entry stream exceeds size limit",
            ));
        }
        if actual > RATIO_THRESHOLD_BYTES {
            let ratio_limit = compressed_size.max(1).saturating_mul(bounds.max_ratio);
            if actual > ratio_limit {
                return Err(Error::ArchiveLimitExceeded(
                    "archive actual ratio exceeds limit",
                ));
            }
        }
        total_bytes = total_bytes.saturating_add(actual);
        if total_bytes > bounds.max_total_bytes {
            return Err(Error::ArchiveLimitExceeded(
                "archive total uncompressed bytes exceed limit",
            ));
        }
        if entries.insert(name, buf).is_some() {
            return Err(Error::InvalidArchive);
        }
    }
    Ok(entries)
}

fn validate_zip_entry_name(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\0')
        || name.contains('\\')
        || name.split('/').any(|part| part == ".." || part == ".")
    {
        return Err(Error::UnsafeArchiveEntry(name.to_owned()));
    }
    Ok(())
}

pub fn read_bounded_json_file(path: &Path) -> Result<Vec<u8>, Error> {
    let meta = fs::symlink_metadata(path).map_err(|_| Error::Io)?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(Error::UnsafeSourcePath);
    }
    if meta.len() > MAX_JSON_FILE_BYTES {
        return Err(Error::ArchiveLimitExceeded("json file exceeds size limit"));
    }
    let file = File::open(path).map_err(|_| Error::Io)?;
    let mut buf = Vec::new();
    file.take(MAX_JSON_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| Error::Io)?;
    if u64::try_from(buf.len()).unwrap_or(u64::MAX) > MAX_JSON_FILE_BYTES {
        return Err(Error::ArchiveLimitExceeded("json file exceeds size limit"));
    }
    Ok(buf)
}

fn hash_files(paths: &[&Path]) -> Result<String, Error> {
    let mut hasher = Sha256::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        hasher.update(name.as_bytes());
        hasher.update([0]);
        let mut file = File::open(path).map_err(|_| Error::Io)?;
        let mut buf = [0_u8; 8192];
        loop {
            let n = file.read(&mut buf).map_err(|_| Error::Io)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        hasher.update([0xff]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}
