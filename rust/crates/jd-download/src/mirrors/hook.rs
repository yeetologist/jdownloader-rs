use super::{
    model::{Error, Group, HashKind},
    store::MirrorStore,
};
use crate::{catalog::Job, checkpoint::JobId};
use md5::Digest as _;
use sha2::{Sha256, Sha384, Sha512};
use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[must_use]
pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[must_use]
pub fn verify_published_output(group: &Group) -> bool {
    let Some(expected) = group.hash.as_ref() else {
        return false;
    };
    if !expected.kind.is_cryptographic() {
        return false;
    }
    let Ok(meta) = group.target_output.symlink_metadata() else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    if let Some(size) = group.verified_size
        && meta.len() != size
    {
        return false;
    }
    let Ok(actual) = hash_file(&group.target_output, expected.kind) else {
        return false;
    };
    actual == expected.hex
}

pub fn hash_file(path: &Path, kind: HashKind) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 64 * 1024];
    match kind {
        HashKind::Sha256 => {
            let mut h = Sha256::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_lower(&h.finalize()))
        }
        HashKind::Sha384 => {
            let mut h = Sha384::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_lower(&h.finalize()))
        }
        HashKind::Sha512 => {
            let mut h = Sha512::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_lower(&h.finalize()))
        }
        HashKind::Sha1 => {
            let mut h = sha1_smol::Sha1::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(h.digest().to_string())
        }
        HashKind::Md5 => {
            let mut h = md5::Md5::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            Ok(hex_lower(&h.finalize()))
        }
        HashKind::Crc32c => {
            let mut crc = 0u32;
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                crc = crc32c::crc32c_append(crc, &buf[..n]);
            }
            Ok(format!("{crc:08x}"))
        }
        HashKind::Crc32 => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "crc32 verification is not supported for cryptographic adoption",
        )),
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub async fn partition_catalog_jobs(
    store: &MirrorStore,
    jobs: Vec<Job>,
) -> Result<(Vec<Job>, HashSet<JobId>), Error> {
    let groups = store.list_groups().await?;
    let mut managed = HashSet::new();
    for group in groups {
        for member in group.members {
            managed.insert(member.job);
        }
    }
    let standalone = jobs
        .into_iter()
        .filter(|job| !managed.contains(&job.id))
        .collect();
    Ok((standalone, managed))
}
