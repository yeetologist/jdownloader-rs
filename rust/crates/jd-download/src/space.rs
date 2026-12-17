use std::{
    fmt,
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
