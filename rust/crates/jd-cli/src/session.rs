use crate::Error;
use jd_download::live_queue::{GlobalControl, GlobalMode, SpeedPolicy};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

pub const FILE: &str = "engine-session.json";
const VERSION: u8 = 1;
const MAX_BYTES: u64 = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    version: u8,
    pub running: bool,
    pub paused: bool,
    pub speed: SpeedPolicy,
}

impl Session {
    #[must_use]
    pub fn of(control: &GlobalControl) -> Self {
        Self {
            version: VERSION,
            running: matches!(control.mode, GlobalMode::Running | GlobalMode::Paused),
            paused: control.mode == GlobalMode::Paused,
            speed: control.speed,
        }
    }

    #[must_use]
    pub fn closed(self) -> Self {
        Self {
            running: false,
            ..self
        }
    }
}

pub fn load(root: &Path) -> Result<Option<Session>, Error> {
    let file = match File::open(root.join(FILE)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    let session: Session = serde_json::from_slice(&bytes)
        .ok()
        .filter(|s: &Session| s.version == VERSION && bytes.len() as u64 <= MAX_BYTES)
        .ok_or(Error::DaemonSession)?;
    Ok(Some(session))
}

pub fn save(root: &Path, session: Session) -> Result<(), Error> {
    let bytes = serde_json::to_vec(&session).map_err(|_| Error::DaemonSession)?;
    let mut temp = tempfile::NamedTempFile::new_in(root)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(root.join(FILE)).map_err(|e| e.error)?;
    Ok(())
}
