use std::error::Error;
use std::path::PathBuf;
use std::{fmt, io};
use tempfile::NamedTempFile;

const MAX_NAME_BYTES: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    Empty,
    TooLong,
    ForbiddenCharacter(char),
    AmbiguousEdge,
    Reserved,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("empty destination name"),
            Self::TooLong => write!(f, "destination name exceeds {MAX_NAME_BYTES} bytes"),
            Self::ForbiddenCharacter(c) => write!(f, "forbidden filename character {c:?}"),
            Self::AmbiguousEdge => f.write_str("outer space or trailing dot in destination name"),
            Self::Reserved => f.write_str("reserved device name"),
        }
    }
}

impl std::error::Error for NameError {}

pub fn validate_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(NameError::TooLong);
    }
    if name.starts_with(' ') || name.ends_with([' ', '.']) {
        return Err(NameError::AmbiguousEdge);
    }
    for c in name.chars() {
        if c.is_control()
            || "<>:\"/\\|?*".contains(c)
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            return Err(NameError::ForbiddenCharacter(c));
        }
    }
    let base = name.split_once('.').map_or(name, |(base, _)| base);
    let device = base.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|port| port.chars().count() == 1 && "0123456789¹²³".contains(port))
    {
        return Err(NameError::Reserved);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collision {
    Fail,
    Numbered { max_suffix: u16 },
}

#[derive(Debug)]
pub struct PublishError {
    pub file: NamedTempFile,
    pub kind: PublishErrorKind,
}

#[derive(Debug)]
pub enum PublishErrorKind {
    InvalidName(NameError),
    Occupied { path: PathBuf, attempts: u32 },
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}

impl fmt::Display for PublishErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName(err) => err.fmt(f),
            Self::Occupied { path, attempts } => write!(
                f,
                "destination occupied after {attempts} attempt(s): {}",
                path.display()
            ),
            Self::Io { path, source } => {
                write!(f, "cannot publish to {}: {source}", path.display())
            }
        }
    }
}

impl Error for PublishError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.kind {
            PublishErrorKind::InvalidName(err) => Some(err),
            PublishErrorKind::Occupied { .. } => None,
            PublishErrorKind::Io { source, .. } => Some(source),
        }
    }
}

fn numbered(name: &str, suffix: u16) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({suffix}).{ext}"),
        _ => format!("{name} ({suffix})"),
    }
}

pub fn publish(
    mut file: NamedTempFile,
    name: &str,
    policy: Collision,
) -> Result<PathBuf, PublishError> {
    let max_suffix = match policy {
        Collision::Fail => 0,
        Collision::Numbered { max_suffix } => max_suffix,
    };
    let mut suffix = 0;
    loop {
        let generated;
        let leaf = if suffix == 0 {
            name
        } else {
            generated = numbered(name, suffix);
            &generated
        };
        if let Err(err) = validate_name(leaf) {
            return Err(PublishError {
                file,
                kind: PublishErrorKind::InvalidName(err),
            });
        }
        let path = file.path().with_file_name(leaf);
        let Err(failure) = file.persist_noclobber(&path) else {
            return Ok(path);
        };
        file = failure.file;
        if failure.error.kind() != io::ErrorKind::AlreadyExists {
            return Err(PublishError {
                file,
                kind: PublishErrorKind::Io {
                    path,
                    source: failure.error,
                },
            });
        }
        if suffix == max_suffix {
            return Err(PublishError {
                file,
                kind: PublishErrorKind::Occupied {
                    path,
                    attempts: u32::from(suffix) + 1,
                },
            });
        }
        suffix += 1;
    }
}
