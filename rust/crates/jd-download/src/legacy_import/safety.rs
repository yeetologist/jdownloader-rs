use super::{
    DestinationMapping, ExcludedCategory, ExistingFileStatus, HashAlgorithm, LegacyHashInfo,
};
use md5::Md5;
use reqwest::Url;
use sha1_smol::Sha1;
use sha2::{Digest as _, Sha256, Sha512};
use std::{
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

const MAX_VERIFY_FILE_BYTES: u64 = 16 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UrlCheck {
    Safe(String),
    Excluded(ExcludedCategory, String),
}

pub fn check_url(raw: &str) -> UrlCheck {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return UrlCheck::Excluded(ExcludedCategory::InvalidUrl, "empty URL".to_owned());
    }
    if trimmed.starts_with("CRYPTED:") {
        return UrlCheck::Excluded(
            ExcludedCategory::ProtectedUrl,
            "encrypted protected container or decrypter URL".to_owned(),
        );
    }
    let Ok(url) = Url::parse(trimmed) else {
        return UrlCheck::Excluded(ExcludedCategory::InvalidUrl, "malformed URL".to_owned());
    };
    if !matches!(url.scheme(), "http" | "https") {
        return UrlCheck::Excluded(
            ExcludedCategory::UnsupportedScheme,
            format!("unsupported scheme {}", url.scheme()),
        );
    }
    if !url.username().is_empty() || url.password().is_some() {
        return UrlCheck::Excluded(
            ExcludedCategory::Credentials,
            "URL contains embedded credentials".to_owned(),
        );
    }
    if is_temporary_signed_url(&url) {
        return UrlCheck::Excluded(
            ExcludedCategory::TemporarySignedUrl,
            "temporary signed or expiring CDN URL".to_owned(),
        );
    }
    UrlCheck::Safe(url.to_string())
}

pub fn is_temporary_signed_url(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let path = url.path().to_ascii_lowercase();
    if host.ends_with(".gofile.io") && path.starts_with("/download/") {
        return true;
    }
    let mut has_expiry = false;
    let mut has_token_or_sig = false;
    for (k, _) in url.query_pairs() {
        let key = k.to_ascii_lowercase();
        if key == "x-amz-signature"
            || key == "x-amz-security-token"
            || key == "x-goog-signature"
            || key == "sv"
            || key == "st"
        {
            return true;
        }
        if matches!(
            key.as_str(),
            "expires" | "expire" | "exp" | "e" | "validto" | "se"
        ) {
            has_expiry = true;
        }
        if matches!(
            key.as_str(),
            "token" | "sig" | "signature" | "hash" | "md5" | "auth" | "key" | "hdnts" | "n"
        ) {
            has_token_or_sig = true;
        }
    }
    if has_expiry && has_token_or_sig {
        return true;
    }
    (host.contains("bunkr") || host.contains("scdn") || host.contains("cdn"))
        && url.query_pairs().any(|(k, _)| {
            let key = k.to_ascii_lowercase();
            key == "token" || key == "expires" || key == "n"
        })
}

pub fn is_credential_property(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "pass"
            | "pwlist"
            | "password"
            | "password_protected"
            | "cookie"
            | "cookies"
            | "authorization"
            | "auth"
            | "token"
            | "secret"
            | "apikey"
            | "api_key"
            | "session"
            | "headers"
    )
}

pub fn sanitize_filename(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains(['/', '\\', '\0'])
        || trimmed.chars().any(char::is_control)
    {
        return None;
    }
    Some(trimmed.to_owned())
}

pub fn map_and_validate_folder(
    raw_folder: &str,
    legacy_root: Option<&str>,
    mappings: &[DestinationMapping],
    fallback_root: Option<&Path>,
) -> Result<PathBuf, String> {
    let trimmed = raw_folder.trim();
    if trimmed.is_empty() {
        return Err("empty destination folder".to_owned());
    }
    if trimmed.contains('\0') || trimmed.chars().any(char::is_control) {
        return Err("destination folder contains control characters".to_owned());
    }
    if has_traversal_segment(trimmed) {
        return Err("destination folder contains parent traversal".to_owned());
    }
    let normalized = trimmed.replace('\\', "/");
    for mapping in mappings {
        let from_norm = mapping
            .from_prefix
            .trim_end_matches(['/', '\\'])
            .replace('\\', "/");
        if from_norm.is_empty() {
            continue;
        }
        if normalized == from_norm {
            return validate_absolute_safe_dir(&mapping.to_dir);
        }
        if let Some(rest) = normalized.strip_prefix(&format!("{from_norm}/")) {
            let joined = join_safe_relative(&mapping.to_dir, rest)?;
            return validate_absolute_safe_dir(&joined);
        }
    }
    if let (Some(old_root), Some(new_root)) = (legacy_root, fallback_root) {
        let old_norm = old_root.trim_end_matches(['/', '\\']).replace('\\', "/");
        if !old_norm.is_empty() {
            if normalized == old_norm {
                return validate_absolute_safe_dir(new_root);
            }
            if let Some(rest) = normalized.strip_prefix(&format!("{old_norm}/")) {
                let joined = join_safe_relative(new_root, rest)?;
                return validate_absolute_safe_dir(&joined);
            }
        }
    }
    let candidate = PathBuf::from(trimmed);
    if !candidate.is_absolute() {
        if let Some(root) = fallback_root {
            let joined = join_safe_relative(root, &normalized)?;
            return validate_absolute_safe_dir(&joined);
        }
        return Err("relative destination folder without mapping or fallback root".to_owned());
    }
    validate_absolute_safe_dir(&candidate)
}

