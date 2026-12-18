#[must_use]
pub fn contains_all(mask: i32, flags: &[i32]) -> bool {
    flags.iter().all(|flag| mask & flag != 0)
}

#[must_use]
pub fn contains_some(mask: i32, flags: &[i32]) -> bool {
    flags.iter().any(|flag| mask & flag != 0)
}

#[must_use]
pub fn contains_none(mask: i32, flags: &[i32]) -> bool {
    !contains_some(mask, flags)
}

#[must_use]
pub const fn remove_from_set(set: i64, flags: i64) -> i64 {
    set & !flags
}
