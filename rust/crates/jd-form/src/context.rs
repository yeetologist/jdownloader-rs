use crate::action::{self, resolve};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Action(action::Error),
    NoValidAction,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Action(error) => error.fmt(f),
            Self::NoValidAction => f.write_str("no valid action url"),
        }
    }
}

impl std::error::Error for Error {}

pub fn target(current: Option<&str>, action: Option<&str>) -> Result<String, Error> {
    resolve(current, action)
        .map_err(Error::Action)?
        .ok_or(Error::NoValidAction)
}
