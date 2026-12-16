use crate::publish::validate_name;
use jd_form::{cancel::CancelToken, destination::validate};
use reqwest::Url;
use std::{cmp::Reverse, fmt};

pub trait Plugin: Send + Sync {
    fn id(&self) -> &'static str;
    fn priority(&self) -> i32;
    fn matches(&self, url: &Url) -> bool;
    fn resolve(&self, url: &Url, token: &CancelToken) -> Result<Plan, Error>;
}

#[derive(Clone, PartialEq, Eq)]
pub struct Plan {
    pub url: Url,
    pub filename: Option<String>,
}

impl fmt::Debug for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plan").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidId,
    DuplicateId,
    InvalidUrl,
    InvalidFilename,
    NoMatch,
    Cancelled,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidId => "invalid plugin identifier",
            Self::DuplicateId => "plugin identifier already registered",
            Self::InvalidUrl => "invalid download URL",
            Self::InvalidFilename => "invalid plugin filename",
            Self::NoMatch => "no matching plugin",
            Self::Cancelled => "plugin resolution cancelled",
        })
    }
}

impl std::error::Error for Error {}

struct Entry {
    id: &'static str,
    priority: i32,
    plugin: Box<dyn Plugin>,
}

#[derive(Default)]
pub struct Registry {
    entries: Vec<Entry>,
}

impl Registry {
    pub fn register(&mut self, plugin: Box<dyn Plugin>) -> Result<(), Error> {
        let id = plugin.id();
        if id.is_empty() || id.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(Error::InvalidId);
        }
        if self.entries.iter().any(|entry| entry.id == id) {
            return Err(Error::DuplicateId);
        }
        let priority = plugin.priority();
        let index = self
            .entries
            .partition_point(|entry| (Reverse(entry.priority), entry.id) < (Reverse(priority), id));
        self.entries.insert(
            index,
            Entry {
                id,
                priority,
                plugin,
            },
        );
        Ok(())
    }

    pub fn resolve(&self, url: &Url, token: &CancelToken) -> Result<Plan, Error> {
        check_cancelled(token)?;
        let url = validate(url.as_str()).map_err(|_| Error::InvalidUrl)?;
        for entry in &self.entries {
            let matched = entry.plugin.matches(&url);
            check_cancelled(token)?;
            if matched {
                let result = entry.plugin.resolve(&url, token);
                check_cancelled(token)?;
                let mut plan = result?;
                plan.url = validate(plan.url.as_str()).map_err(|_| Error::InvalidUrl)?;
                if let Some(name) = &plan.filename {
                    validate_name(name).map_err(|_| Error::InvalidFilename)?;
                }
                return Ok(plan);
            }
        }
        Err(Error::NoMatch)
    }
}

fn check_cancelled(token: &CancelToken) -> Result<(), Error> {
    if token.is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
