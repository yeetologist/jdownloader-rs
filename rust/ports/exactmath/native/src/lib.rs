use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    Integer,
    Long,
    Narrowing,
}

impl fmt::Display for Overflow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Integer => "integer overflow",
            Self::Long => "long overflow",
            Self::Narrowing => "int overflow",
        })
    }
}

impl std::error::Error for Overflow {}

pub fn multiply(x: i64, y: i64) -> Result<i64, Overflow> {
    x.checked_mul(y).ok_or(Overflow::Long)
}

pub fn narrow(value: i64) -> Result<i32, Overflow> {
    i32::try_from(value).map_err(|_| Overflow::Narrowing)
}

pub fn add_i32(x: i32, y: i32) -> Result<i32, Overflow> {
    x.checked_add(y).ok_or(Overflow::Integer)
}

pub fn add_i64(x: i64, y: i64) -> Result<i64, Overflow> {
    x.checked_add(y).ok_or(Overflow::Long)
}

pub fn subtract_i32(x: i32, y: i32) -> Result<i32, Overflow> {
    x.checked_sub(y).ok_or(Overflow::Integer)
}

pub fn subtract_i64(x: i64, y: i64) -> Result<i64, Overflow> {
    x.checked_sub(y).ok_or(Overflow::Long)
}
