use std::fmt;

use crate::destination::{self, validate};
use crate::redirect::{Method, from_location};

pub const MAX_REDIRECTS: u32 = 21;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Destination(destination::Error),
    Location(crate::action::Error),
    Cycle,
    Limit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Destination(error) => write!(f, "redirect destination rejected: {error}"),
            Self::Location(error) => write!(f, "redirect location rejected: {error}"),
            Self::Cycle => f.write_str("redirect cycle detected"),
            Self::Limit => f.write_str("too many redirects"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Debug)]
pub struct Chain {
    method: Method,
    url: String,
    redirects: u32,
    visited: Vec<(Method, String)>,
}

impl Chain {
    pub fn new(method: Method, url: &str) -> Result<Self, Error> {
        let url = canonical(url)?;
        let visited = vec![(method, url.clone())];
        Ok(Self {
            method,
            url,
            redirects: 0,
            visited,
        })
    }

    #[must_use]
    pub fn method(&self) -> Method {
        self.method
    }

    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    #[must_use]
    pub fn redirects(&self) -> u32 {
        self.redirects
    }

    pub fn follow(
        &mut self,
        status: i32,
        location: &str,
    ) -> Result<Option<(Method, String)>, Error> {
        match url::Url::parse(location) {
            Ok(_) => {
                validate(location).map_err(Error::Destination)?;
            }
            Err(url::ParseError::RelativeUrlWithoutBase) => {}
            Err(error) => return Err(Error::Destination(destination::Error::Syntax(error))),
        }
        let Some((method, url)) = from_location(status, self.method, &self.url, Some(location))
            .map_err(Error::Location)?
        else {
            return Ok(None);
        };
        let url = canonical(&url)?;
        let key = (method, url);
        if self.visited.contains(&key) {
            return Err(Error::Cycle);
        }
        if self.redirects >= MAX_REDIRECTS {
            return Err(Error::Limit);
        }
        let (method, url) = key;
        self.visited.push((method, url.clone()));
        self.method = method;
        self.url.clone_from(&url);
        self.redirects += 1;
        Ok(Some((method, url)))
    }
}

fn canonical(url: &str) -> Result<String, Error> {
    validate(url)
        .map(|url| url.to_string())
        .map_err(Error::Destination)
}
