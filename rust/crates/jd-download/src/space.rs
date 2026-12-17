use std::{
    fmt,
    fs::File,
    io::{self, ErrorKind},
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortage {
    pub needed: u64,
    pub available: u64,
}

impl fmt::Display for Shortage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "insufficient disk space: {} bytes needed, {} available",
            self.needed, self.available
        )
    }
}

impl std::error::Error for Shortage {}

pub fn check(needed: u64, available: u64) -> Result<(), Shortage> {
    if needed > available {
        return Err(Shortage { needed, available });
    }
    Ok(())
}

pub fn ensure(dir: &Path, needed: u64) -> io::Result<()> {
    let available = fs4::available_space(dir)?;
    check(needed, available).map_err(|shortage| io::Error::new(ErrorKind::StorageFull, shortage))
}

pub fn used(dir: &Path) -> io::Result<u64> {
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            total = total.saturating_add(used(&entry.path())?);
        } else if kind.is_file() {
            total = total.saturating_add(entry.metadata()?.len());
        }
    }
    Ok(total)
}

#[cfg(unix)]
fn device(dir: &Path) -> io::Result<Option<u64>> {
    use std::os::unix::fs::MetadataExt;
    Ok(Some(std::fs::metadata(dir)?.dev()))
}

#[cfg(not(unix))]
fn device(_dir: &Path) -> io::Result<Option<u64>> {
    Ok(None)
}

pub fn combine(demands: &[(&Path, u64)]) -> io::Result<Vec<(usize, u64)>> {
    let mut groups: Vec<(Option<u64>, usize, u64)> = Vec::new();
    for (index, (dir, needed)) in demands.iter().enumerate() {
        let dev = device(dir)?;
        match groups
            .iter_mut()
            .find(|(known, _, _)| dev.is_some() && *known == dev)
        {
            Some(group) => group.2 = group.2.saturating_add(*needed),
            None => groups.push((dev, index, *needed)),
        }
    }
    Ok(groups
        .into_iter()
        .map(|(_, index, needed)| (index, needed))
        .collect())
}

pub fn ensure_all(demands: &[(&Path, u64)]) -> io::Result<()> {
    for (index, needed) in combine(demands)? {
        if let Some((dir, _)) = demands.get(index) {
            ensure(dir, needed)?;
        }
    }
    Ok(())
}

pub fn preallocate(file: &File, len: u64) -> io::Result<()> {
    if len == 0 {
        return Ok(());
    }
    match fs4::FileExt::allocate(file, len) {
        Err(e) if e.kind() == ErrorKind::StorageFull => {
            Err(io::Error::new(ErrorKind::StorageFull, e))
        }
        Err(e) if matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Ok(()),
        result => result,
    }
}
