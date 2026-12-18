use serde::Deserialize;
use std::{
    collections::HashMap,
    fmt,
    io::BufRead,
    path::{Path, PathBuf},
};

const MAX_PASSWORDS: usize = 256;
const MAX_LENGTH: usize = 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Limit,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Invalid => "invalid archive password input",
            Self::Limit => "too many or too long archive passwords",
        })
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Debug, Default)]
pub struct Book {
    file: HashMap<PathBuf, Vec<Secret>>,
    package: HashMap<String, Vec<Secret>>,
    session: Vec<Secret>,
    count: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    scope: String,
    #[serde(default)]
    key: String,
    password: String,
}

fn push(list: &mut Vec<Secret>, password: &str) {
    let secret = Secret(password.to_owned());
    list.retain(|known| known != &secret);
    list.insert(0, secret);
}

impl Book {
    fn admit(&mut self, password: &str) -> Result<bool, Error> {
        if password.is_empty() {
            return Ok(false);
        }
        if password.len() > MAX_LENGTH || self.count >= MAX_PASSWORDS {
            return Err(Error::Limit);
        }
        self.count += 1;
        Ok(true)
    }

    pub fn add_file(&mut self, archive: &Path, password: &str) -> Result<(), Error> {
        if self.admit(password)? {
            push(self.file.entry(archive.to_owned()).or_default(), password);
        }
        Ok(())
    }

    pub fn add_package(&mut self, package: &str, password: &str) -> Result<(), Error> {
        if self.admit(password)? {
            push(
                self.package.entry(package.to_owned()).or_default(),
                password,
            );
        }
        Ok(())
    }

    pub fn add_session(&mut self, password: &str) -> Result<(), Error> {
        if self.admit(password)? {
            push(&mut self.session, password);
        }
        Ok(())
    }

    pub fn read(input: impl BufRead) -> Result<Self, Error> {
        let mut book = Self::default();
        for line in input.lines() {
            let line = line.map_err(|_| Error::Invalid)?;
            if line.trim().is_empty() {
                continue;
            }
            let parsed: Line = serde_json::from_str(&line).map_err(|_| Error::Invalid)?;
            match parsed.scope.as_str() {
                "file" if !parsed.key.is_empty() => {
                    book.add_file(Path::new(&parsed.key), &parsed.password)?;
                }
                "package" if !parsed.key.is_empty() => {
                    book.add_package(&parsed.key, &parsed.password)?;
                }
                "session" if parsed.key.is_empty() => book.add_session(&parsed.password)?,
                _ => return Err(Error::Invalid),
            }
        }
        Ok(book)
    }

    #[must_use]
    pub fn candidates(&self, archive: &Path, package: &str, name: &str) -> Vec<String> {
        let scoped = self
            .file
            .get(archive)
            .into_iter()
            .chain(self.package.get(package).filter(|_| !package.is_empty()))
            .flatten()
            .chain(&self.session)
            .map(|secret| secret.0.as_str())
            .chain(std::iter::once(name));
        let mut ordered: Vec<String> = Vec::new();
        for password in scoped {
            for candidate in [password, password.trim()] {
                if !candidate.is_empty() && !ordered.iter().any(|known| known == candidate) {
                    ordered.push(candidate.to_owned());
                }
            }
        }
        ordered
    }
}
