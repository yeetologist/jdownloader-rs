use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug)]
pub struct ThumbnailCache {
    dir: PathBuf,
    max_entries: usize,
    max_bytes: u64,
}

impl ThumbnailCache {
    #[must_use]
    pub fn new(dir: PathBuf, max_entries: usize, max_bytes: u64) -> Self {
        Self {
            dir,
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(64 * 1024),
        }
    }

    #[must_use]
    pub fn path_for(&self, key: &str, ext: &str) -> PathBuf {
        let hash = sha256_hex(key.as_bytes());
        let clean_ext: String = ext
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .collect();
        let suffix = if clean_ext.is_empty() {
            "bin"
        } else {
            &clean_ext
        };
        self.dir.join(format!("{hash}.{suffix}"))
    }

    pub fn put(&self, key: &str, ext: &str, data: &[u8]) -> std::io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let path = self.path_for(key, ext);
        let tmp = self.dir.join(format!(
            ".tmp-{}.part",
            sha256_hex(key.as_bytes()).get(..12).unwrap_or("thumb")
        ));
        fs::write(&tmp, data)?;
        fs::rename(&tmp, &path)?;
        self.evict()?;
        Ok(path)
    }

    #[must_use]
    pub fn get(&self, key: &str, ext: &str) -> Option<PathBuf> {
        let path = self.path_for(key, ext);
        if path.is_file() { Some(path) } else { None }
    }

    pub fn evict(&self) -> std::io::Result<()> {
        if !self.dir.is_dir() {
            return Ok(());
        }
        let mut items: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total_bytes = 0u64;
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if !meta.is_file() {
                continue;
            }
            let size = meta.len();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total_bytes = total_bytes.saturating_add(size);
            items.push((entry.path(), size, modified));
        }
        items.sort_by_key(|(_, _, modified)| *modified);
        let mut count = items.len();
        for (path, size, _) in items {
            if count <= self.max_entries && total_bytes <= self.max_bytes {
                break;
            }
            let _ = fs::remove_file(path);
            count = count.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(size);
        }
        Ok(())
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}
