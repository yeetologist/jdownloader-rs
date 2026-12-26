use crate::{attention::VerificationLevel, publish};
use md5::{Digest as _, Md5};
use sha2::Sha256;
use std::{
    fmt::Write as _,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

const COPY_BUF_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustedDigest {
    Sha256(String),
    Md5(String),
}

impl TrustedDigest {
    #[must_use]
    pub fn from_hex(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().to_ascii_lowercase();
        if !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match trimmed.len() {
            64 => Some(Self::Sha256(trimmed)),
            32 => Some(Self::Md5(trimmed)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ImportRequest<'a> {
    pub source: &'a Path,
    pub destination: &'a Path,
    pub expected_size: Option<u64>,
    pub trusted_digest: Option<TrustedDigest>,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportOutcome {
    pub published_path: PathBuf,
    pub bytes: u64,
    pub sha256: String,
    pub md5: Option<String>,
    pub verification: VerificationLevel,
    pub digest_algorithm: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("source path is unsafe or invalid")]
    InvalidSourcePath,
    #[error("source must be an existing regular file, not a symlink, directory or special file")]
    NotRegularFile,
    #[error("invalid destination filename: {0}")]
    InvalidDestinationName(#[from] publish::NameError),
    #[error("destination {} already exists; refusing to overwrite", .0.display())]
    DestinationExists(PathBuf),
    #[error("source file size mismatch: expected {expected} bytes, found {actual} bytes")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("source file changed during import: initial {initial} bytes, copied {copied} bytes")]
    SourceChangedDuringImport { initial: u64, copied: u64 },
    #[error("source file failed {algorithm} checksum verification")]
    DigestMismatch { algorithm: &'static str },
    #[error(
        "no trusted checksum is available for this job; re-run with --confirm to accept {bytes} bytes (sha256={sha256}) as manually confirmed"
    )]
    ConfirmationRequired { bytes: u64, sha256: String },
    #[error("manual import I/O error: {0}")]
    Io(#[from] io::Error),
}

fn validate_source_path(path: &Path) -> Result<(), Error> {
    if path.as_os_str().is_empty() {
        return Err(Error::InvalidSourcePath);
    }
    if let Some(raw) = path.to_str()
        && raw.chars().any(char::is_control)
    {
        return Err(Error::InvalidSourcePath);
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(Error::InvalidSourcePath);
        }
    }
    Ok(())
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn copy_and_hash(
    source: &mut File,
    dest: &mut File,
    need_md5: bool,
) -> Result<(u64, String, Option<String>), io::Error> {
    let mut buf = vec![0_u8; COPY_BUF_BYTES];
    let mut sha = Sha256::new();
    let mut md5 = need_md5.then(Md5::new);
    let mut total = 0_u64;
    loop {
        let read = source.read(&mut buf)?;
        if read == 0 {
            break;
        }
        let chunk = &buf[..read];
        dest.write_all(chunk)?;
        sha.update(chunk);
        if let Some(hasher) = &mut md5 {
            hasher.update(chunk);
        }
        total = total.saturating_add(read as u64);
    }
    dest.sync_all()?;
    let sha_hex = encode_hex(&sha.finalize());
    let md5_hex = md5.map(|h| encode_hex(&h.finalize()));
    Ok((total, sha_hex, md5_hex))
}

pub fn import_file(req: &ImportRequest<'_>) -> Result<ImportOutcome, Error> {
    validate_source_path(req.source)?;
    let link_meta = fs::symlink_metadata(req.source).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            Error::NotRegularFile
        } else {
            Error::Io(e)
        }
    })?;
    if !link_meta.file_type().is_file() {
        return Err(Error::NotRegularFile);
    }

    let dest_name = req
        .destination
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(publish::NameError::Empty)?;
    publish::validate_name(dest_name)?;
    let dest_dir = req
        .destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    if req.destination.symlink_metadata().is_ok() {
        return Err(Error::DestinationExists(req.destination.to_path_buf()));
    }

    let mut source_file = File::open(req.source)?;
    let open_meta = source_file.metadata()?;
    if !open_meta.is_file() {
        return Err(Error::NotRegularFile);
    }
    let initial_len = open_meta.len();
    if let Some(expected) = req.expected_size
        && initial_len != expected
    {
        return Err(Error::SizeMismatch {
            expected,
            actual: initial_len,
        });
    }

    fs::create_dir_all(dest_dir)?;
    let mut staged = NamedTempFile::new_in(dest_dir)?;
    let need_md5 = matches!(req.trusted_digest, Some(TrustedDigest::Md5(_)));
    let (copied, sha256, md5) = copy_and_hash(&mut source_file, staged.as_file_mut(), need_md5)?;

    if copied != initial_len {
        return Err(Error::SourceChangedDuringImport {
            initial: initial_len,
            copied,
        });
    }
    if let Some(expected) = req.expected_size
        && copied != expected
    {
        return Err(Error::SizeMismatch {
            expected,
            actual: copied,
        });
    }

    let (verification, digest_algorithm) = match &req.trusted_digest {
        Some(TrustedDigest::Sha256(expected)) => {
            if !sha256.eq_ignore_ascii_case(expected) {
                return Err(Error::DigestMismatch {
                    algorithm: "sha256",
                });
            }
            (VerificationLevel::DigestVerified, Some("sha256".to_owned()))
        }
        Some(TrustedDigest::Md5(expected)) => {
            let actual = md5.as_deref().unwrap_or("");
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(Error::DigestMismatch { algorithm: "md5" });
            }
            (VerificationLevel::DigestVerified, Some("md5".to_owned()))
        }
        None => {
            if !req.confirmed {
                return Err(Error::ConfirmationRequired {
                    bytes: copied,
                    sha256,
                });
            }
            (VerificationLevel::ManuallyConfirmed, None)
        }
    };

    match staged.persist_noclobber(req.destination) {
        Ok(_) => Ok(ImportOutcome {
            published_path: req.destination.to_path_buf(),
            bytes: copied,
            sha256,
            md5,
            verification,
            digest_algorithm,
        }),
        Err(err) if err.error.kind() == io::ErrorKind::AlreadyExists => {
            Err(Error::DestinationExists(req.destination.to_path_buf()))
        }
        Err(err) => Err(Error::Io(err.error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_digest_preserves_source_and_refuses_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("browser_dl.bin");
        let dst = dir.path().join("published.bin");
        let payload = b"verified-manual-completion-bytes";
        fs::write(&src, payload).unwrap();

        let mut hasher = Sha256::new();
        hasher.update(payload);
        let expected_sha = encode_hex(&hasher.finalize());

        let outcome = import_file(&ImportRequest {
            source: &src,
            destination: &dst,
            expected_size: Some(payload.len() as u64),
            trusted_digest: Some(TrustedDigest::Sha256(expected_sha)),
            confirmed: false,
        })
        .unwrap();

        assert_eq!(outcome.verification, VerificationLevel::DigestVerified);
        assert_eq!(outcome.bytes, payload.len() as u64);
        assert_eq!(fs::read(&dst).unwrap(), payload);
        assert_eq!(fs::read(&src).unwrap(), payload);

        let overwrite = import_file(&ImportRequest {
            source: &src,
            destination: &dst,
            expected_size: Some(payload.len() as u64),
            trusted_digest: None,
            confirmed: true,
        })
        .unwrap_err();
        assert!(matches!(overwrite, Error::DestinationExists(_)));
    }

    #[test]
    fn requires_confirmation_without_digest_and_rejects_mismatches() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("no_digest.bin");
        let dst = dir.path().join("out.bin");
        fs::write(&src, b"hello").unwrap();

        let err = import_file(&ImportRequest {
            source: &src,
            destination: &dst,
            expected_size: Some(5),
            trusted_digest: None,
            confirmed: false,
        })
        .unwrap_err();
        assert!(matches!(err, Error::ConfirmationRequired { bytes: 5, .. }));
        assert!(!dst.exists());

        let size_err = import_file(&ImportRequest {
            source: &src,
            destination: &dst,
            expected_size: Some(99),
            trusted_digest: None,
            confirmed: true,
        })
        .unwrap_err();
        assert!(matches!(
            size_err,
            Error::SizeMismatch {
                expected: 99,
                actual: 5
            }
        ));
        assert!(!dst.exists());

        let digest_err = import_file(&ImportRequest {
            source: &src,
            destination: &dst,
            expected_size: Some(5),
            trusted_digest: Some(TrustedDigest::Sha256("0".repeat(64))),
            confirmed: true,
        })
        .unwrap_err();
        assert!(matches!(
            digest_err,
            Error::DigestMismatch {
                algorithm: "sha256"
            }
        ));
        assert!(!dst.exists());

        let ok = import_file(&ImportRequest {
            source: &src,
            destination: &dst,
            expected_size: Some(5),
            trusted_digest: None,
            confirmed: true,
        })
        .unwrap();
        assert_eq!(ok.verification, VerificationLevel::ManuallyConfirmed);
        assert_eq!(fs::read(&dst).unwrap(), b"hello");
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_directories_and_parent_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.bin");
        let link = dir.path().join("link.bin");
        let dst = dir.path().join("out.bin");
        fs::write(&real, b"abc").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let sym_err = import_file(&ImportRequest {
            source: &link,
            destination: &dst,
            expected_size: None,
            trusted_digest: None,
            confirmed: true,
        })
        .unwrap_err();
        assert!(matches!(sym_err, Error::NotRegularFile));

        let dir_err = import_file(&ImportRequest {
            source: dir.path(),
            destination: &dst,
            expected_size: None,
            trusted_digest: None,
            confirmed: true,
        })
        .unwrap_err();
        assert!(matches!(dir_err, Error::NotRegularFile));

        let trav = dir.path().join("sub").join("..").join("real.bin");
        let trav_err = import_file(&ImportRequest {
            source: &trav,
            destination: &dst,
            expected_size: None,
            trusted_digest: None,
            confirmed: true,
        })
        .unwrap_err();
        assert!(matches!(trav_err, Error::InvalidSourcePath));
    }
}
