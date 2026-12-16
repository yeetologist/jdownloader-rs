use crate::redirect::Method;
use std::{fmt, io::BufRead, iter::FusedIterator};

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Decode(E),
    InformationalLimit,
    Upgrade,
    InvalidStatus(i32),
}

impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decode(error) => error.fmt(f),
            Self::InformationalLimit => f.write_str("too many informational responses"),
            Self::Upgrade => f.write_str("protocol upgrade is not supported"),
            Self::InvalidStatus(status) => write!(f, "invalid response status {status}"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Decode(error) => Some(error),
            _ => None,
        }
    }
}

pub fn replay<R: BufRead, T, E>(
    reader: &mut R,
    methods: impl IntoIterator<Item = Method>,
    max_informational: usize,
    mut decode_one: impl FnMut(&mut R, Method) -> Result<(i32, T), E>,
) -> impl FusedIterator<Item = Result<T, Error<E>>> {
    let mut methods = methods.into_iter();
    let mut failed = false;
    std::iter::from_fn(move || {
        if failed {
            return None;
        }
        let method = methods.next()?;
        let mut remaining = max_informational;
        let error = loop {
            match decode_one(reader, method) {
                Err(error) => break Error::Decode(error),
                Ok((101, _)) => break Error::Upgrade,
                Ok((100..=199, _)) if remaining == 0 => break Error::InformationalLimit,
                Ok((100..=199, _)) => remaining -= 1,
                Ok((200..=599, response)) => return Some(Ok(response)),
                Ok((status, _)) => break Error::InvalidStatus(status),
            }
        };
        failed = true;
        Some(Err(error))
    })
    .fuse()
}
