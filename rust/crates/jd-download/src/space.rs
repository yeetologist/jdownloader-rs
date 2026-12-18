use std::{
    fmt,
    fs::File,
    io::{self, ErrorKind},
    path::Path,
    sync::{Mutex, PoisonError},
};

pub const FORCED_FREE: u64 = 128 * 1024 * 1024;

#[cfg(unix)]
type Device = u64;
#[cfg(not(unix))]
type Device = std::ffi::OsString;

static LEDGER: Mutex<Vec<(u64, Option<Device>, u64)>> = Mutex::new(Vec::new());
static NEXT: Mutex<u64> = Mutex::new(0);

#[must_use]
pub struct Held(Vec<u64>);

impl Drop for Held {
    fn drop(&mut self) {
        let mut ledger = LEDGER.lock().unwrap_or_else(PoisonError::into_inner);
        ledger.retain(|(id, _, _)| !self.0.contains(id));
    }
}

fn outstanding(ledger: &[(u64, Option<Device>, u64)], dev: Option<&Device>) -> u64 {
    ledger
        .iter()
        .filter(|(_, d, _)| dev.is_some() && d.as_ref() == dev)
        .fold(0, |sum, (_, _, n)| sum.saturating_add(*n))
}

pub fn decide(needed: u64, reserved: u64, available: u64) -> Result<(), Shortage> {
    check(
        needed.saturating_add(reserved).saturating_add(FORCED_FREE),
        available,
    )
}

pub fn reserve_all(demands: &[(&Path, u64)]) -> io::Result<Held> {
    reserve_with(demands, |dir| fs4::available_space(dir))
}

fn reserve_with(
    demands: &[(&Path, u64)],
    free: impl Fn(&Path) -> io::Result<u64>,
) -> io::Result<Held> {
    let groups = combine(demands)?;
    let mut ledger = LEDGER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut planned = Vec::with_capacity(groups.len());
    for (index, needed) in groups {
        let Some((dir, _)) = demands.get(index) else {
            continue;
        };
        let dev = device(dir)?;
        let available = free(dir)?;
        decide(needed, outstanding(&ledger, dev.as_ref()), available)
            .map_err(|shortage| io::Error::new(ErrorKind::StorageFull, shortage))?;
        planned.push((dev, needed));
    }
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut ids = Vec::with_capacity(planned.len());
    for (dev, needed) in planned {
        *next += 1;
        ledger.push((*next, dev, needed));
        ids.push(*next);
    }
    Ok(Held(ids))
}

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
fn device(dir: &Path) -> io::Result<Option<Device>> {
    use std::os::unix::fs::MetadataExt;
    Ok(Some(std::fs::metadata(dir)?.dev()))
}

#[cfg(not(unix))]
fn device(dir: &Path) -> io::Result<Option<Device>> {
    Ok(dir
        .canonicalize()?
        .components()
        .next()
        .map(|root| root.as_os_str().to_owned()))
}

pub fn combine(demands: &[(&Path, u64)]) -> io::Result<Vec<(usize, u64)>> {
    let mut groups: Vec<(Option<Device>, usize, u64)> = Vec::new();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_free_and_outstanding_reservations_count() {
        assert!(decide(10, 0, FORCED_FREE + 10).is_ok());
        assert!(decide(11, 0, FORCED_FREE + 10).is_err());
        assert!(decide(5, 5, FORCED_FREE + 10).is_ok());
        assert!(decide(6, 5, FORCED_FREE + 10).is_err());
        assert_eq!(
            decide(0, 0, FORCED_FREE - 1),
            Err(Shortage {
                needed: FORCED_FREE,
                available: FORCED_FREE - 1
            })
        );
    }

    #[test]
    fn joint_demands_fail_where_each_alone_fits() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let free = |_: &Path| Ok(FORCED_FREE + 1000);
        let first = reserve_with(&[(dir.path(), 600)], free)?;
        let second = reserve_with(&[(dir.path(), 600)], free);
        assert_eq!(second.err().map(|e| e.kind()), Some(ErrorKind::StorageFull));
        drop(first);
        let again = reserve_with(&[(dir.path(), 600)], free)?;
        assert!(reserve_with(&[(dir.path(), 400)], free).is_ok());
        drop(again);
        Ok(())
    }
}
