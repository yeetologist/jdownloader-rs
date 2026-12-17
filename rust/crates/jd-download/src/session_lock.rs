use std::{
    fs::File,
    ops::{Deref, DerefMut},
    path::PathBuf,
};
use turso::{Builder, Connection, Database};

pub(crate) struct Session {
    db: Database,
    _lock: File,
}

impl Session {
    pub(crate) async fn open(name: &str) -> Result<Self, turso::Error> {
        let path = PathBuf::from(format!("{name}.lock"));
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(path)
            .and_then(|file| file.lock().map(|()| file))
            .map_err(|error| turso::Error::IoError(error.kind(), "lock"))?;
        let db = Builder::new_local(name).build().await?;
        Ok(Self { db, _lock: lock })
    }
}

pub(crate) struct Handle {
    conn: Connection,
    _session: Session,
}

impl Handle {
    pub(crate) fn new(session: Session) -> Result<Self, turso::Error> {
        let conn = session.db.connect()?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        Ok(Self {
            conn,
            _session: session,
        })
    }
}

impl Deref for Handle {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        &self.conn
    }
}

impl DerefMut for Handle {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}