fn has_traversal_segment(raw: &str) -> bool {
    raw.split(['/', '\\']).any(|seg| seg == "..")
}

fn join_safe_relative(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut out = base.to_path_buf();
    for seg in rel.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains('\0') || seg.chars().any(char::is_control) {
            return Err("unsafe relative segment".to_owned());
        }
        out.push(seg);
    }
    Ok(out)
}

fn validate_absolute_safe_dir(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err("mapped destination is not absolute".to_owned());
    }
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err("mapped destination contains parent traversal".to_owned());
        }
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err("destination folder is a symlink".to_owned());
        }
        if !meta.is_dir() {
            return Err("destination folder path exists as a non-directory".to_owned());
        }
    }
    Ok(path.to_path_buf())
}

pub fn verify_existing_file(
    output: &Path,
    expected_size: Option<u64>,
    hash_info: Option<&LegacyHashInfo>,
) -> ExistingFileStatus {
    let Ok(meta) = fs::symlink_metadata(output) else {
        return ExistingFileStatus::Absent;
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return ExistingFileStatus::UncertainMatchRequiresConfirmation {
            existing_size: meta.len(),
            reason: "existing path is not a regular file".to_owned(),
        };
    }
    let existing_size = meta.len();
    if existing_size > MAX_VERIFY_FILE_BYTES {
        return ExistingFileStatus::UncertainMatchRequiresConfirmation {
            existing_size,
            reason: "existing file exceeds bounded hash verification limit".to_owned(),
        };
    }
    let Some(info) = hash_info else {
        let size_note = match expected_size {
            Some(sz) if sz == existing_size => "matching file size without trusted hash",
            Some(_) => "different file size and no trusted hash",
            None => "existing file without trusted hash",
        };
        return ExistingFileStatus::UncertainMatchRequiresConfirmation {
            existing_size,
            reason: size_note.to_owned(),
        };
    };
    if !info.trustworthy {
        return ExistingFileStatus::UncertainMatchRequiresConfirmation {
            existing_size,
            reason: "legacy hash is marked untrustworthy".to_owned(),
        };
    }
    match compute_file_hash(output, info.algorithm) {
        Ok(actual) if actual.eq_ignore_ascii_case(&info.hex) => {
            ExistingFileStatus::VerifiedHashMatch {
                algorithm: info.algorithm,
                hex: actual,
                existing_size,
            }
        }
        Ok(actual) => ExistingFileStatus::HashMismatchRequiresConfirmation {
            algorithm: info.algorithm,
            expected_hex: info.hex.clone(),
            actual_hex: actual,
            existing_size,
        },
        Err(reason) => ExistingFileStatus::UncertainMatchRequiresConfirmation {
            existing_size,
            reason,
        },
    }
}

pub fn compute_file_hash(path: &Path, algorithm: HashAlgorithm) -> Result<String, String> {
    let mut file = File::open(path).map_err(|_| "failed to open existing file".to_owned())?;
    let mut buf = [0_u8; 16384];
    match algorithm {
        HashAlgorithm::Sha256 => {
            let mut hasher = Sha256::new();
            read_into(&mut file, &mut buf, |chunk| hasher.update(chunk))?;
            Ok(to_hex(&hasher.finalize()))
        }
        HashAlgorithm::Sha512 => {
            let mut hasher = Sha512::new();
            read_into(&mut file, &mut buf, |chunk| hasher.update(chunk))?;
            Ok(to_hex(&hasher.finalize()))
        }
        HashAlgorithm::Sha1 => {
            let mut hasher = Sha1::new();
            read_into(&mut file, &mut buf, |chunk| hasher.update(chunk))?;
            Ok(hasher.digest().to_string())
        }
        HashAlgorithm::Md5 => {
            let mut hasher = Md5::new();
            read_into(&mut file, &mut buf, |chunk| hasher.update(chunk))?;
            Ok(to_hex(&hasher.finalize()))
        }
    }
}

fn read_into(file: &mut File, buf: &mut [u8], mut update: impl FnMut(&[u8])) -> Result<(), String> {
    loop {
        let n = file
            .read(buf)
            .map_err(|_| "failed reading existing file".to_owned())?;
        if n == 0 {
            return Ok(());
        }
        update(&buf[..n]);
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}
